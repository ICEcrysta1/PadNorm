//! 声明式插件注册与控件枚举；协议适配由各设备所属模块实现。

#[cfg(windows)]
use std::sync::atomic::{AtomicU64, Ordering};
use std::{
    borrow::Cow,
    collections::{BTreeMap, BTreeSet},
    fs, io,
    path::{Path, PathBuf},
    sync::{Arc, OnceLock, RwLock},
};

mod lua;
#[cfg(windows)]
pub(crate) mod manager;
pub mod repository;
#[cfg(windows)]
pub(crate) mod runtime;
#[cfg(windows)]
mod worker;
#[cfg(windows)]
pub(crate) use worker::run_if_requested;

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub(crate) struct PluginInput {
    pub(crate) frame: padnorm_plugin_api::InputFrame,
    /// 当前有效曲线；Lua 的 host.curves 只保留稳定函数，这里更新其求值数据。
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) curves: BTreeMap<String, AxisCurve>,
    /// 当前有效绑定来源；独立于局部配置字段，供宿主判断是否需要 Reset。
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) sources: BTreeMap<String, String>,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub(crate) enum AxisCurve {
    Stick(crate::mapping::StickConfig),
    Trigger(crate::mapping::TriggerConfig),
}

#[derive(serde::Serialize, serde::Deserialize)]
enum Request {
    Theme(
        Manifest,
        padnorm_plugin_api::Configuration,
        crate::settings::Language,
        String,
    ),
    Load(crate::settings::Language),
    Init(Manifest, padnorm_plugin_api::Configuration),
    Language(crate::settings::Language),
    Input {
        generation: u64,
        context: u64,
        reset: Option<padnorm_plugin_api::ResetReason>,
        input: PluginInput,
    },
    Stop,
}

#[derive(serde::Serialize, serde::Deserialize)]
enum Response {
    Theme(padnorm_plugin_api::ThemeColors),
    Ready,
    Output {
        generation: u64,
        context: u64,
        output: padnorm_plugin_api::OutputFrame,
    },
    Update {
        generation: u64,
        context: u64,
        output: padnorm_plugin_api::OutputFrame,
    },
    Warning(String),
    Error(String),
}

async fn send_message(
    writer: &mut (impl tokio::io::AsyncWrite + Unpin),
    message: &impl serde::Serialize,
) -> io::Result<()> {
    use tokio::io::AsyncWriteExt;
    let bytes = serde_json::to_vec(message).map_err(io::Error::other)?;
    writer
        .write_all(&(bytes.len() as u32).to_le_bytes())
        .await?;
    writer.write_all(&bytes).await?;
    writer.flush().await
}

async fn receive_message<T: serde::de::DeserializeOwned>(
    reader: &mut (impl tokio::io::AsyncRead + Unpin),
) -> io::Result<T> {
    use tokio::io::AsyncReadExt;
    let mut length = [0; 4];
    reader.read_exact(&mut length).await?;
    let mut bytes = vec![0; u32::from_le_bytes(length) as usize];
    reader.read_exact(&mut bytes).await?;
    serde_json::from_slice(&bytes).map_err(io::Error::other)
}

use padnorm_plugin_api::{
    Button, ConfigControl, ConfigField, ConfigScope, ConfigValue, Control, ControlDeclaration,
    ControlId, DEFAULT_LANGUAGE, Diagnostic, DiagnosticLevel, Manifest, Stick, Trigger,
};

