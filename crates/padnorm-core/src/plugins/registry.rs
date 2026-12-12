//! 插件条目、控件索引与不可变注册快照。

use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::path::Path;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::OnceLock;
use std::sync::RwLock;
use std::sync::atomic::AtomicU64;
use std::sync::atomic::Ordering;

use files::checked_target;
use files::read_text;
use padnorm_message::Text;
use padnorm_message::message;
use padnorm_plugin_api::Button;
use padnorm_plugin_api::ConfigField;
use padnorm_plugin_api::ConfigScope;
use padnorm_plugin_api::Control;
use padnorm_plugin_api::ControlDeclaration;
use padnorm_plugin_api::ControlId;
use padnorm_plugin_api::DiagnosticLevel;
use padnorm_plugin_api::Manifest;
use serde::Deserialize;

use super::manifest::invalid;
use super::manifest::read_configuration;
use super::manifest::validate_guid;
use super::manifest::validate_id;
use super::manifest::validate_manifest;
use super::preferences::Preference;
use super::preferences::with_preferences;
use crate::integrations::errors::to_text;
#[cfg(padnorm_desktop)]
use crate::integrations::output::Event;
#[cfg(padnorm_desktop)]
use crate::integrations::output::Output;

/// 宿主的插件诊断，携带可在显示时翻译的正文。
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Diagnostic {
    pub plugin: Option<String>,
    pub level: DiagnosticLevel,
    pub message: Text,
}

/// 收集已经接入的插件声明；不负责脚本加载或插件算法。
#[derive(Clone, Debug, Default)]
pub struct Registry {
    entries: Vec<PluginEntry>,
    installed: BTreeMap<PluginSource, BTreeMap<String, usize>>,
    pub(super) manifests: Vec<Arc<Manifest>>,
    buttons: Vec<ButtonTarget>,
    pub(super) directories: Vec<PathBuf>,
    sticks: Vec<StickTarget>,
    triggers: Vec<TriggerTarget>,
    diagnostics: Vec<Diagnostic>,
    pub(super) configurations: BTreeMap<String, padnorm_plugin_api::Configuration>,
    button_locations: BTreeMap<ButtonTarget, (usize, usize)>,
    stick_locations: BTreeMap<StickTarget, (usize, usize)>,
    trigger_locations: BTreeMap<TriggerTarget, (usize, usize)>,
    pub(crate) preferences: BTreeMap<String, Preference>,
}

/// 安装来源只决定目录和管理页面，插件及映射身份仍使用 GUID。
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum PluginSource {
    Offline,
    Online,
}

impl PluginSource {
    pub(super) const ALL: [Self; 2] = [Self::Offline, Self::Online];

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
    /// 配置文件的加载时元数据，与清单原文一起决定能否复用配置。
    configuration_stamp: Option<(std::time::SystemTime, u64)>,
}

