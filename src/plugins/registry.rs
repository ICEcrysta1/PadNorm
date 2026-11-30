//! 插件条目、控件索引、图标与不可变注册快照。

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::path::Path;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::OnceLock;
use std::sync::RwLock;
#[cfg(windows)]
use std::sync::atomic::AtomicU64;
#[cfg(windows)]
use std::sync::atomic::Ordering;

use padnorm_plugin_api::Button;
use padnorm_plugin_api::ConfigField;
use padnorm_plugin_api::ConfigScope;
use padnorm_plugin_api::Control;
use padnorm_plugin_api::ControlDeclaration;
use padnorm_plugin_api::ControlId;
use padnorm_plugin_api::Diagnostic;
use padnorm_plugin_api::DiagnosticLevel;
use padnorm_plugin_api::Manifest;

#[cfg(windows)]
use super::manager;
#[cfg(windows)]
use super::manifest::apply_config_value;
use super::manifest::invalid;
use super::manifest::read_configuration;
use super::manifest::validate_guid;
use super::manifest::validate_id;
use super::manifest::validate_manifest;
use crate::files::io::read_text;
use crate::i18n::localized_text;
use crate::i18n::message;

/// 收集已经接入的插件声明；不负责脚本加载或插件算法。
#[derive(Clone, Debug, Default)]
pub struct Registry {
    pub(super) entries: Vec<PluginEntry>,
    pub(super) manifests: Vec<Arc<Manifest>>,
    buttons: Vec<ButtonTarget>,
    pub(super) directories: Vec<PathBuf>,
    sticks: Vec<StickTarget>,
    triggers: Vec<TriggerTarget>,
    diagnostics: Vec<Diagnostic>,
    pub(super) configurations: BTreeMap<String, padnorm_plugin_api::Configuration>,
    locations: [BTreeMap<Arc<ControlId>, (usize, usize)>; 3],
    #[cfg(windows)]
    pub(crate) preferences: BTreeMap<String, manager::Preference>,
    #[cfg(windows)]
    icons: BTreeMap<PathBuf, Arc<PngIcon>>,
}

/// 安装来源只决定目录和管理页面，插件及映射身份仍使用 GUID。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PluginSource {
    Offline,
    Online,
}

impl PluginSource {
    pub(crate) fn folder(self) -> &'static str {
        match self {
            Self::Offline => "offline",
            Self::Online => "online",
        }
    }
}

/// 安装目录中的一个插件；声明失败的目录也保留，身份不依赖声明 ID。
#[derive(Clone, Debug)]
pub struct PluginEntry {
    pub source: PluginSource,
    pub directory: PathBuf,
    pub manifest: Option<Arc<Manifest>>,
    pub diagnostics: Vec<Diagnostic>,
    /// 已安装清单的修改时间，随注册快照读取。
    pub(crate) updated_at: Option<std::time::SystemTime>,
    /// 注册成功时的清单原文；刷新时据此判断目录是否变化。
    pub(crate) manifest_text: Option<String>,
    /// 图标与配置文件的加载时元数据；任一变化都触发重新解码。
    pub(crate) assets: Vec<(PathBuf, Option<(std::time::SystemTime, u64)>)>,
}

impl PluginEntry {
    /// 声明不可读时用目录名展示，不从损坏的 YAML 中猜测字段。
    pub fn name(&self) -> Cow<'_, str> {
        if let Some(name) = self
            .manifest
            .as_ref()
            .map(|manifest| localized_text(&manifest.name, manifest.default_language.as_deref()))
            .filter(|name| !name.trim().is_empty())
        {
            return Cow::Borrowed(name);
        }
        self.directory.file_name().map_or_else(
            || self.directory.to_string_lossy(),
            |name| name.to_string_lossy(),
        )
    }

    /// 仅表示能力声明注册成功，不代表脚本正在运行或全局启用。
    pub fn is_registered(&self) -> bool {
        self.manifest.is_some()
            && !self
                .diagnostics
                .iter()
                .any(|item| item.level == DiagnosticLevel::Error)
    }
}

