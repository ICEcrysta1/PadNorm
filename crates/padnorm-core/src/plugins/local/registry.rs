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

use fs_kit::DirectoryRecovery;
use fs_kit::checked_target;
use fs_kit::read_bytes;
use padnorm_message::Text;
use padnorm_message::message;
#[cfg(padnorm_desktop)]
use padnorm_platform::wait::Wake;
use padnorm_plugin_api::ConfigField;
use padnorm_plugin_api::ConfigScope;
use padnorm_plugin_api::ConfigValue;
use padnorm_plugin_api::ConfigValues;
use padnorm_plugin_api::ControlDeclaration;
use padnorm_plugin_api::Manifest;
use serde::Deserialize;

use super::preferences::Preference;
use super::preferences::forget_directory;
use super::preferences::with_preferences;
use crate::integrations::errors::to_text;
#[cfg(padnorm_desktop)]
use crate::integrations::output::Category;
#[cfg(padnorm_desktop)]
use crate::integrations::output::Event;
#[cfg(padnorm_desktop)]
use crate::integrations::output::Output;
use crate::plugins::package::manifest::invalid;
use crate::plugins::package::manifest::needs_input_session;
use crate::plugins::package::manifest::parse_manifest;
use crate::plugins::package::manifest::read_configuration;
use crate::plugins::package::manifest::validate_guid;
use crate::plugins::package::manifest::validate_item_ref;
use crate::plugins::package::manifest::validate_manifest;

/// 宿主保存的插件控件或主题引用。名称和声明顺序不参与身份判断。
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, serde::Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PluginItemRef {
    /// 所属插件的固定 GUID。
    pub plugin: String,
    /// 控件或主题在所属插件内的声明 ID。
    pub id: String,
}

impl PluginItemRef {
    /// GUID 统一转为小写，控件和主题的声明 ID 保留大小写。
    pub fn normalized(mut self) -> io::Result<Self> {
        validate_item_ref(&self.plugin, &self.id)?;
        self.plugin.make_ascii_lowercase();
        Ok(self)
    }

    pub(crate) fn deserialize_normalized<'de, D: serde::Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Self, D::Error> {
        Self::deserialize(deserializer)?
            .normalized()
            .map_err(serde::de::Error::custom)
    }
}

/// 警告保留插件运行，错误拒绝初始化或终止当前插件会话。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DiagnosticLevel {
    Warning,
    Error,
}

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
    cleanup_warnings: Vec<Text>,
    // 目录操作串行，切换中或回滚未完成的插件不能启动。此状态不写入用户偏好。
    pub(super) suspended: Option<PathBuf>,
    installed: BTreeMap<PluginSource, BTreeMap<String, usize>>,
    pub(in crate::plugins) manifests: Vec<Arc<Manifest>>,
    buttons: Vec<ButtonTarget>,
    pub(in crate::plugins) directories: Vec<PathBuf>,
    sticks: Vec<StickTarget>,
    triggers: Vec<TriggerTarget>,
    pub(in crate::plugins) configurations: BTreeMap<String, padnorm_plugin_api::ConfigForm>,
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

/// 安装目录中的一个插件。声明失败的目录也保留，方便查看诊断。
#[derive(Clone, Debug, PartialEq)]
pub struct PluginEntry {
    pub source: PluginSource,
    pub directory: PathBuf,
    pub manifest: Option<Arc<Manifest>>,
    pub diagnostics: Vec<Diagnostic>,
    /// 已安装清单的修改时间，随注册快照读取。
    updated_at: Option<std::time::SystemTime>,
    /// 清单损坏时也保留原始字节，避免卸载时把不同的解析错误当成同一份清单。
    pub(super) manifest_bytes: Option<Vec<u8>>,
    pub(super) unidentified_directory: Option<(u64, u128)>,
    /// 配置文件的加载时元数据，与清单原文一起决定能否复用配置。
    configuration_stamp: Option<(std::time::SystemTime, u64)>,
}

impl PluginEntry {
    pub fn identity(&self) -> io::Result<&Manifest> {
        let manifest = self
            .manifest
            .as_deref()
            .ok_or_else(|| invalid(message::err_plugin_invalid_manifest()))?;
        validate_item_ref(&manifest.guid, &manifest.id)?;
        Ok(manifest)
    }

    pub fn matches_identity(&self, guid: &str, id: &str) -> bool {
        self.manifest
            .as_ref()
            .is_some_and(|manifest| manifest.guid.eq_ignore_ascii_case(guid) && manifest.id == id)
    }

