//! 声明式插件注册与控件枚举；协议适配由各设备所属模块实现。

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

#[derive(serde::Serialize, serde::Deserialize)]
enum Request {
    Theme(
        Manifest,
        padnorm_plugin_api::Configuration,
        crate::settings::Language,
        String,
    ),
    Start(
        Manifest,
        padnorm_plugin_api::Configuration,
        crate::settings::Language,
    ),
    Language(crate::settings::Language),
    Input {
        generation: u64,
        reset: Option<padnorm_plugin_api::ResetReason>,
        input: padnorm_plugin_api::InputFrame,
    },
    Stop,
}

#[derive(serde::Serialize, serde::Deserialize)]
enum Response {
    Theme(padnorm_plugin_api::ThemeColors),
    Ready,
    Output {
        generation: u64,
        output: padnorm_plugin_api::OutputFrame,
    },
    Update {
        generation: u64,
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
    Button, Control, ControlDeclaration, ControlId, Diagnostic, DiagnosticLevel, InputState,
    Manifest, Stick, Trigger,
};

/// 宿主将物理报告适配为统一输入；插件处理器只接收适配后的状态。
pub trait InputAdapter {
    /// 只读取所选型号声明的能力，不修改报告或执行映射。
    fn plugin_input(&self, device_id: &str) -> io::Result<InputState>;
}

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
    text.get(language, default_language.unwrap_or("en"))
}

/// 解码后的 PNG 由宿主持有，界面直接使用 RGBA 像素，不在逐帧绘制时读文件。
#[cfg(windows)]
#[derive(Clone, Debug)]
pub struct PngIcon {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

// 进程内按插件 GUID 和控件 ID 分配轻量引用，刷新不改变已有草稿的身份。
static REFERENCES: RwLock<Vec<ControlId>> = RwLock::new(Vec::new());
static REGISTRY: OnceLock<Result<RwLock<Arc<Registry>>, String>> = OnceLock::new();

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
    let slot = REGISTRY
        .get_or_init(|| {
            let result = (|| {
                let registry = Registry::load(&directory()?)?;
                #[cfg(windows)]
                let registry = manager::with_preferences(registry)?;
                Ok::<_, io::Error>(RwLock::new(Arc::new(registry)))
            })();
            result.map_err(|error| error.to_string())
        })
        .as_ref()
        .map_err(|error| invalid(error.clone()))?;
    Ok(slot.read().expect("插件注册表锁已中毒").clone())
}

#[cfg(windows)]
pub(crate) fn publish(registry: Registry) -> io::Result<()> {
    let _ = self::registry()?;
    *REGISTRY
        .get()
        .expect("注册表已初始化")
        .as_ref()
        .map_err(|error| invalid(error.clone()))?
        .write()
        .expect("插件注册表锁已中毒") = Arc::new(registry);
    Ok(())
}