/// 解码后的 PNG 由宿主持有，界面直接使用 RGBA 像素，不在逐帧绘制时读文件。
#[cfg(windows)]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PngIcon {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

#[cfg(windows)]
impl PngIcon {
    pub(super) fn from_pixmap(image: resvg::tiny_skia::Pixmap) -> Self {
        let rgba = image
            .pixels()
            .iter()
            .flat_map(|pixel| {
                let pixel = pixel.demultiply();
                [pixel.red(), pixel.green(), pixel.blue(), pixel.alpha()]
            })
            .collect();
        Self {
            width: image.width(),
            height: image.height(),
            rgba,
        }
    }
}

static REGISTRY: OnceLock<RwLock<Arc<Registry>>> = OnceLock::new();
// 首次扫描失败不缓存错误；初始化串行，后续调用可重试。
static REGISTRY_INIT: std::sync::Mutex<()> = std::sync::Mutex::new(());
// 快照代数只在发布时递增；设备线程据此跳过逐帧的注册表读锁。
#[cfg(windows)]
static REGISTRY_VERSION: AtomicU64 = AtomicU64::new(0);

/// 调用方必须先读代数再取快照，保证记录的代数不超前于实际持有的快照。
#[cfg(windows)]
pub(crate) fn registry_version() -> u64 {
    REGISTRY_VERSION.load(Ordering::Acquire)
}

pub(crate) fn directory() -> io::Result<PathBuf> {
    Ok(std::env::current_exe()?
        .parent()
        .ok_or_else(|| invalid(message::err_program_directory()))?
        .join("plugins"))
}

/// 只读取已发布的不可变快照，界面可在启动扫描期间继续工作。
pub(crate) fn registry_snapshot() -> Option<Arc<Registry>> {
    REGISTRY
        .get()
        .map(|slot| slot.read().expect("插件注册表锁已中毒").clone())
}

/// 首次调用在后台或设备线程加载；管理操作完成后统一发布新快照。
pub fn registry() -> io::Result<Arc<Registry>> {
    if let Some(registry) = registry_snapshot() {
        return Ok(registry);
    }
    let _init = REGISTRY_INIT
        .lock()
        .map_err(|error| invalid(error.to_string()))?;
    if let Some(registry) = registry_snapshot() {
        return Ok(registry);
    }
    let registry = Registry::load(&directory()?)?;
    #[cfg(windows)]
    let registry = manager::with_preferences(registry)?;
    let slot = REGISTRY.get_or_init(|| RwLock::new(Arc::new(registry)));
    REGISTRY_VERSION.fetch_add(1, Ordering::Release);
    Ok(slot.read().expect("插件注册表锁已中毒").clone())
}

#[cfg(windows)]
pub(crate) fn publish(registry: Registry) -> io::Result<()> {
    let _ = self::registry()?;
    *REGISTRY
        .get()
        .expect("注册表已初始化")
        .write()
        .expect("插件注册表锁已中毒") = Arc::new(registry);
    REGISTRY_VERSION.fetch_add(1, Ordering::Release);
    Ok(())
}