impl PluginEntry {
    /// 已安装清单的修改时间，随注册快照读取。
    pub fn updated_at(&self) -> Option<std::time::SystemTime> {
        self.updated_at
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

static REGISTRY: OnceLock<RwLock<Arc<Registry>>> = OnceLock::new();
// 首次扫描失败可重试；初始快照与后续更新串行投递。
static REGISTRY_WRITE: std::sync::Mutex<()> = std::sync::Mutex::new(());
// 快照代数只在发布时递增；设备线程据此跳过逐帧的注册表读锁。
static REGISTRY_VERSION: AtomicU64 = AtomicU64::new(0);

/// 调用方必须先读代数再取快照，保证记录的代数不超前于实际持有的快照。
#[cfg(padnorm_desktop)]
pub(crate) fn registry_version() -> u64 {
    REGISTRY_VERSION.load(Ordering::Acquire)
}

pub(crate) fn directory() -> io::Result<PathBuf> {
    Ok(std::env::current_exe()?
        .parent()
        .ok_or_else(|| invalid(message::err_program_directory()))?
        .join("plugins"))
}

/// 首次调用在后台或设备线程加载；管理操作完成后统一发布新快照。
pub fn registry() -> io::Result<Arc<Registry>> {
    registry_slot()?
        .read()
        .map(|snapshot| snapshot.clone())
        .map_err(|error| invalid(error.to_string()))
}

fn registry_slot() -> io::Result<&'static RwLock<Arc<Registry>>> {
    if let Some(slot) = REGISTRY.get() {
        return Ok(slot);
    }
    let _write = REGISTRY_WRITE
        .lock()
        .map_err(|error| invalid(error.to_string()))?;
    if let Some(slot) = REGISTRY.get() {
        return Ok(slot);
    }
    let registry = Arc::new(with_preferences(Registry::load(&directory()?)?)?);
    let slot = REGISTRY.get_or_init(|| RwLock::new(registry));
    REGISTRY_VERSION.fetch_add(1, Ordering::Release);
    Ok(slot)
}

#[cfg(padnorm_desktop)]
pub(crate) fn publish_current(output: &Output) -> io::Result<()> {
    let slot = registry_slot()?;
    let _write = REGISTRY_WRITE
        .lock()
        .map_err(|error| invalid(error.to_string()))?;
    let registry = slot
        .read()
        .map_err(|error| invalid(error.to_string()))?
        .clone();
    output.emit(Event::PluginRegistry(registry));
    Ok(())
}

#[cfg(padnorm_desktop)]
pub(crate) fn publish(registry: Registry, output: &Output) -> io::Result<()> {
    let slot = registry_slot()?;
    let _write = REGISTRY_WRITE
        .lock()
        .map_err(|error| invalid(error.to_string()))?;
    let registry = Arc::new(registry);
    *slot.write().map_err(|error| invalid(error.to_string()))? = registry.clone();
    REGISTRY_VERSION.fetch_add(1, Ordering::Release);
    // 投递期间只串行写入，读者可读取已提交的快照。
    output.emit(Event::PluginRegistry(registry));
    Ok(())
}

/// 绑定与局部配置使用同一 GUID 格式，保留旧插件标识和控件 ID 的大小写。
pub(crate) fn deserialize_control_id<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<ControlId, D::Error> {
    let mut key = ControlId::deserialize(deserializer)?;
    if validate_guid(&key.plugin).is_ok() {
        key.plugin.make_ascii_lowercase();
    }
    Ok(key)
}

// 三类引用共享读写；未加载声明只停用绑定，不阻止整份配置读取。
macro_rules! control_target {
    ($name:ident, $field:ident, $list:ident, $locations:ident) => {
        #[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd)]
        pub struct $name(Arc<ControlId>);

        impl $name {
            pub fn key(&self) -> &ControlId {
                &self.0
            }
            fn register(registry: &mut Registry, manifest: &Manifest) {
                let plugin = registry.manifests.len();
                for (control, item) in manifest.$field.iter().enumerate() {
                    let target = Self(Arc::new(ControlId {
                        plugin: manifest.guid.clone(),
                        id: item.id.clone(),
                    }));
                    registry
                        .$locations
                        .insert(target.clone(), (plugin, control));
                    registry.$field.push(target);
                }
            }
            fn location(&self, registry: &Registry) -> Option<(usize, usize)> {
                registry.$locations.get(self).copied()
            }
            pub(crate) fn plugin(&self, registry: &Registry) -> Option<usize> {
                self.location(registry).map(|(plugin, _)| plugin)
            }
            #[cfg(padnorm_desktop)]
            pub fn declaration<'a>(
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
                let key = deserialize_control_id(deserializer)?;
                validate_id(&key.plugin).map_err(serde::de::Error::custom)?;
                validate_id(&key.id).map_err(serde::de::Error::custom)?;
                Ok(Self(Arc::new(key)))
            }
        }
        impl Registry {
            pub fn $list(&self) -> &[$name] {
                &self.$field
            }
        }
    };
}
control_target!(ButtonTarget, buttons, button_targets, button_locations);
control_target!(StickTarget, sticks, sticks, stick_locations);
control_target!(TriggerTarget, triggers, triggers, trigger_locations);

impl ButtonTarget {
    /// 返回由当前注册快照选中的插件声明所指定的图标路径。
    pub fn icon_path(&self, registry: &Registry) -> Option<PathBuf> {
        let (plugin, control) = self.location(registry)?;
        let icon = registry.manifests[plugin].buttons[control]
            .icon
            .as_deref()?;
        Some(registry.directories[plugin].join(icon))
    }
}

impl Registry {
    /// 仅扫描 offline 和 online 下的直属插件目录，不兼容旧的平铺目录。
    pub fn load(directory: &Path) -> io::Result<Self> {
        Self::read_directory(directory, None)
    }

    /// 刷新时保留已注册目录的 GUID 归属，后出现的重复项不能取代它。
    #[cfg(any(padnorm_desktop, test))]
    pub(crate) fn reload(&self, directory: &Path) -> io::Result<Self> {
        Self::read_directory(directory, Some(self))
    }