/// 收集已经接入的插件声明；不负责脚本加载或插件算法。
#[derive(Clone, Debug, Default)]
pub struct Registry {
    entries: Vec<PluginEntry>,
    manifests: Vec<Manifest>,
    buttons: Vec<ButtonTarget>,
    directories: Vec<PathBuf>,
    sticks: Vec<StickTarget>,
    triggers: Vec<TriggerTarget>,
    diagnostics: Vec<Diagnostic>,
    configurations: BTreeMap<String, padnorm_plugin_api::Configuration>,
    keys: BTreeMap<usize, ControlId>,
    locations: BTreeMap<(u8, usize), (usize, usize)>,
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
    pub manifest: Option<Manifest>,
    pub diagnostics: Vec<Diagnostic>,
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

/// 展示时使用当前语言，原始译文随声明保留，语言切换无需重读文件。
pub(crate) fn localized_text<'a>(
    text: &'a padnorm_plugin_api::LocalizedText,
    default_language: Option<&str>,
) -> &'a str {
    let language = match crate::i18n::language() {
        crate::settings::Language::ZhHans => "zh-hans",
        crate::settings::Language::ZhHant => "zh-hant",
        crate::settings::Language::En => "en",
        crate::settings::Language::Ja => "ja",
        crate::settings::Language::Ko => "ko",
        crate::settings::Language::Fr => "fr",
        crate::settings::Language::De => "de",
    };
    text.get(language, default_language.unwrap_or(DEFAULT_LANGUAGE))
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
    fn from_pixmap(image: resvg::tiny_skia::Pixmap) -> Self {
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

// 进程内按插件 GUID 和控件 ID 分配轻量引用，刷新不改变已有草稿的身份。
static REFERENCES: RwLock<Vec<ControlId>> = RwLock::new(Vec::new());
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

fn retain_reference(mut key: ControlId) -> usize {
    if validate_guid(&key.plugin).is_ok() {
        key.plugin.make_ascii_lowercase();
    }
    let mut references = REFERENCES.write().expect("插件引用锁已中毒");
    if let Some(index) = references.iter().position(|item| item == &key) {
        index
    } else {
        references.push(key);
        references.len() - 1
    }
}

pub(crate) fn directory() -> io::Result<PathBuf> {
    Ok(std::env::current_exe()?
        .parent()
        .ok_or_else(|| invalid(i18n!(err_program_directory)))?
        .join("plugins"))
}

/// 不可变快照可供设备与界面各自持有；管理操作完成后统一发布新快照。
pub fn registry() -> io::Result<Arc<Registry>> {
    if let Some(slot) = REGISTRY.get() {
        return Ok(slot.read().expect("插件注册表锁已中毒").clone());
    }
    let _init = REGISTRY_INIT
        .lock()
        .map_err(|error| invalid(error.to_string()))?;
    if let Some(slot) = REGISTRY.get() {
        return Ok(slot.read().expect("插件注册表锁已中毒").clone());
    }
    let registry = Registry::load(&directory()?)?;
    #[cfg(windows)]
    let registry = manager::with_preferences(registry)?;
    let slot = REGISTRY.get_or_init(|| RwLock::new(Arc::new(registry)));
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
        #[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
        pub(crate) struct $name(usize);

        impl $name {
            pub(crate) fn key(self, registry: &Registry) -> ControlId {
                self.key_with_registry(Some(registry))
            }
            pub(crate) fn key_with_registry(self, registry: Option<&Registry>) -> ControlId {
                registry
                    .and_then(|registry| registry.keys.get(&self.0))
                    .cloned()
                    .unwrap_or_else(|| REFERENCES.read().expect("插件引用锁已中毒")[self.0].clone())
            }
            pub(crate) fn location(self, registry: &Registry) -> Option<(usize, usize)> {
                registry.locations.get(&($kind, self.0)).copied()
            }
            pub(crate) fn plugin(self, registry: &Registry) -> Option<usize> {
                self.location(registry).map(|(plugin, _)| plugin)
            }
        }
        impl serde::Serialize for $name {
            fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                REFERENCES.read().expect("插件引用锁已中毒")[self.0].serialize(serializer)
            }
        }
        impl<'de> serde::Deserialize<'de> for $name {
            fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
                let key = ControlId::deserialize(deserializer)?;
                validate_id(&key.plugin).map_err(serde::de::Error::custom)?;
                validate_id(&key.id).map_err(serde::de::Error::custom)?;
                Ok(Self(retain_reference(key)))
            }
        }
        impl std::fmt::Display for $name {
            fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                let registry = registry().map_err(|_| std::fmt::Error)?;
                if let Some((plugin, control)) = self.location(&registry) {
                    let manifest = &registry.manifests[plugin];
                    write!(
                        formatter,
                        "{} / {}",
                        localized_text(&manifest.name, manifest.default_language.as_deref()),
                        localized_text(
                            &manifest.$field[control].name,
                            manifest.default_language.as_deref()
                        )
                    )
                } else {
                    let key = self.key(&registry);
                    write!(
                        formatter,
                        "{}",
                        i18n!(err_plugin_unloaded, key.plugin, key.id)
                    )
                }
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
            let entries = match fs::read_dir(&root) {
                Ok(entries) => entries,
                Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
                Err(error) => {
                    return Err(io::Error::new(
                        error.kind(),
                        i18n!(err_plugin_directory, root.display(), error = error),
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
            let (content, manifest) = match fs::read_to_string(&path) {
                Ok(content) => {
                    let manifest = serde_saphyr::from_str::<Manifest>(&content)
                        .map_err(|error| invalid(error.to_string()))
                        .map(|mut manifest| {
                            manifest.guid.make_ascii_lowercase();
                            manifest
                        });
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
            declarations.push((source, path, content, manifest));
        }
        let mut registry = Self::default();
        for (source, path, content, manifest) in declarations {
            let mut entry = PluginEntry {
                source,
                directory: path.parent().unwrap().to_owned(),
                manifest: None,
                diagnostics: Vec::new(),
                manifest_text: None,
                assets: Vec::new(),
            };
            let result = (|| {
                let manifest = manifest?;
                entry.manifest = Some(manifest.clone());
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
                                && item.assets.iter().all(|(path, meta)| {
                                    fs::metadata(path)
                                        .ok()
                                        .and_then(|m| m.modified().ok().map(|t| (t, m.len())))
                                        == *meta
                                })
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
                            return Err(invalid(i18n!(err_plugin_guid_occupied, manifest.guid)));
                        }
                        None => {
                            return Err(invalid(i18n!(err_plugin_guid_sources, manifest.guid)));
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
                entry.assets = asset_metadata(&manifest, &entry.directory);
                let guid = manifest.guid.clone();
                registry.register(manifest)?;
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
                    message: format!("{}：{error}", path.display()),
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
        validate_manifest(&manifest)?;
        manifest.guid.make_ascii_lowercase();
        if self
            .manifests
            .iter()
            .any(|item| item.guid.eq_ignore_ascii_case(&manifest.guid))
        {
            return Err(invalid(i18n!(err_plugin_duplicate_guid, manifest.guid)));
        }
        let plugin = self.manifests.len();
        for (kind, items) in [
            (0, &manifest.buttons),
            (1, &manifest.sticks),
            (2, &manifest.triggers),
        ] {
            for (control, item) in items.iter().enumerate() {
                let key = ControlId {
                    plugin: manifest.guid.clone(),
                    id: item.id.clone(),
                };
                let index = retain_reference(key.clone());
                self.keys.insert(index, key);
                self.locations.insert((kind, index), (plugin, control));
                match kind {
                    0 => self.buttons.push(ButtonTarget(index)),
                    1 => self.sticks.push(StickTarget(index)),
                    _ => self.triggers.push(TriggerTarget(index)),
                }
            }
        }
        self.manifests.push(manifest);
        self.directories.push(PathBuf::new());
        Ok(())
    }

    pub fn manifests(&self) -> &[Manifest] {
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
                .map(move |theme| (manifest, theme))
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
            .map(|path| directory.join(path))
            .collect();
        for path in paths {
            match resvg::tiny_skia::Pixmap::load_png(&path) {
                Ok(image) => {
                    self.icons
                        .insert(path, Arc::new(PngIcon::from_pixmap(image)));
                }
                Err(error) => diagnostics.push(Diagnostic {
                    plugin: Some(manifest.guid.clone()),
                    level: DiagnosticLevel::Warning,
                    message: i18n!(
                        err_plugin_icon,
                        localized_text(&manifest.name, manifest.default_language.as_deref()),
                        path.display(),
                        error = error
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
    pub(crate) fn button_icon(&self, target: ButtonTarget) -> Option<&Arc<PngIcon>> {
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
                .map(move |item| (Control::Stick(Stick::Plugin(id(item))), item))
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
                        .map(move |item| (Control::Trigger(Trigger::Plugin(id(item))), item)),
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

pub(crate) fn device(
    id: &str,
) -> io::Result<&'static crate::mapping::gamepad::device::models::DeviceDefinition> {
    crate::mapping::gamepad::device::models::find(id)
        .ok_or_else(|| invalid(i18n!(err_unknown_device, id = id)))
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
        .map(|path| directory.join(path))
        .collect();
    if let Some(config) = &manifest.config {
        paths.insert(directory.join(config));
    }
    paths
        .into_iter()
        .map(|path| {
            let meta = fs::metadata(&path)
                .ok()
                .and_then(|m| m.modified().ok().map(|modified| (modified, m.len())));
            (path, meta)
        })
        .collect()
}

fn configuration_path(directory: &Path, path: &str) -> io::Result<PathBuf> {
    if path.contains(['\\', ':'])
        || path.split('/').any(|part| {
            part.is_empty() || part == "." || part == ".." || part.ends_with(['.', ' '])
        })
        || matches!(
            path.to_ascii_lowercase().as_str(),
            "manifest.yaml" | "main.lua"
        )
    {
        return Err(invalid(i18n!(err_plugin_config_path)));
    }
    let target = directory.join(path);
    if target.exists()
        && !target
            .canonicalize()?
            .starts_with(directory.canonicalize()?)
    {
        return Err(invalid(i18n!(err_plugin_config_outside)));
    }
    Ok(target)
}

fn read_configuration(
    directory: &Path,
    manifest: &Manifest,
) -> io::Result<padnorm_plugin_api::Configuration> {
    let Some(path) = &manifest.config else {
        return Ok(Default::default());
    };
    let text = fs::read_to_string(configuration_path(directory, path)?)?;
    let configuration = serde_saphyr::from_str(&text).map_err(io::Error::other)?;
    let language = manifest.default_language.as_deref();
    validate_configuration(&configuration, language.unwrap_or(DEFAULT_LANGUAGE))?;
    Ok(configuration)
}

fn is_physical_config_control(control: &Control) -> bool {
    matches!(control, Control::Button(button) if !matches!(button, Button::Plugin(_)))
        || matches!(control, Control::Trigger(Trigger::Left | Trigger::Right))
}

pub(crate) fn apply_config_value(control: &mut ConfigControl, value: &ConfigValue) -> bool {
    match (control, value) {
        (ConfigControl::Toggle { value: current }, ConfigValue::Toggle(value)) => *current = *value,
        (
            ConfigControl::Slider {
                min,
                max,
                value: current,
                ..
            },
            ConfigValue::Slider(value),
        ) if (*min..=*max).contains(value) => *current = *value,
        (ConfigControl::Button { value: current }, ConfigValue::Button(value))
            if value.as_ref().is_none_or(is_physical_config_control) =>
        {
            current.clone_from(value);
        }
        _ => return false,
    }
    true
}

fn validate_configuration(
    configuration: &padnorm_plugin_api::Configuration,
    default_language: &str,
) -> io::Result<()> {
    use padnorm_plugin_api::ConfigControl;
    let mut ids = BTreeSet::new();
    for field in &configuration.fields {
        validate_id(&field.id)?;
        validate_name(
            field
                .name
                .0
                .get(default_language)
                .map_or("", String::as_str),
        )?;
        if !ids.insert(&field.id) {
            return Err(invalid(i18n!(err_plugin_duplicate_field, field.id)));
        }
        match &field.control {
            ConfigControl::Slider {
                min,
                max,
                step,
                value,
                ..
            } if ![min, max, step, value]
                .iter()
                .all(|value| value.is_finite())
                || min >= max
                || *step <= 0.0
                || *step > max - min
                || !(*min..=*max).contains(value) =>
            {
                return Err(invalid(i18n!(err_plugin_slider, field.id)));
            }
            ConfigControl::Button {
                value: Some(control),
            } if !is_physical_config_control(control) => {
                return Err(invalid(i18n!(err_plugin_physical_control, field.id)));
            }
            _ => {}
        }
    }
    for scope in [ConfigScope::Global, ConfigScope::Binding] {
        let mut fields = configuration
            .fields
            .iter()
            .filter(|field| field.scope == scope);
        while let Some(field) = fields.next() {
            if matches!(
                field.control,
                ConfigControl::Slider {
                    pair_with_next: true,
                    ..
                }
            ) && !fields.next().is_some_and(|next| {
                matches!(
                    next.control,
                    ConfigControl::Slider {
                        pair_with_next: false,
                        ..
                    }
                )
            }) {
                return Err(invalid(i18n!(err_plugin_slider_pair, field.id)));
            }
        }
    }
    Ok(())
}

/// 本地声明和在线索引共用的身份字段。
fn validate_identity(
    id: &str,
    guid: &str,
    name: &padnorm_plugin_api::LocalizedText,
    default_language: &str,
) -> io::Result<()> {
    validate_id(id)?;
    validate_guid(guid)?;
    validate_id(default_language)?;
    validate_name(name.0.get(default_language).map_or("", String::as_str))
}

/// 仅校验声明数据，在线预览不会分配控件引用或注册插件。
fn validate_manifest(manifest: &Manifest) -> io::Result<()> {
    let language = manifest.default_language.as_deref();
    let language = language.unwrap_or(DEFAULT_LANGUAGE);
    validate_identity(&manifest.id, &manifest.guid, &manifest.name, language)?;
    if let Some(path) = &manifest.config {
        configuration_path(Path::new("."), path)?;
    }
    for file in &manifest.files {
        validate_relative_file(file)?;
    }
    let mut ids = BTreeSet::new();
    for item in manifest
        .sticks
        .iter()
        .chain(&manifest.buttons)
        .chain(&manifest.triggers)
    {
        validate_id(&item.id)?;
        validate_name(item.name.0.get(language).map_or("", String::as_str))?;
        if !ids.insert(&item.id) {
            return Err(invalid(i18n!(
                err_plugin_duplicate_control,
                manifest.id,
                item.id
            )));
        }
    }
    let mut themes = BTreeSet::new();
    for item in &manifest.themes {
        validate_id(&item.id)?;
        validate_name(item.name.0.get(language).map_or("", String::as_str))?;
        if !themes.insert(&item.id) {
            return Err(invalid(i18n!(err_theme_duplicate, manifest.id, item.id)));
        }
    }
    Ok(())
}

fn validate_relative_file(file: &str) -> io::Result<()> {
    if file.contains(['\\', ':'])
        || file
            .split('/')
            .any(|part| part.is_empty() || part.ends_with(['.', ' ']))
    {
        return Err(invalid(i18n!(err_plugin_relative_file, file = file)));
    }
    Ok(())
}

fn validate_guid(guid: &str) -> io::Result<()> {
    if !guid.split('-').map(str::len).eq([8, 4, 4, 4, 12])
        || !guid
            .bytes()
            .filter(|byte| *byte != b'-')
            .all(|byte| byte.is_ascii_hexdigit())
    {
        return Err(invalid(i18n!(err_plugin_invalid_guid, guid = guid)));
    }
    Ok(())
}

fn validate_id(id: &str) -> io::Result<()> {
    if id.is_empty() || id.trim() != id {
        return Err(invalid(i18n!(err_plugin_invalid_id, id = id)));
    }
    Ok(())
}

fn validate_name(name: &str) -> io::Result<()> {
    if name.trim().is_empty() {
        return Err(invalid(i18n!(err_plugin_empty_name)));
    }
    Ok(())
}

fn invalid(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.into())
}

#[cfg(test)]
#[path = "../tests/src/plugins_test.rs"]
mod tests;