// 三类引用共享读写；未加载声明只停用绑定，不阻止整份配置读取。
macro_rules! control_target {
    ($name:ident, $field:ident, $list:ident, $kind:expr) => {
        #[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd)]
        pub(crate) struct $name(Arc<ControlId>);

        impl $name {
            pub(crate) fn key(&self) -> &ControlId {
                &self.0
            }
            pub(crate) fn location(&self, registry: &Registry) -> Option<(usize, usize)> {
                registry.locations[$kind].get(self.key()).copied()
            }
            pub(crate) fn plugin(&self, registry: &Registry) -> Option<usize> {
                self.location(registry).map(|(plugin, _)| plugin)
            }
            #[cfg(windows)]
            pub(crate) fn declaration<'a>(
                &self,
                registry: &'a Registry,
            ) -> Option<(&'a Manifest, &'a ControlDeclaration)> {
                let (plugin, control) = self.location(registry)?;
                let manifest = &registry.manifests[plugin];
                Some((manifest, &manifest.$field[control]))
            }
        }
        impl serde::Serialize for $name {
            fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                self.key().serialize(serializer)
            }
        }
        impl<'de> serde::Deserialize<'de> for $name {
            fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
                let mut key = ControlId::deserialize(deserializer)?;
                validate_id(&key.plugin).map_err(serde::de::Error::custom)?;
                validate_id(&key.id).map_err(serde::de::Error::custom)?;
                if validate_guid(&key.plugin).is_ok() {
                    key.plugin.make_ascii_lowercase();
                }
                Ok(Self(Arc::new(key)))
            }
        }
        impl Registry {
            pub(crate) fn $list(&self) -> &[$name] {
                &self.$field
            }
        }
    };
}
control_target!(ButtonTarget, buttons, button_targets, 0);
control_target!(StickTarget, sticks, sticks, 1);
control_target!(TriggerTarget, triggers, triggers, 2);

impl Registry {
    /// 仅扫描 offline 和 online 下的直属插件目录，不兼容旧的平铺目录。
    pub fn load(directory: &Path) -> io::Result<Self> {
        Self::read_directory(directory, None)
    }

    /// 刷新时保留已注册目录的 GUID 归属，后出现的重复项不能取代它。
    #[cfg(windows)]
    pub(crate) fn reload(&self, directory: &Path) -> io::Result<Self> {
        Self::read_directory(directory, Some(self))
    }