// 三类引用共享读写；未加载声明只停用绑定，不阻止整份配置读取。
macro_rules! control_target {
    ($name:ident, $field:ident, $list:ident, $resolve:ident, $kind:expr) => {
        #[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
        pub(crate) struct $name(usize);

        impl $name {
            pub(crate) fn key(self, registry: &Registry) -> ControlId {
                registry
                    .keys
                    .get(&self.0)
                    .cloned()
                    .unwrap_or_else(|| REFERENCES.read().expect("插件引用锁已中毒")[self.0].clone())
            }
            fn location(self, registry: &Registry) -> Option<(usize, usize)> {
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
            #[cfg(test)]
            fn $resolve(&self, key: &ControlId) -> Option<$name> {
                self.$field
                    .iter()
                    .copied()
                    .find(|target| target.key(self) == *key)
            }
        }
    };
}
control_target!(ButtonTarget, buttons, button_targets, resolve_button, 0);
control_target!(StickTarget, sticks, sticks, resolve_stick, 1);
control_target!(TriggerTarget, triggers, triggers, resolve_trigger, 2);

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
            let manifest = (|| {
                let content = fs::read_to_string(&path)?;
                let mut manifest: Manifest =
                    serde_saphyr::from_str(&content).map_err(|error| invalid(error.to_string()))?;
                manifest.guid.make_ascii_lowercase();
                Ok::<_, io::Error>(manifest)
            })();
            if let Ok(manifest) = &manifest {
                if origins
                    .get(&manifest.guid)
                    .is_some_and(|origin| *origin != source)
                {
                    conflicts.insert(manifest.guid.clone());
                }
                origins.insert(manifest.guid.clone(), source);
            }
            declarations.push((source, path, manifest));
        }
        let mut registry = Self::default();
        for (source, path, manifest) in declarations {
            let mut entry = PluginEntry {
                source,
                directory: path.parent().unwrap().to_owned(),
                manifest: None,
                diagnostics: Vec::new(),
            };
            let result = (|| {
                let manifest = manifest?;
                entry.manifest = Some(manifest.clone());
                #[cfg(windows)]
                {
                    entry.diagnostics = registry.load_icons(&manifest, &entry.directory);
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
                let configuration = read_configuration(&entry.directory, &manifest)?;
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
        validate_id(&manifest.id)?;
        validate_guid(&manifest.guid)?;
        manifest.guid.make_ascii_lowercase();
        let default_language = manifest.default_language.as_deref().unwrap_or("en");
        validate_id(default_language)?;
        validate_name(
            manifest
                .name
                .0
                .get(default_language)
                .map_or("", String::as_str),
        )?;
        if let Some(path) = &manifest.config {
            configuration_path(Path::new("."), path)?;
        }
        for file in &manifest.files {
            if file.contains(['\\', ':'])
                || file
                    .split('/')
                    .any(|part| part.is_empty() || part.ends_with(['.', ' ']))
            {
                return Err(invalid(i18n!(err_plugin_relative_file, file = file)));
            }
        }
        if self
            .manifests
            .iter()
            .any(|item| item.guid.eq_ignore_ascii_case(&manifest.guid))
        {
            return Err(invalid(i18n!(err_plugin_duplicate_guid, manifest.guid)));
        }
        let mut ids = BTreeSet::new();
        for item in manifest
            .sticks
            .iter()
            .chain(&manifest.buttons)
            .chain(&manifest.triggers)
        {
            validate_id(&item.id)?;
            validate_name(item.name.0.get(default_language).map_or("", String::as_str))?;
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
            validate_name(item.name.0.get(default_language).map_or("", String::as_str))?;
            if !themes.insert(&item.id) {
                return Err(invalid(i18n!(err_theme_duplicate, manifest.id, item.id)));
            }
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
        self.configurations.get(guid).cloned().unwrap_or_default()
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
                    let rgba = image
                        .pixels()
                        .iter()
                        .flat_map(|pixel| {
                            let pixel = pixel.demultiply();
                            [pixel.red(), pixel.green(), pixel.blue(), pixel.alpha()]
                        })
                        .collect();
                    self.icons.insert(
                        path,
                        Arc::new(PngIcon {
                            width: image.width(),
                            height: image.height(),
                            rgba,
                        }),
                    );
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
        let path = entry.manifest.as_ref()?.logo.as_ref()?;
        self.icons.get(&entry.directory.join(path)).map(Arc::as_ref)
    }

    #[cfg(windows)]
    pub(crate) fn button_icon(&self, target: ButtonTarget) -> Option<&PngIcon> {
        let (plugin, control) = target.location(self)?;
        let path = self.manifests[plugin].buttons[control].icon.as_ref()?;
        self.icons
            .get(&self.directories[plugin].join(path))
            .map(Arc::as_ref)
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

pub(crate) fn device(id: &str) -> io::Result<&'static crate::devices::gamepad::DeviceDefinition> {
    crate::devices::gamepad::find(id).ok_or_else(|| invalid(i18n!(err_unknown_device, id = id)))
}

pub(crate) fn configuration_path(directory: &Path, path: &str) -> io::Result<PathBuf> {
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
    validate_configuration(
        &configuration,
        manifest.default_language.as_deref().unwrap_or("en"),
    )?;
    Ok(configuration)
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
            } if !matches!(control,
                Control::Button(button) if !matches!(button, Button::Plugin(_)))
                && !matches!(control, Control::Trigger(Trigger::Left | Trigger::Right)) =>
            {
                return Err(invalid(i18n!(err_plugin_physical_control, field.id)));
            }
            _ => {}
        }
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
mod tests {
    use super::*;
    use crate::devices::gamepad::{
        sony::dualsense::InputReport as DsReport, xbox::InputReport as XboxReport,
    };

    fn manifest() -> Manifest {
        serde_saphyr::from_str(
            "id: example\nguid: 019b6bae-8fc4-49c9-aef2-2e392d022e7e\nname: {en: 示例}\nsticks: [{id: a, name: {en: 摇杆A}}]\nbuttons: [{id: d, name: {en: 按键D}}]\ntriggers: [{id: g, name: {en: 扳机G}}]\n",
        ).unwrap()
    }

    #[test]
    fn localized_declarations_accept_any_order_and_fall_back_to_default_language() {
        for legacy in ["旧格式名称", "[{en: Old name}]"] {
            assert!(serde_saphyr::from_str::<padnorm_plugin_api::LocalizedText>(legacy).is_err());
        }
        assert!(serde_json::from_str::<padnorm_plugin_api::LocalizedText>("\"Old name\"").is_err());
        let yaml = r#"
id: localized
guid: 019b6bae-8fc4-49c9-aef2-2e392d022e7e
default_language: fr
name: {zh-hans: 中文名称, en: English name, fr: Nom par défaut, de: ' '}
description: {zh-hans: 中文简介, fr: Description par défaut}
buttons: [{id: action, name: {fr: Bouton, en: Button, zh-hans: 按钮}}]
sticks: [{id: stick, name: {fr: Stick monolingue}}]
triggers: [{id: trigger, name: {fr: Gâchette}}]
"#;
        let manifest: Manifest = serde_saphyr::from_str(yaml).unwrap();
        let reordered: Manifest = serde_saphyr::from_str(&yaml.replace(
            "zh-hans: 中文名称, en: English name, fr: Nom par défaut",
            "fr: Nom par défaut, zh-hans: 中文名称, en: English name",
        ))
        .unwrap();
        assert_eq!(manifest, reordered);
        assert_eq!(manifest.name.get("zh-hans", "fr"), "中文名称");
        assert_eq!(manifest.name.get("en", "fr"), "English name");
        assert_eq!(manifest.name.get("ko", "fr"), "Nom par défaut");
        assert_eq!(manifest.name.get("de", "fr"), "Nom par défaut");
        assert_eq!(
            manifest.description.get("ko", "fr"),
            "Description par défaut"
        );
        assert_eq!(manifest.buttons[0].name.get("de", "fr"), "Bouton");
        assert_eq!(manifest.sticks[0].name.get("en", "fr"), "Stick monolingue");
        assert_eq!(manifest.triggers[0].name.get("en", "fr"), "Gâchette");
        let wire = serde_json::to_string(&manifest).unwrap();
        assert_eq!(serde_json::from_str::<Manifest>(&wire).unwrap(), manifest);
        let configuration: padnorm_plugin_api::Configuration = serde_saphyr::from_str(
            "fields: [{id: enabled, name: {fr: Activer, en: Enable, zh-hans: 启用}, description: {fr: Description}, type: toggle, value: true}, {id: fallback, name: {fr: Activer}, type: toggle, value: false}]",
        )
        .unwrap();
        validate_configuration(&configuration, "fr").unwrap();
        assert!(validate_configuration(&configuration, "en").is_err());
        let field = &configuration.fields[0];
        assert_eq!(field.name.get("zh-hans", "fr"), "启用");
        assert_eq!(field.name.get("de", "fr"), "Activer");
        assert_eq!(field.description.get("de", "fr"), "Description");
        let wire = serde_json::to_string(&configuration).unwrap();
        assert_eq!(
            serde_json::from_str::<padnorm_plugin_api::Configuration>(&wire).unwrap(),
            configuration
        );
        let mut registry = Registry::default();
        let mut missing_default = manifest.clone();
        missing_default.name.0.remove("fr");
        assert!(registry.register(missing_default).is_err());
        let mut missing_default = manifest.clone();
        missing_default.buttons[0].name.0.remove("fr");
        assert!(registry.register(missing_default).is_err());
        let mut missing_default = configuration;
        missing_default.fields[0].name.0.remove("fr");
        assert!(validate_configuration(&missing_default, "fr").is_err());
        registry.register(manifest).unwrap();
        assert_eq!(registry.button_targets()[0].key(&registry).id, "action");
        assert_eq!(registry.sticks()[0].key(&registry).id, "stick");
        assert_eq!(registry.triggers()[0].key(&registry).id, "trigger");
    }

    #[test]
    fn declarations_resolve_stable_ids_after_registration_order_and_name_changes() {
        let yaml = "id: example\nguid: 019b6bae-8fc4-49c9-aef2-2e392d022e7e\nname: {en: 示例}\nbuttons: [{id: first, name: {en: 第一个}}, {id: second, name: {en: 第二个}}]\nsticks: [{id: axis, name: {en: 摇杆}}, {id: axis2, name: {en: 摇杆2}}]\ntriggers: [{id: fire, name: {en: 扳机}}, {id: fire2, name: {en: 扳机2}}]\n";
        let mut first = Registry::default();
        first
            .register(serde_saphyr::from_str(yaml).unwrap())
            .unwrap();
        let target = first.button_targets()[0];
        let stick = first.sticks()[0];
        let trigger = first.triggers()[0];
        let saved_stick = serde_saphyr::to_string(&stick.key(&first)).unwrap();
        let saved_trigger = serde_saphyr::to_string(&trigger.key(&first)).unwrap();
        let saved = serde_saphyr::to_string(&target.key(&first)).unwrap();
        assert!(saved.contains("plugin: 019b6bae-8fc4-49c9-aef2-2e392d022e7e"));
        assert!(saved.contains("id: first"));
        let mut other = manifest();
        other.id = "other".into();
        other.guid = "00000000-0000-4000-8000-000000000001".into();
        let mut registry = Registry::default();
        registry.register(other).unwrap();
        let mut reordered: Manifest = serde_saphyr::from_str(yaml).unwrap();
        reordered.id = "改名后的插件ID".into();
        reordered.buttons.reverse();
        reordered.sticks.reverse();
        reordered.triggers.reverse();
        reordered.name.0.insert("en".into(), "改名后的插件".into());
        for control in reordered
            .buttons
            .iter_mut()
            .chain(&mut reordered.sticks)
            .chain(&mut reordered.triggers)
        {
            control.name.0.insert("en".into(), "改名后的控件".into());
        }
        registry.register(reordered).unwrap();
        let key: ControlId = serde_saphyr::from_str(&saved).unwrap();
        let resolved = registry.resolve_button(&key).unwrap();
        assert_eq!(resolved, target);
        assert_eq!(resolved.key(&registry), key);
        let key: ControlId = serde_saphyr::from_str(&saved_stick).unwrap();
        let resolved = registry.resolve_stick(&key).unwrap();
        assert_eq!(resolved, stick);
        assert_eq!(resolved.key(&registry), key);
        let key: ControlId = serde_saphyr::from_str(&saved_trigger).unwrap();
        let resolved = registry.resolve_trigger(&key).unwrap();
        assert_eq!(resolved, trigger);
        assert_eq!(resolved.key(&registry), key);
        assert!(
            registry
                .resolve_button(&ControlId {
                    plugin: "019b6bae-8fc4-49c9-aef2-2e392d022e7e".into(),
                    id: "axis".into()
                })
                .is_none()
        );
    }

    #[test]
    fn external_declarations_are_required_sorted_and_reread_from_disk() {
        let root = std::env::temp_dir().join(format!(
            "padnorm-plugins-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        assert!(Registry::load(&root).unwrap().manifests().is_empty());
        fs::create_dir(&root).unwrap();
        fs::write(root.join("README.md"), "插件目录").unwrap();
        fs::create_dir(root.join("legacy")).unwrap();
        fs::write(
            root.join("legacy/manifest.yaml"),
            serde_saphyr::to_string(&manifest()).unwrap(),
        )
        .unwrap();
        assert!(Registry::load(&root).unwrap().manifests().is_empty());
        fs::create_dir_all(root.join("offline/b")).unwrap();
        let missing = Registry::load(&root).unwrap();
        assert!(missing.manifests().is_empty());
        assert_eq!(missing.entries().len(), 1);
        assert_eq!(missing.entries()[0].name(), "b");
        assert_eq!(missing.entries()[0].directory, root.join("offline/b"));
        assert!(missing.entries()[0].manifest.is_none());
        assert!(!missing.entries()[0].is_registered());
        assert_eq!(missing.entries()[0].diagnostics, missing.diagnostics());
        assert_eq!(missing.diagnostics()[0].level, DiagnosticLevel::Error);
        assert!(missing.diagnostics()[0].message.contains("manifest.yaml"));
        let path = root.join("offline").join("b").join("manifest.yaml");
        fs::write(
            &path,
            "id: b\nguid: 019b6bae-8fc4-49c9-aef2-2e392d022e7e\nname: {en: 初始名称}\nversion: 开发预览\nauthor: 插件作者\ndescription: {en: 列表展示用简介}\nbuttons: [{id: action, name: {en: 动作}}]\n",
        )
        .unwrap();
        fs::create_dir(root.join("offline/a")).unwrap();
        fs::write(
            root.join("offline/a/manifest.yaml"),
            "id: a\nguid: 00000000-0000-4000-8000-000000000001\nname: {en: A}\n",
        )
        .unwrap();
        let loaded = Registry::load(&root).unwrap();
        assert_eq!(loaded.manifests()[0].id, "a");
        assert_eq!(loaded.manifests()[1].name.get("en", "en"), "初始名称");
        assert_eq!(loaded.entries().len(), 2);
        assert!(loaded.entries().iter().all(PluginEntry::is_registered));
        assert_eq!(loaded.entries()[1].name(), "初始名称");
        let metadata = loaded.entries()[1].manifest.as_ref().unwrap();
        assert_eq!(metadata.guid, "019b6bae-8fc4-49c9-aef2-2e392d022e7e");
        assert_eq!(metadata.version, "开发预览");
        assert_eq!(metadata.author, "插件作者");
        assert!(
            loaded.entries()[0]
                .manifest
                .as_ref()
                .unwrap()
                .author
                .is_empty()
        );
        assert_eq!(metadata.description.get("en", "en"), "列表展示用简介");
        assert_eq!(metadata.buttons[0].id, "action");
        let key = loaded.button_targets()[0].key(&loaded);
        fs::write(
            &path,
            "id: b\nguid: 019b6bae-8fc4-49c9-aef2-2e392d022e7e\nname: {en: 修改后的名称}\nbuttons: [{id: action, name: {en: 新动作名称}}]\n",
        )
        .unwrap();
        let reloaded = Registry::load(&root).unwrap();
        assert!(reloaded.resolve_button(&key).is_some());
        assert_eq!(reloaded.manifests()[1].name.get("en", "en"), "修改后的名称");
        assert_eq!(
            reloaded.manifests()[1].buttons[0].name.get("en", "en"),
            "新动作名称"
        );
        fs::write(
            &path,
            "id: b\nguid: 019b6bae-8fc4-49c9-aef2-2e392d022e7e\nname: {en: 错误声明}\nbutton: []\n",
        )
        .unwrap();
        let invalid = Registry::load(&root).unwrap();
        assert_eq!(invalid.manifests().len(), 1);
        assert_eq!(invalid.entries().len(), 2);
        assert!(invalid.entries()[0].is_registered());
        assert!(!invalid.entries()[1].is_registered());
        assert_eq!(invalid.entries()[1].name(), "b");
        assert!(
            invalid.diagnostics()[0]
                .message
                .contains(&path.display().to_string())
        );
        fs::write(
            &path,
            "id: b\nguid: 00000000-0000-4000-8000-000000000001\nname: {en: 重复插件}\n",
        )
        .unwrap();
        let duplicate = Registry::load(&root).unwrap();
        assert_eq!(duplicate.manifests().len(), 1);
        assert_eq!(duplicate.entries().len(), 2);
        assert!(!duplicate.entries()[1].is_registered());
        assert_eq!(duplicate.entries()[1].name(), "重复插件");
        assert_eq!(duplicate.entries()[1].manifest.as_ref().unwrap().id, "b");
        assert_eq!(
            duplicate.entries()[1].diagnostics[0].plugin.as_deref(),
            Some("00000000-0000-4000-8000-000000000001")
        );
        assert_eq!(duplicate.diagnostics()[0].level, DiagnosticLevel::Error);
        assert!(duplicate.diagnostics()[0].message.contains("GUID 重复"));
        fs::create_dir_all(root.join("online/conflict")).unwrap();
        fs::write(
            root.join("online/conflict/manifest.yaml"),
            "id: online\nguid: 00000000-0000-4000-8000-000000000001\nname: {en: 在线重复}\n",
        )
        .unwrap();
        let conflict = Registry::load(&root).unwrap();
        assert!(conflict.manifests().is_empty());
        assert_eq!(conflict.entries().len(), 3);
        assert_eq!(conflict.entries()[0].source, PluginSource::Offline);
        assert_eq!(conflict.entries()[2].source, PluginSource::Online);
        assert!(conflict.entries().iter().all(|entry| {
            !entry.is_registered()
                && entry
                    .diagnostics
                    .iter()
                    .any(|diagnostic| diagnostic.message.contains("两边均拒绝加载"))
        }));
        assert!(
            root.canonicalize()
                .unwrap()
                .starts_with(std::env::temp_dir().canonicalize().unwrap())
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn png_logo_and_control_icons_load_and_bad_images_only_warn() {
        let root = std::env::temp_dir().join(format!("padnorm-png-{}", std::process::id()));
        let directory = root.join("offline/plugin");
        fs::create_dir_all(&directory).unwrap();
        let mut image = resvg::tiny_skia::Pixmap::new(80, 40).unwrap();
        image.fill(resvg::tiny_skia::Color::from_rgba8(240, 80, 20, 128));
        image.save_png(directory.join("button.png")).unwrap();
        fs::write(directory.join("broken.png"), "不是 PNG").unwrap();
        fs::write(directory.join("manifest.yaml"), "id: png\nguid: 019b6bae-8fc4-49c9-aef2-2e392d022e7e\nname: {en: PNG测试}\nlogo: button.png\nbuttons:\n  - {id: good, name: {en: 图标按钮}, icon: button.png}\n  - {id: bad, name: {en: 坏图标}, icon: broken.png}\n  - {id: absent, name: {en: 缺失图标}, icon: missing.png}\n").unwrap();
        let registry = Registry::load(&root).unwrap();
        assert_eq!(registry.manifests().len(), 1);
        assert_eq!(registry.button_targets().len(), 3);
        assert!(registry.entries()[0].is_registered());
        assert_eq!(registry.entries()[0].diagnostics, registry.diagnostics());
        let logo = registry.logo(&registry.entries()[0]).unwrap();
        assert_eq!((logo.width, logo.height), (80, 40));
        assert_eq!(logo.rgba[3], 128);
        // PNG 解码后的预乘像素必须还原，避免半透明图标在 UI 中二次变暗。
        assert!(logo.rgba[0] >= 238);
        assert!(registry.button_icon(registry.button_targets()[0]).is_some());
        assert!(registry.button_icon(registry.button_targets()[1]).is_none());
        assert!(registry.button_icon(registry.button_targets()[2]).is_none());
        assert_eq!(registry.diagnostics().len(), 2);
        assert!(
            registry
                .diagnostics()
                .iter()
                .all(|diagnostic| diagnostic.level == DiagnosticLevel::Warning
                    && diagnostic.plugin.as_deref()
                        == Some("019b6bae-8fc4-49c9-aef2-2e392d022e7e"))
        );
        // 即使声明未通过注册，列表仍能访问已读出的信息和 logo。
        fs::write(directory.join("manifest.yaml"), "id: png\nguid: 019b6bae-8fc4-49c9-aef2-2e392d022e7e\nname: {en: 未通过声明}\nlogo: button.png\nbuttons: [{id: duplicate, name: {en: A}}, {id: duplicate, name: {en: B}}]\n").unwrap();
        let rejected = Registry::load(&root).unwrap();
        assert!(rejected.manifests().is_empty());
        assert_eq!(rejected.entries().len(), 1);
        assert!(!rejected.entries()[0].is_registered());
        assert_eq!(rejected.entries()[0].name(), "未通过声明");
        assert!(rejected.logo(&rejected.entries()[0]).is_some());
        assert_eq!(
            rejected.entries()[0].diagnostics[0].level,
            DiagnosticLevel::Error
        );
        // 列表含失败目录时，logo 仍按所属目录读取，不依赖有效注册项的序号。
        fs::create_dir(root.join("offline/a-broken")).unwrap();
        fs::write(
            directory.join("manifest.yaml"),
            "id: png\nguid: 019b6bae-8fc4-49c9-aef2-2e392d022e7e\nname: {en: PNG测试}\nlogo: button.png\n",
        )
        .unwrap();
        let mixed = Registry::load(&root).unwrap();
        assert_eq!(mixed.entries().len(), 2);
        assert_eq!(mixed.manifests().len(), 1);
        assert!(!mixed.entries()[0].is_registered());
        assert!(mixed.logo(&mixed.entries()[0]).is_none());
        assert!(mixed.entries()[1].is_registered());
        assert_eq!(mixed.logo(&mixed.entries()[1]).unwrap().width, 80);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn mappings_preserve_unavailable_plugin_controls_when_reading_and_saving() {
        use crate::mapping::{Profile, Target};
        let unknown = "{plugin: {plugin: __missing_plugin__, id: button}}";
        let target: Target = serde_saphyr::from_str(unknown).unwrap();
        let Target::Plugin { plugin } = target else {
            panic!("应保留插件引用")
        };
        assert!(plugin.plugin(&Registry::default()).is_none());
        assert!(plugin.to_string().contains("未加载"));
        assert_eq!(serde_saphyr::from_str::<Target>(unknown).unwrap(), target);
        let stick: StickTarget =
            serde_saphyr::from_str("{plugin: __missing_plugin__, id: axis}").unwrap();
        let trigger: TriggerTarget =
            serde_saphyr::from_str("{plugin: __missing_plugin__, id: trigger}").unwrap();
        assert!(stick.plugin(&Registry::default()).is_none());
        assert!(trigger.plugin(&Registry::default()).is_none());
        for device in crate::devices::gamepad::DEVICES {
            let yaml = Profile::for_device(device).to_yaml().unwrap();
            let yaml = yaml
                .lines()
                .filter(|line| !line.starts_with('#'))
                .collect::<Vec<_>>()
                .join("\n");
            let target = if device.is_xbox() {
                "xbox: a"
            } else {
                "dualsense: cross"
            };
            let unknown = yaml.replacen(
                target,
                "plugin: {plugin: __missing_plugin__, id: button}",
                1,
            );
            assert_ne!(unknown, yaml);
            let mut profile = Profile::parse_for_device(&unknown, device).unwrap();
            for layer in &mut profile.layers {
                layer.left_stick_mut().plugin = Some(stick);
                layer.left_trigger_mut().plugin = Some(trigger);
            }
            let saved = profile.to_yaml().unwrap();
            assert!(saved.contains("__missing_plugin__"));
            assert_eq!(Profile::parse_for_device(&saved, device).unwrap(), profile);
            assert!(
                registry()
                    .unwrap()
                    .resolve_button(&plugin.key(&registry().unwrap()))
                    .is_none()
            );
        }
        assert!(serde_saphyr::from_str::<Target>("{plugin: {plugin: '', id: button}}").is_err());
    }

    #[test]
    fn declarations_join_all_device_catalogs_without_becoming_physical_capabilities() {
        let mut registry = Registry::default();
        registry.register(manifest()).unwrap();
        let controls: Vec<_> = registry
            .controls()
            .map(|(id, item)| (id, item.name.get("en", "en")))
            .collect();
        let key = |id: &str| ControlId {
            plugin: "019b6bae-8fc4-49c9-aef2-2e392d022e7e".into(),
            id: id.into(),
        };
        assert_eq!(
            controls,
            [
                (Control::Stick(Stick::Plugin(key("a"))), "摇杆A"),
                (Control::Button(Button::Plugin(key("d"))), "按键D"),
                (Control::Trigger(Trigger::Plugin(key("g"))), "扳机G"),
            ]
        );
        for device in crate::devices::gamepad::DEVICES {
            let items = registry.controls_for_device(device.id).unwrap();
            assert_eq!(items.len(), device.buttons.len() + 2 + controls.len());
            assert_eq!(items.iter().collect::<BTreeSet<_>>().len(), items.len());
            assert_eq!(
                &items[items.len() - 3..],
                controls
                    .iter()
                    .map(|(id, _)| id.clone())
                    .collect::<Vec<_>>()
            );
        }
        assert!(registry.controls_for_device("missing").is_err());
    }

    #[test]
    fn invalid_declarations_do_not_partially_register_and_plugin_guids_isolate_controls() {
        let mut registry = Registry::default();
        registry.register(manifest()).unwrap();
        assert!(registry.register(manifest()).is_err());
        let mut duplicate_guid = manifest();
        duplicate_guid.id = "renamed".into();
        duplicate_guid.guid.make_ascii_uppercase();
        assert!(
            registry
                .register(duplicate_guid)
                .unwrap_err()
                .to_string()
                .contains("GUID 重复")
        );
        let mut duplicate = manifest();
        duplicate.id = "duplicate".into();
        duplicate.guid = "00000000-0000-4000-8000-000000000001".into();
        duplicate.buttons[0].id = duplicate.sticks[0].id.clone();
        assert!(
            registry
                .register(duplicate)
                .unwrap_err()
                .to_string()
                .contains("控件 ID 重复")
        );
        for invalid_id in ["", " example", "example "] {
            let mut invalid = manifest();
            invalid.id = invalid_id.into();
            assert!(registry.register(invalid).is_err());
        }
        let mut duplicate_theme = manifest();
        duplicate_theme.guid = "00000000-0000-4000-8000-000000000001".into();
        let theme = padnorm_plugin_api::ThemeDeclaration {
            id: "violet".into(),
            name: padnorm_plugin_api::LocalizedText([("en".into(), "Violet".into())].into()),
        };
        duplicate_theme.themes = vec![theme.clone(), theme];
        assert!(registry.register(duplicate_theme).is_err());
        assert_eq!(registry.manifests().len(), 1);
        assert_eq!(registry.themes().count(), 0);
        for invalid_guid in [
            "",
            "not-a-guid",
            "019b6bae8fc449c9aef22e392d022e7e",
            "019b6bae-8fc4-49c9-aef2-2e392d022e7g",
            " 019b6bae-8fc4-49c9-aef2-2e392d022e7e",
        ] {
            let mut invalid = manifest();
            invalid.id = "invalid".into();
            invalid.guid = invalid_guid.into();
            assert!(registry.register(invalid).is_err());
        }
        let mut invalid = manifest();
        invalid.id = "invalid".into();
        invalid.buttons[0].name.0.insert("en".into(), "  ".into());
        assert!(registry.register(invalid).is_err());
        for path in [
            "../config.yaml",
            "/config.yaml",
            "C:/config.yaml",
            "settings/../config.yaml",
            "settings\\config.yaml",
            "manifest.yaml",
            "main.lua",
        ] {
            let mut invalid = manifest();
            invalid.config = Some(path.into());
            assert!(registry.register(invalid).is_err(), "{path}");
        }
        for fields in [
            "[{id: n, name: {en: 数值}, type: slider, min: 1, max: 0, step: 1, value: 0}]",
            "[{id: n, name: {en: 数值}, type: slider, min: 0, max: 1, step: 0, value: 0}]",
            "[{id: n, name: {en: 数值}, type: slider, min: 0, max: 1, step: 1, value: 2}]",
            "[{id: a, name: {en: 开关}, type: toggle, value: true}, {id: a, name: {en: 重复}, type: toggle, value: false}]",
            "[{id: a, name: {en: 按钮}, type: button, value: {stick: left}}]",
            "[{id: a, name: {en: 按钮}, type: button, value: {button: {plugin: {plugin: abc, id: a}}}}]",
        ] {
            let configuration = serde_saphyr::from_str(&format!("fields: {fields}")).unwrap();
            assert!(
                validate_configuration(&configuration, "en").is_err(),
                "{fields}"
            );
        }
        assert_eq!(registry.manifests().len(), 1);
        assert_eq!(registry.controls().count(), 3);
        let mut other = manifest();
        other.guid = "00000000-0000-4000-8000-000000000001".into();
        registry.register(other).unwrap();
        let items: BTreeSet<_> = registry.controls().map(|(id, _)| id).collect();
        assert_eq!(items.len(), 6);
        let mut same_id = manifest();
        same_id.guid = "AAAAAAAA-0000-4000-8000-000000000002".into();
        registry.register(same_id).unwrap();
        assert_eq!(registry.manifests().len(), 3);
        assert_eq!(
            registry.manifests()[2].guid,
            "aaaaaaaa-0000-4000-8000-000000000002"
        );
        let items: BTreeSet<_> = registry.controls().map(|(id, _)| id).collect();
        assert_eq!(items.len(), 9);
        for (index, target) in registry.button_targets().iter().enumerate() {
            assert_eq!(target.plugin(&registry), Some(index));
            assert_eq!(
                target.key(&registry).plugin,
                registry.manifests()[index].guid
            );
        }
        let uppercase: ButtonTarget =
            serde_saphyr::from_str("{plugin: AAAAAAAA-0000-4000-8000-000000000002, id: d}")
                .unwrap();
        assert_eq!(uppercase, registry.button_targets()[2]);
        assert!(serde_saphyr::from_str::<Manifest>("id: p\nname: {en: 插件}\n").is_err());
        assert!(
            serde_saphyr::from_str::<Manifest>(
                "id: p\nguid: 019b6bae-8fc4-49c9-aef2-2e392d022e7e\nname: {en: 插件}\nbutton: []"
            )
            .is_err()
        );
    }

    #[test]
    fn three_models_share_button_positions_axes_and_independent_trigger_states() {
        let mut bytes = [0; 64];
        bytes[0] = 1;
        bytes[1..7].copy_from_slice(&[255, 0, 0, 255, 16, 201]);
        bytes[8] = 0xf8;
        bytes[9] = 0x08;
        bytes[10] = 0xf0;
        let ds = DsReport::from_bytes(bytes).unwrap();
        let xbox = XboxReport {
            buttons: 0xf000,
            left_trigger: 16,
            right_trigger: 201,
            left_stick: [i16::MAX, i16::MAX],
            right_stick: [i16::MIN, i16::MIN],
        };
        let common = xbox.plugin_input("xbox_360").unwrap();
        for model in ["dualsense_5", "dualsense_edge"] {
            let input = ds.plugin_input(model).unwrap();
            for (button, state) in &common.buttons {
                assert_eq!(
                    input.buttons.get(button),
                    Some(state),
                    "{model}: {button:?}"
                );
            }
            assert!(input.buttons[&Button::North].pressed);
            assert!(input.buttons[&Button::West].pressed);
            assert_eq!(input.sticks, common.sticks);
            assert_eq!(input.triggers, common.triggers);
            assert_eq!(
                input.triggers[&Trigger::Left],
                padnorm_plugin_api::ButtonState {
                    pressed: false,
                    value: 16
                }
            );
            assert_eq!(
                input.buttons.contains_key(&Button::LeftPaddle),
                model == "dualsense_edge"
            );
            let physical = Registry::default().controls_for_device(model).unwrap();
            assert_eq!(
                input.buttons.len() + input.triggers.len() + input.sticks.len(),
                physical.len()
            );
        }
        assert!(!common.buttons.contains_key(&Button::LeftPaddle));
        assert!(!common.buttons.contains_key(&Button::TouchpadClick));
        assert_eq!(ds.as_bytes(), &bytes);
        assert!(ds.plugin_input("xbox_360").is_err());
        assert!(xbox.plugin_input("dualsense_5").is_err());
        assert!(ds.plugin_input("missing").is_err());

        // 单独按下各主键，防止多个键同时按下掩盖位置交换。
        for (button, ds_mask, xbox_mask) in [
            (Button::South, 0x20, 0x1000),
            (Button::East, 0x40, 0x2000),
            (Button::West, 0x10, 0x4000),
            (Button::North, 0x80, 0x8000),
        ] {
            bytes[8] = ds_mask | 8;
            let ds = DsReport::from_bytes(bytes).unwrap();
            let xbox = XboxReport {
                buttons: xbox_mask,
                ..XboxReport::default()
            };
            for input in [
                ds.plugin_input("dualsense_5").unwrap(),
                ds.plugin_input("dualsense_edge").unwrap(),
                xbox.plugin_input("xbox_360").unwrap(),
            ] {
                let pressed: Vec<_> = input
                    .buttons
                    .iter()
                    .filter(|(_, state)| state.pressed)
                    .map(|(id, _)| id)
                    .collect();
                // Edge报告另有真实背键，这里只比较四个主键。
                let faces: Vec<_> = pressed
                    .into_iter()
                    .filter(|id| {
                        matches!(
                            id,
                            Button::South | Button::East | Button::West | Button::North
                        )
                    })
                    .collect();
                assert_eq!(faces, [&button]);
            }
        }
        bytes[5] = 201;
        bytes[9] = 0;
        assert_eq!(
            DsReport::from_bytes(bytes)
                .unwrap()
                .plugin_input("dualsense_5")
                .unwrap()
                .triggers[&Trigger::Left],
            padnorm_plugin_api::ButtonState {
                pressed: false,
                value: 201
            }
        );
    }

    #[test]
    fn xbox_adapter_retains_single_native_steps_and_does_not_clip_square_corners() {
        let report = XboxReport {
            left_stick: [1, -1],
            right_stick: [32766, 32767],
            ..XboxReport::default()
        };
        let input = report.plugin_input("xbox_360").unwrap();
        assert_eq!(
            input.sticks[&Stick::Left].position,
            [1.0 / 32767.0, -1.0 / 32768.0]
        );
        let [x, y] = input.sticks[&Stick::Right].position;
        assert!(x < y && y == 1.0);
        assert!(x.hypot(y) > 1.0);
        assert!(
            input
                .sticks
                .keys()
                .all(|id| !matches!(id, Stick::Plugin(_)))
        );
    }
}