    /// 清单不可读时可回退到普通目录名。安装器生成的 GUID 目录仅用于定位。
    pub fn directory_label(&self) -> Option<&std::ffi::OsStr> {
        self.directory.file_name().filter(|name| {
            !name
                .to_str()
                .is_some_and(|value| validate_guid(value).is_ok())
        })
    }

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

pub(super) fn cleanup_warning(root: &Path, status: DirectoryRecovery) -> Option<Text> {
    let DirectoryRecovery::CleanupPending(error) = status else {
        return None;
    };
    Some(message::message_context(
        &message::err_plugin_cleanup_directory(),
        &message::message_context(&root, &to_text(&error)),
    ))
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
    for warning in &registry.cleanup_warnings {
        output.warning(Category::Plugin, warning.clone());
    }
    output.emit(Event::PluginRegistry(registry));
    Ok(())
}

#[cfg(padnorm_desktop)]
pub(super) fn publish(registry: Registry, wake: &Wake, output: &Output) -> io::Result<()> {
    let slot = registry_slot()?;
    let _write = REGISTRY_WRITE
        .lock()
        .map_err(|error| invalid(error.to_string()))?;
    let registry = Arc::new(registry);
    *slot.write().map_err(|error| invalid(error.to_string()))? = registry.clone();
    REGISTRY_VERSION.fetch_add(1, Ordering::Release);
    // 投递期间只串行写入，读者可读取已提交的快照。
    output.emit(Event::PluginRegistry(registry));
    wake.signal();
    Ok(())
}

// 三类引用共享读写；未加载声明只停用绑定，不阻止整份配置读取。
macro_rules! control_target {
    ($name:ident, $field:ident, $list:ident, $locations:ident) => {
        #[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd)]
        pub struct $name(Arc<PluginItemRef>);

        impl $name {
            pub fn key(&self) -> &PluginItemRef {
                &self.0
            }
            fn register(registry: &mut Registry, manifest: &Manifest) {
                let plugin = registry.manifests.len();
                for (control, item) in manifest.$field.iter().enumerate() {
                    let target = Self(Arc::new(PluginItemRef {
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
            pub(crate) fn plugin_index(&self, registry: &Registry) -> Option<usize> {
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
                let key = PluginItemRef::deserialize_normalized(deserializer)?;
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
control_target!(StickTarget, sticks, stick_targets, stick_locations);
control_target!(TriggerTarget, triggers, trigger_targets, trigger_locations);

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
    /// 首次扫描前恢复未完成的目录替换，安装中的校验直接调用 reload。
    pub fn load(directory: &Path) -> io::Result<Self> {
        Self::default().recover(directory)
    }

    pub(super) fn recover(&self, directory: &Path) -> io::Result<Self> {
        let mut warnings = Vec::new();
        for source in PluginSource::ALL {
            let root = directory.join(source.folder());
            warnings.extend(cleanup_warning(
                &root,
                fs_kit::recover_directories(&root, forget_directory)?,
            ));
        }
        let mut registry = self.reload(directory, None)?;
        registry.cleanup_warnings = warnings;
        Ok(registry)
    }

    /// 已替换的目录按冷启动规则参与注册，其他目录保留原有 GUID 归属。
    pub(in crate::plugins) fn reload(
        &self,
        directory: &Path,
        replaced: Option<&Path>,
    ) -> io::Result<Self> {
        let mut paths = Vec::new();
        for source in PluginSource::ALL {
            let entries = crate::files::discover(directory, source.folder(), |kind| kind.is_dir())
                .map_err(|error| {
                    let root = directory.join(source.folder());
                    io::Error::new(
                        error.kind(),
                        message::err_plugin_directory(&root, &to_text(&error)).with_source(error),
                    )
                })?;
            paths.extend(entries.into_iter().map(|path| (source, path)));
        }
        // 注册前先发现跨来源 GUID 冲突，避免扫描顺序决定哪个插件能够运行。
        let mut declarations = Vec::new();
        let mut origins = BTreeMap::new();
        let mut conflicts = BTreeSet::new();
        for (source, directory) in paths {
            let prior = self
                .entries
                .iter()
                .find(|item| item.directory == directory)
                .filter(|item| Some(item.directory.as_path()) != replaced);
            let manifest_path = checked_target(Some(&directory), Path::new(Manifest::FILE_NAME));
            let updated_at = manifest_path
                .as_ref()
                .ok()
                .and_then(|path| fs::metadata(path).ok()?.modified().ok());
            let (content, manifest) = match manifest_path.and_then(|path| read_bytes(&path)) {
                Ok(content) => {
                    let cached = prior
                        .filter(|entry| entry.manifest_bytes.as_ref() == Some(&content))
                        .and_then(|entry| entry.manifest.clone());
                    let manifest = match cached {
                        Some(manifest) => Ok(manifest),
                        None => std::str::from_utf8(&content)
                            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
                            .and_then(parse_manifest)
                            .map(Arc::new),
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
                manifest_bytes: content,
                unidentified_directory: None,
                configuration_stamp: None,
            };
            let result = (|| {
                let manifest = manifest?;
                entry.manifest = Some(manifest.clone());
                let owner = prior.filter(|item| {
                    item.is_registered() && item.matches_identity(&manifest.guid, &manifest.id)
                });
                if conflicts.contains(&manifest.guid) && owner.is_none() {
                    let occupied = self.manifests.iter().any(|item| item.guid == manifest.guid);
                    return Err(invalid(if occupied {
                        message::err_plugin_guid_occupied(&manifest.guid)
                    } else {
                        message::err_plugin_guid_sources(&manifest.guid)
                    }));
                }
                let unchanged = owner.filter(|item| item.manifest_bytes == entry.manifest_bytes);
                if unchanged.is_none() {
                    validate_manifest(&manifest)?;
                }
                let stamp = configuration_stamp(&manifest, &entry.directory);
                // 清单和配置文件未变化时复用既有配置。
                let cached = unchanged
                    .filter(|item| {
                        (manifest.config_file.is_none() || stamp.is_some())
                            && item.configuration_stamp == stamp
                    })
                    .and_then(|_| self.configurations.get(&manifest.guid));
                let configuration = match cached {
                    Some(configuration) => configuration.clone(),
                    None => read_configuration(&entry.directory, &manifest)?,
                };
                if let Some(owner) = owner {
                    owners.insert(manifest.guid.clone(), owner.directory.as_path());
                }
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
                #[cfg(padnorm_desktop)]
                if entry.identity().is_err()
                    && (entry.manifest_bytes.is_some() || error.kind() == io::ErrorKind::NotFound)
                {
                    entry.unidentified_directory =
                        padnorm_platform::filesystem::directory_id(&entry.directory).ok();
                }
                entry.diagnostics.push(Diagnostic {
                    plugin: entry
                        .manifest
                        .as_ref()
                        .map(|manifest| manifest.guid.clone()),
                    level: DiagnosticLevel::Error,
                    message: message::message_context(
                        &entry.directory.join(Manifest::FILE_NAME),
                        &to_text(&error),
                    ),
                });
            }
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

    fn register_validated(
        &mut self,
        manifest: Arc<Manifest>,
        directory: PathBuf,
    ) -> io::Result<()> {
        if self.manifests.iter().any(|item| item.guid == manifest.guid) {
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

    #[cfg(padnorm_desktop)]
    pub(crate) fn suspend_directory(self: &mut Arc<Self>, directory: &Path) {
        Arc::make_mut(self).suspended = Some(directory.to_owned());
    }

    pub(crate) fn enabled(&self, guid: &str) -> bool {
        self.preferences.get(guid).is_some_and(|item| item.enabled)
            && !self.suspended.as_ref().is_some_and(|directory| {
                self.directories
                    .iter()
                    .zip(&self.manifests)
                    .any(|(path, manifest)| path == directory && manifest.guid == guid)
            })
    }

    pub(crate) fn needs_session(&self, manifest: &Manifest) -> bool {
        self.enabled(&manifest.guid) && needs_input_session(manifest)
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

    pub(crate) fn theme_plugin(&self, selection: &PluginItemRef) -> Option<usize> {
        self.manifests.iter().position(|manifest| {
            manifest.guid == selection.plugin
                && self.enabled(&manifest.guid)
                && manifest.themes.iter().any(|theme| theme.id == selection.id)
        })
    }

    pub fn has_theme(&self, selection: &PluginItemRef) -> bool {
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

    /// 仅关联实际安装的仓库。没有来源记录的目录仍可通过已安装列表管理。
    pub fn online_entry(&self, source: &str, guid: &str, id: &str) -> Option<&PluginEntry> {
        let entry = self.installed(PluginSource::Online, guid)?;
        let preference = self.preferences.get(guid)?;
        (preference.id == id
            && preference.repository.as_deref() == Some(source)
            && entry.matches_identity(guid, id))
        .then_some(entry)
    }

    pub fn global_config(&self, guid: &str) -> padnorm_plugin_api::ConfigForm {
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

    #[cfg(padnorm_desktop)]
    pub(in crate::plugins) fn global_values(&self, guid: &str) -> ConfigValues {
        self.global_config(guid)
            .fields
            .into_iter()
            .map(|field| (field.id, ConfigValue::from(&field.control)))
            .collect()
    }

    pub(crate) fn binding_fields<'a>(
        &'a self,
        guid: &str,
    ) -> impl Iterator<Item = &'a ConfigField> + use<'a> {
        self.configurations
            .get(guid)
            .into_iter()
            .flat_map(|configuration| &configuration.fields)
            .filter(|field| field.scope == ConfigScope::Binding)
    }
}

fn configuration_stamp(
    manifest: &Manifest,
    directory: &Path,
) -> Option<(std::time::SystemTime, u64)> {
    let path = Path::new(manifest.config_file.as_deref()?);
    let metadata = checked_target(Some(directory), path)
        .and_then(fs::metadata)
        .ok()?;
    Some((metadata.modified().ok()?, metadata.len()))
}

#[cfg(test)]
#[path = "../../../tests/src/plugins/local/registry_test.rs"]
mod tests;