    fn read_directory(directory: &Path, previous: Option<&Self>) -> io::Result<Self> {
        let mut paths = Vec::new();
        for source in [PluginSource::Offline, PluginSource::Online] {
            let root = directory.join(source.folder());
            let entries =
                match crate::paths::checked_target(Some(directory), Path::new(source.folder()))
                    .and_then(fs::read_dir)
                {
                    Ok(entries) => entries,
                    Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
                    Err(error) => {
                        return Err(io::Error::new(
                            error.kind(),
                            message::err_plugin_directory(&(root.display()), &error),
                        ));
                    }
                };
            for entry in entries {
                let entry = entry?;
                if entry.file_type()?.is_dir() {
                    paths.push((source, entry.path().join("manifest.yaml")));
                }
            }
        }
        paths.sort_by(|a, b| a.1.cmp(&b.1));
        // 注册前先发现跨来源 GUID 冲突，避免扫描顺序决定哪个插件能够运行。
        let mut declarations = Vec::new();
        let mut origins = BTreeMap::new();
        let mut conflicts = BTreeSet::new();
        for (source, path) in paths {
            let directory = path.parent().expect("清单位于插件目录内");
            let manifest_path =
                crate::paths::checked_target(Some(directory), Path::new("manifest.yaml"));
            let updated_at = manifest_path
                .as_ref()
                .ok()
                .and_then(|path| fs::metadata(path).ok()?.modified().ok());
            let (content, manifest) = match manifest_path.and_then(|path| read_text(&path)) {
                Ok(content) => {
                    let cached = previous
                        .and_then(|previous| {
                            previous.entries.iter().find(|entry| {
                                entry.directory == directory
                                    && entry.manifest_text.as_deref() == Some(content.as_str())
                            })
                        })
                        .and_then(|entry| entry.manifest.clone());
                    let manifest = match cached {
                        Some(manifest) => Ok(manifest),
                        None => serde_saphyr::from_str::<Manifest>(&content)
                            .map_err(|error| invalid(error.to_string()))
                            .map(|mut manifest| {
                                manifest.guid.make_ascii_lowercase();
                                Arc::new(manifest)
                            }),
                    };
                    (Some(content), manifest)
                }
                Err(error) => (None, Err(error)),
            };
            if let Ok(manifest) = &manifest {
                if origins
                    .get(&manifest.guid)
                    .is_some_and(|origin| *origin != source)
                {
                    conflicts.insert(manifest.guid.clone());
                }
                origins.insert(manifest.guid.clone(), source);
            }
            declarations.push((source, path, content, manifest, updated_at));
        }
        let mut registry = Self::default();
        for (source, path, content, manifest, updated_at) in declarations {
            let mut entry = PluginEntry {
                source,
                directory: path.parent().expect("插件清单路径有父目录").to_owned(),
                manifest: None,
                diagnostics: Vec::new(),
                updated_at,
                manifest_text: None,
                assets: Vec::new(),
            };
            let result = (|| {
                let manifest = manifest?;
                entry.manifest = Some(manifest.clone());
                let assets = asset_metadata(&manifest, &entry.directory);
                // 清单原文与图标/配置文件均未变化时，复用已解码结果，
                // 单插件变更不再重扫全库。
                let reusable = previous.and_then(|previous| {
                    previous
                        .entries
                        .iter()
                        .find(|item| {
                            item.directory == entry.directory
                                && item.is_registered()
                                && item.manifest_text.is_some()
                                && item.manifest_text == content
                                && item.assets == assets
                        })
                        .map(|entry| (entry, previous))
                });
                if let Some((previous_entry, previous)) = reusable {
                    entry.diagnostics = previous_entry.diagnostics.clone();
                    #[cfg(windows)]
                    for (path, icon) in previous
                        .icons
                        .iter()
                        .filter(|(path, _)| path.starts_with(&entry.directory))
                    {
                        registry.icons.insert(path.clone(), icon.clone());
                    }
                } else {
                    #[cfg(windows)]
                    {
                        entry.diagnostics = registry.load_icons(&manifest, &entry.directory);
                    }
                }
                if conflicts.contains(&manifest.guid) {
                    let incumbent = previous.and_then(|registry| {
                        registry
                            .manifests
                            .iter()
                            .position(|item| item.guid == manifest.guid)
                            .map(|index| &registry.directories[index])
                    });
                    match incumbent {
                        Some(directory) if directory == &entry.directory => {}
                        Some(_) => {
                            return Err(invalid(message::err_plugin_guid_occupied(&manifest.guid)));
                        }
                        None => {
                            return Err(invalid(message::err_plugin_guid_sources(&manifest.guid)));
                        }
                    }
                }
                let configuration = match reusable {
                    Some((_, previous)) => previous
                        .configurations
                        .get(&manifest.guid)
                        .cloned()
                        .unwrap_or_default(),
                    None => read_configuration(&entry.directory, &manifest)?,
                };
                entry.manifest_text = content.clone();
                entry.assets = assets;
                let guid = manifest.guid.clone();
                registry.register_manifest(manifest)?;
                registry.configurations.insert(guid, configuration);
                *registry.directories.last_mut().expect("刚注册的插件") = entry.directory.clone();
                Ok::<(), io::Error>(())
            })();
            if let Err(error) = result {
                entry.diagnostics.push(Diagnostic {
                    plugin: entry
                        .manifest
                        .as_ref()
                        .map(|manifest| manifest.guid.clone()),
                    level: DiagnosticLevel::Error,
                    message: crate::i18n::display::context(path.display(), error),
                });
            }
            registry
                .diagnostics
                .extend(entry.diagnostics.iter().cloned());
            registry.entries.push(entry);
        }
        Ok(registry)
    }

    /// 完整校验后一次加入，失败不会留下部分注册项。
    pub fn register(&mut self, mut manifest: Manifest) -> io::Result<()> {
        manifest.guid.make_ascii_lowercase();
        self.register_manifest(Arc::new(manifest))
    }