    fn read_directory(directory: &Path, previous: Option<&Self>) -> io::Result<Self> {
        let mut paths = Vec::new();
        for source in PluginSource::ALL {
            let root = directory.join(source.folder());
            let entries = match checked_target(Some(directory), Path::new(source.folder()))
                .and_then(fs::read_dir)
            {
                Ok(entries) => entries,
                Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
                Err(error) => {
                    return Err(io::Error::new(
                        error.kind(),
                        message::err_plugin_directory(&root, &to_text(&error)).with_source(error),
                    ));
                }
            };
            for entry in entries {
                let entry = entry?;
                if entry.file_type()?.is_dir() {
                    paths.push((source, entry.path()));
                }
            }
        }
        paths.sort_by(|a, b| a.1.cmp(&b.1));
        // 注册前先发现跨来源 GUID 冲突，避免扫描顺序决定哪个插件能够运行。
        let mut declarations = Vec::new();
        let mut origins = BTreeMap::new();
        let mut conflicts = BTreeSet::new();
        for (source, directory) in paths {
            let prior = previous.and_then(|registry| {
                registry
                    .entries
                    .iter()
                    .find(|item| item.directory == directory)
            });
            let manifest_path = checked_target(Some(&directory), Path::new("manifest.yaml"));
            let updated_at = manifest_path
                .as_ref()
                .ok()
                .and_then(|path| fs::metadata(path).ok()?.modified().ok());
            let (content, manifest) = match manifest_path.and_then(|path| read_text(&path)) {
                Ok(content) => {
                    let cached = prior
                        .filter(|entry| entry.manifest_text.as_deref() == Some(content.as_str()))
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
            if let Ok(manifest) = &manifest
                && origins
                    .insert(manifest.guid.clone(), source)
                    .is_some_and(|origin| origin != source)
            {
                conflicts.insert(manifest.guid.clone());
            }
            declarations.push((source, directory, content, manifest, updated_at, prior));
        }
        // 先确认原目录仍可注册，再按目录顺序建立索引，避免排序靠前的新副本抢占 GUID。
        let mut owners = BTreeMap::new();
        let mut candidates = Vec::with_capacity(declarations.len());
        for (source, directory, content, manifest, updated_at, prior) in declarations {
            let mut entry = PluginEntry {
                source,
                directory,
                manifest: None,
                diagnostics: Vec::new(),
                updated_at,
                manifest_text: None,
                configuration_stamp: None,
            };
            let result = (|| {
                let manifest = manifest?;
                entry.manifest = Some(manifest.clone());
                let owner = prior.filter(|item| {
                    item.is_registered()
                        && item
                            .manifest
                            .as_ref()
                            .is_some_and(|old| old.guid == manifest.guid)
                });
                if conflicts.contains(&manifest.guid) && owner.is_none() {
                    let occupied = previous.is_some_and(|registry| {
                        registry
                            .manifests
                            .iter()
                            .any(|item| item.guid == manifest.guid)
                    });
                    return Err(invalid(if occupied {
                        message::err_plugin_guid_occupied(&manifest.guid)
                    } else {
                        message::err_plugin_guid_sources(&manifest.guid)
                    }));
                }
                let stamp = configuration_stamp(&manifest, &entry.directory);
                // 清单和配置文件未变化时复用既有配置。
                let cached = owner
                    .filter(|item| {
                        item.manifest_text == content
                            && (manifest.config.is_none() || stamp.is_some())
                            && item.configuration_stamp == stamp
                    })
                    .and(previous)
                    .and_then(|registry| registry.configurations.get(&manifest.guid));
                let configuration = match cached {
                    Some(configuration) => configuration.clone(),
                    None => read_configuration(&entry.directory, &manifest)?,
                };
                validate_manifest(&manifest)?;
                if let Some(owner) = owner {
                    owners.insert(manifest.guid.clone(), owner.directory.as_path());
                }
                entry.manifest_text = content;
                entry.configuration_stamp = stamp;
                Ok((manifest, configuration))
            })();
            candidates.push((entry, result));
        }
        let mut registry = Self::default();
        for (mut entry, result) in candidates {
            let result = result.and_then(|(manifest, configuration)| {
                if owners
                    .get(&manifest.guid)
                    .is_some_and(|&path| path != entry.directory)
                {
                    return Err(invalid(message::err_plugin_guid_occupied(&manifest.guid)));
                }
                let guid = manifest.guid.clone();
                registry.register_validated(manifest, entry.directory.clone())?;
                registry.configurations.insert(guid, configuration);
                Ok(())
            });
            if let Err(error) = result {
                entry.diagnostics.push(Diagnostic {
                    plugin: entry
                        .manifest
                        .as_ref()
                        .map(|manifest| manifest.guid.clone()),
                    level: DiagnosticLevel::Error,
                    message: message::message_context(
                        &entry.directory.join("manifest.yaml"),
                        &to_text(&error),
                    ),
                });
            }
            registry
                .diagnostics
                .extend(entry.diagnostics.iter().cloned());
            if let Some(manifest) = &entry.manifest {
                let index = registry.entries.len();
                let installed = registry.installed.entry(entry.source).or_default();
                if entry.is_registered() {
                    installed.insert(manifest.guid.clone(), index);
                } else {
                    installed.entry(manifest.guid.clone()).or_insert(index);
                }
            }
            registry.entries.push(entry);
        }
        Ok(registry)
    }

    /// 完整校验后一次加入，失败不会留下部分注册项。
    pub fn register(&mut self, mut manifest: Manifest) -> io::Result<()> {
        manifest.guid.make_ascii_lowercase();
        self.register_manifest(Arc::new(manifest), PathBuf::new())
    }

    pub(super) fn register_manifest(
        &mut self,
        manifest: Arc<Manifest>,
        directory: PathBuf,
    ) -> io::Result<()> {
        validate_manifest(&manifest)?;
        self.register_validated(manifest, directory)
    }

    fn register_validated(
        &mut self,
        manifest: Arc<Manifest>,
        directory: PathBuf,
    ) -> io::Result<()> {
        if self
            .manifests
            .iter()
            .any(|item| item.guid.eq_ignore_ascii_case(&manifest.guid))
        {
            return Err(invalid(message::err_plugin_duplicate_guid(&manifest.guid)));
        }
        ButtonTarget::register(self, &manifest);
        StickTarget::register(self, &manifest);
        TriggerTarget::register(self, &manifest);
        self.manifests.push(manifest);
        self.directories.push(directory);
        Ok(())
    }

    pub fn manifests(&self) -> &[Arc<Manifest>] {
        &self.manifests
    }

    /// 可选主题按声明枚举；停用插件的主题不进入全局设置。
    pub fn themes(
        &self,
    ) -> impl Iterator<Item = (&Manifest, &padnorm_plugin_api::ThemeDeclaration)> {
        self.manifests
            .iter()
            .filter(|manifest| self.enabled(&manifest.guid))
            .flat_map(|manifest| {
                manifest
                    .themes
                    .iter()
                    .map(move |theme| (manifest.as_ref(), theme))
            })
    }

    pub fn enabled(&self, guid: &str) -> bool {
        self.preferences.get(guid).is_none_or(|item| item.enabled)
    }

    /// 注册失败的目录不能沿用同 GUID 插件的启用状态。
    pub fn entry_enabled(&self, entry: &PluginEntry) -> bool {
        entry.is_registered()
            && entry
                .manifest
                .as_ref()
                .is_some_and(|item| self.enabled(&item.guid))
    }

    #[cfg(padnorm_desktop)]
    pub fn last_used(&self, guid: &str) -> u64 {
        self.preferences.get(guid).map_or(0, |item| item.last_used)
    }

    pub(crate) fn theme_plugin(&self, selection: &ControlId) -> Option<usize> {
        self.manifests.iter().position(|manifest| {
            manifest.guid == selection.plugin
                && self.enabled(&manifest.guid)
                && manifest.themes.iter().any(|theme| theme.id == selection.id)
        })
    }

    pub fn has_theme(&self, selection: &ControlId) -> bool {
        self.theme_plugin(selection).is_some()
    }

    /// 按目录顺序返回两种安装来源的条目，包括声明失败的插件。
    pub fn entries(&self) -> &[PluginEntry] {
        &self.entries
    }

    /// 同一来源优先定位已注册目录，仅有失败项时仍可修复或卸载首个目录。
    pub fn installed(&self, source: PluginSource, guid: &str) -> Option<&PluginEntry> {
        let index = *self.installed.get(&source)?.get(guid)?;
        Some(&self.entries[index])
    }

    pub fn configuration(&self, guid: &str) -> padnorm_plugin_api::Configuration {
        let mut configuration = self.configurations.get(guid).cloned().unwrap_or_default();
        configuration
            .fields
            .retain(|field| field.scope == ConfigScope::Global);
        if let Some(preference) = self.preferences.get(guid) {
            for field in &mut configuration.fields {
                if let Some(value) = preference.config.get(&field.id) {
                    field.control.apply_value(value);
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

fn device(id: &str) -> io::Result<&'static padnorm_gamepad::models::DeviceDefinition> {
    padnorm_gamepad::models::find(id).ok_or_else(|| invalid(message::err_unknown_device(id)))
}

fn configuration_stamp(
    manifest: &Manifest,
    directory: &Path,
) -> Option<(std::time::SystemTime, u64)> {
    let path = Path::new(manifest.config.as_deref()?);
    let metadata = checked_target(Some(directory), path)
        .and_then(fs::metadata)
        .ok()?;
    Some((metadata.modified().ok()?, metadata.len()))
}

#[cfg(test)]
#[path = "../../tests/src/plugins/registry_test.rs"]
mod tests;