    pub(super) fn register_manifest(&mut self, manifest: Arc<Manifest>) -> io::Result<()> {
        validate_manifest(&manifest)?;
        if self
            .manifests
            .iter()
            .any(|item| item.guid.eq_ignore_ascii_case(&manifest.guid))
        {
            return Err(invalid(message::err_plugin_duplicate_guid(&manifest.guid)));
        }
        let plugin = self.manifests.len();
        for (kind, items) in [
            (0, &manifest.buttons),
            (1, &manifest.sticks),
            (2, &manifest.triggers),
        ] {
            for (control, item) in items.iter().enumerate() {
                let key = Arc::new(ControlId {
                    plugin: manifest.guid.clone(),
                    id: item.id.clone(),
                });
                self.locations[kind].insert(key.clone(), (plugin, control));
                match kind {
                    0 => self.buttons.push(ButtonTarget(key)),
                    1 => self.sticks.push(StickTarget(key)),
                    _ => self.triggers.push(TriggerTarget(key)),
                }
            }
        }
        self.manifests.push(manifest);
        self.directories.push(PathBuf::new());
        Ok(())
    }

    pub fn manifests(&self) -> &[Arc<Manifest>] {
        &self.manifests
    }

    /// 可选主题按声明枚举；停用插件的主题不进入全局设置。
    pub fn themes(
        &self,
    ) -> impl Iterator<Item = (&Manifest, &padnorm_plugin_api::ThemeDeclaration)> {
        self.manifests.iter().flat_map(|manifest| {
            #[cfg(windows)]
            let enabled = self.enabled(&manifest.guid);
            #[cfg(not(windows))]
            let enabled = true;
            manifest
                .themes
                .iter()
                .filter(move |_| enabled)
                .map(move |theme| (manifest.as_ref(), theme))
        })
    }

    #[cfg(windows)]
    pub(crate) fn theme_plugin(&self, selection: &ControlId) -> Option<usize> {
        self.manifests.iter().position(|manifest| {
            manifest.guid == selection.plugin
                && self.enabled(&manifest.guid)
                && manifest.themes.iter().any(|theme| theme.id == selection.id)
        })
    }

    /// 按目录顺序返回两种安装来源的条目，包括声明失败的插件。
    pub fn entries(&self) -> &[PluginEntry] {
        &self.entries
    }

    pub(crate) fn configuration(&self, guid: &str) -> padnorm_plugin_api::Configuration {
        let mut configuration = self.configurations.get(guid).cloned().unwrap_or_default();
        configuration
            .fields
            .retain(|field| field.scope == ConfigScope::Global);
        #[cfg(windows)]
        if let Some(preference) = self.preferences.get(guid) {
            for field in &mut configuration.fields {
                if let Some(value) = preference.config.get(&field.id) {
                    apply_config_value(&mut field.control, value);
                }
            }
        }
        configuration
    }

    pub(crate) fn local_fields<'a>(
        &'a self,
        guid: &str,
    ) -> impl Iterator<Item = &'a ConfigField> + use<'a> {
        self.configurations
            .get(guid)
            .into_iter()
            .flat_map(|configuration| &configuration.fields)
            .filter(|field| field.scope == ConfigScope::Binding)
    }

    pub fn diagnostics(&self) -> &[Diagnostic] {
        &self.diagnostics
    }

    #[cfg(windows)]
    fn load_icons(&mut self, manifest: &Manifest, directory: &Path) -> Vec<Diagnostic> {
        let mut diagnostics = Vec::new();
        let paths: BTreeSet<_> = manifest
            .logo
            .iter()
            .chain(
                manifest
                    .buttons
                    .iter()
                    .chain(&manifest.sticks)
                    .chain(&manifest.triggers)
                    .filter_map(|control| control.icon.as_ref()),
            )
            .collect();
        for file in paths {
            let path = Path::new(file);
            match crate::paths::checked_target(Some(directory), path)
                .and_then(|path| resvg::tiny_skia::Pixmap::load_png(path).map_err(io::Error::other))
            {
                Ok(image) => {
                    self.icons
                        .insert(directory.join(path), Arc::new(PngIcon::from_pixmap(image)));
                }
                Err(error) => diagnostics.push(Diagnostic {
                    plugin: Some(manifest.guid.clone()),
                    level: DiagnosticLevel::Warning,
                    message: message::err_plugin_icon(
                        &(localized_text(&manifest.name, manifest.default_language.as_deref())),
                        &(directory.join(path).display()),
                        &error,
                    ),
                }),
            }
        }
        diagnostics
    }

    #[cfg(windows)]
    pub fn logo(&self, entry: &PluginEntry) -> Option<&PngIcon> {
        self.logo_asset(entry).map(Arc::as_ref)
    }

    #[cfg(windows)]
    pub(crate) fn logo_asset(&self, entry: &PluginEntry) -> Option<&Arc<PngIcon>> {
        let path = entry.manifest.as_ref()?.logo.as_ref()?;
        self.icons.get(&entry.directory.join(path))
    }

    #[cfg(windows)]
    pub(crate) fn button_icon(&self, target: &ButtonTarget) -> Option<&Arc<PngIcon>> {
        let (plugin, control) = target.location(self)?;
        let path = self.manifests[plugin].buttons[control].icon.as_ref()?;
        self.icons.get(&self.directories[plugin].join(path))
    }

    /// 自动枚举各插件表，保留每张表内的声明顺序和显示名称。
    pub fn controls(&self) -> impl Iterator<Item = (Control, &ControlDeclaration)> {
        self.manifests.iter().flat_map(|manifest| {
            let id = |item: &ControlDeclaration| ControlId {
                plugin: manifest.guid.clone(),
                id: item.id.clone(),
            };
            manifest
                .sticks
                .iter()
                .map(move |item| (Control::Stick(id(item)), item))
                .chain(
                    manifest
                        .buttons
                        .iter()
                        .map(move |item| (Control::Button(Button::Plugin(id(item))), item)),
                )
                .chain(
                    manifest
                        .triggers
                        .iter()
                        .map(move |item| (Control::Trigger(id(item)), item)),
                )
        })
    }

    /// 现有实体按键、左右摇杆与插件项合成同一份类型列表。
    pub fn controls_for_device(&self, device_id: &str) -> io::Result<Vec<Control>> {
        let device = device(device_id)?;
        Ok(device
            .controls()
            .chain(self.controls().map(|(control, _)| control))
            .collect())
    }
}

fn device(
    id: &str,
) -> io::Result<&'static crate::mapping::gamepad::device::models::DeviceDefinition> {
    crate::mapping::gamepad::device::models::find(id)
        .ok_or_else(|| invalid(message::err_unknown_device(&id)))
}

/// 图标与配置文件的加载时元数据；与清单原文一起构成目录复用判据。
fn asset_metadata(
    manifest: &Manifest,
    directory: &Path,
) -> Vec<(PathBuf, Option<(std::time::SystemTime, u64)>)> {
    let mut paths: BTreeSet<_> = manifest
        .logo
        .iter()
        .chain(
            manifest
                .buttons
                .iter()
                .chain(&manifest.sticks)
                .chain(&manifest.triggers)
                .filter_map(|control| control.icon.as_ref()),
        )
        .collect();
    if let Some(config) = &manifest.config {
        paths.insert(config);
    }
    paths
        .into_iter()
        .map(|path| {
            let path = Path::new(path);
            let meta = crate::paths::checked_target(Some(directory), path)
                .and_then(fs::metadata)
                .ok()
                .and_then(|m| m.modified().ok().map(|modified| (modified, m.len())));
            (path.to_owned(), meta)
        })
        .collect()
}

#[cfg(test)]
#[path = "../../tests/src/plugins/registry_test.rs"]
mod tests;
