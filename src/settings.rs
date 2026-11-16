//! 启动时加载并修复 YAML；运行期间以内存设置为权威，保存时原子覆盖磁盘。

use std::{
    collections::{BTreeMap, BTreeSet},
    error::Error,
    fs, io,
    io::Write,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

static SETTINGS: std::sync::Mutex<BTreeMap<PathBuf, Settings>> =
    std::sync::Mutex::new(BTreeMap::new());
static FILE_WRITE: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[derive(Clone, Copy)]
pub(crate) enum WriteMode<'a> {
    CreateNew,
    Overwrite,
    IfUnchanged(&'a str),
}

fn enabled_by_default() -> bool {
    true
}

/// 设备上次启用的映射和本程序拥有的隐藏条目；不接管其他工具的配置。
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct ControllerState {
    pub mapped: BTreeMap<String, Vec<String>>,
    pub device_names: BTreeMap<String, String>,
    pub hidden: Vec<String>,
    pub applications: Vec<String>,
    pub activated: bool,
}

impl ControllerState {
    pub(crate) fn update_hiding(&mut self, next: &Self) {
        self.hidden.clone_from(&next.hidden);
        self.applications.clone_from(&next.applications);
        self.activated = next.activated;
    }

    pub(crate) fn remembered_devices(&self) -> BTreeMap<String, String> {
        self.mapped
            .keys()
            .map(|id| {
                let name = self.device_names.get(id).cloned().unwrap_or_else(|| {
                    // 旧记录没有保存名称，按已支持型号的 USB 或经典蓝牙身份还原显示名。
                    let identity = id.to_ascii_lowercase();
                    crate::devices::gamepad::DEVICES
                        .iter()
                        .find(|model| {
                            identity.contains(&format!(
                                "vid_{:04x}&pid_{:04x}",
                                model.vendor_id, model.product_id
                            )) || identity.contains(&format!(
                                "vid&0002{:04x}_pid&{:04x}",
                                model.vendor_id, model.product_id
                            ))
                        })
                        .map_or_else(
                            || i18n!(remembered_controller).to_owned(),
                            |model| model.name.to_owned(),
                        )
                });
                (id.clone(), name)
            })
            .collect()
    }
}

// 三个分区的最小宽度统一在此定义，配置修正与界面布局共用。
pub(crate) const MIN_LEFT_WIDTH: f32 = 280.0;
pub(crate) const MIN_MAIN_WIDTH: f32 = 680.0;
pub(crate) const MIN_RIGHT_WIDTH: f32 = 400.0;

/// 由统一配置管理的界面语言。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Language {
    ZhHans,
    ZhHant,
    En,
    Ja,
    Ko,
    Fr,
    De,
}

impl std::fmt::Display for Language {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(match self {
            Self::ZhHans => "简体中文",
            Self::ZhHant => "繁體中文",
            Self::En => "English",
            Self::Ja => "日本語",
            Self::Ko => "한국어",
            Self::Fr => "Français",
            Self::De => "Deutsch",
        })
    }
}

impl Default for Language {
    fn default() -> Self {
        #[cfg(windows)]
        {
            use windows_sys::Win32::Globalization::GetUserDefaultUILanguage;

            Self::from_windows_ui_language(unsafe { GetUserDefaultUILanguage() })
        }
        #[cfg(not(windows))]
        Self::En
    }
}

#[cfg(windows)]
impl Language {
    fn from_windows_ui_language(language: u16) -> Self {
        match language {
            // 台湾、香港、澳门及繁体中文中性语言标识。
            0x0404 | 0x0c04 | 0x1404 | 0x7c04 => Self::ZhHant,
            // LANGID低10位为主语言；其余中文区域使用简体。
            language if language & 0x03ff == 0x0004 => Self::ZhHans,
            language if language & 0x03ff == 0x0011 => Self::Ja,
            language if language & 0x03ff == 0x0012 => Self::Ko,
            language if language & 0x03ff == 0x000c => Self::Fr,
            language if language & 0x03ff == 0x0007 => Self::De,
            _ => Self::En,
        }
    }
}

/// 调用方加载一次后传入各模块；参数由 EXE 同级 config/settings.yaml 管理。
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Settings {
    /// 保留已开启映射设备的隐藏状态，并在启动及重连时恢复映射。
    #[serde(default = "enabled_by_default")]
    pub(crate) restore_mapping: bool,
    #[serde(default)]
    pub(crate) controller_state: ControllerState,
    /// 界面语言；缺失时按系统显示语言选择。
    #[serde(default)]
    pub language: Language,
    /// default 使用内置默认配色，插件主题保存 GUID 与主题 ID。
    #[serde(
        default,
        serialize_with = "serialize_theme",
        deserialize_with = "deserialize_theme"
    )]
    pub theme: Option<padnorm_plugin_api::ControlId>,
    /// 启动时启用未连接设备的映射预览。
    pub debug: bool,
    /// 退出前的三分区宽度与窗口客户区高度，启动时恢复。
    #[serde(default)]
    pub window: WindowLayout,
    /// 官方源固定提供；这里只保存用户添加的第三方仓库。
    #[serde(default)]
    pub repositories: crate::plugins::repository::Sources,
    /// 按设备目录名登记配置文件；配置数量由列表长度确定。
    pub devices: BTreeMap<String, DeviceProfiles>,
}

fn serialize_theme<S: serde::Serializer>(
    theme: &Option<padnorm_plugin_api::ControlId>,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    match theme {
        None => serializer.serialize_str("default"),
        Some(theme) => theme.serialize(serializer),
    }
}

fn deserialize_theme<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<padnorm_plugin_api::ControlId>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Selection {
        BuiltIn(String),
        Plugin(padnorm_plugin_api::ControlId),
    }
    match Selection::deserialize(deserializer)? {
        Selection::BuiltIn(name) if name == "default" => Ok(None),
        Selection::BuiltIn(name) => Err(serde::de::Error::unknown_variant(&name, &["default"])),
        Selection::Plugin(theme) => Ok(Some(theme)),
    }
}

/// 分区宽度与客户区高度使用逻辑像素，加载时修正过小的分区宽度。
#[derive(Debug, Clone, Copy, PartialEq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct WindowLayout {
    pub left_width: f32,
    pub main_width: f32,
    pub right_width: f32,
    pub height: f32,
}

impl WindowLayout {
    pub(crate) fn clamp_widths(&mut self) -> bool {
        let mut changed = false;
        for (width, minimum) in [
            (&mut self.left_width, MIN_LEFT_WIDTH),
            (&mut self.main_width, MIN_MAIN_WIDTH),
            (&mut self.right_width, MIN_RIGHT_WIDTH),
        ] {
            if width.is_finite() && *width < minimum {
                *width = minimum;
                changed = true;
            }
        }
        changed
    }
}

impl Default for WindowLayout {
    fn default() -> Self {
        Self {
            left_width: 280.0,
            main_width: MIN_MAIN_WIDTH,
            right_width: 440.0,
            height: 720.0,
        }
    }
}

/// 文件名相对于对应设备目录，激活项必须属于配置列表。
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct DeviceProfiles {
    pub profiles: Vec<String>,
    pub active: String,
}

impl Default for DeviceProfiles {
    fn default() -> Self {
        Self {
            profiles: vec!["default.yaml".into()],
            active: "default.yaml".into(),
        }
    }
}

impl Settings {
    /// 从 EXE 同级 config 加载，补齐设备索引并修正过小的分区宽度。
    pub fn load() -> Result<Self, Box<dyn Error>> {
        Ok(Self::load_at(&directory()?.join("settings.yaml"))?)
    }

    pub(crate) fn load_at(path: &Path) -> io::Result<Self> {
        let mut loaded = SETTINGS
            .lock()
            .map_err(|error| io::Error::other(error.to_string()))?;
        let settings = Self::read_disk(path)?;
        loaded.insert(path.to_owned(), settings.clone());
        Ok(settings)
    }

    /// 运行期间只读取已应用的内存设置，外部编辑在下次启动时处理。
    pub(crate) fn current_at(path: &Path) -> io::Result<Self> {
        let mut loaded = SETTINGS
            .lock()
            .map_err(|error| io::Error::other(error.to_string()))?;
        if let Some(settings) = loaded.get(path) {
            return Ok(settings.clone());
        }
        let settings = Self::read_disk(path)?;
        loaded.insert(path.to_owned(), settings.clone());
        Ok(settings)
    }

    fn read_disk(path: &Path) -> io::Result<Self> {
        let content = match fs::read_to_string(path) {
            Ok(content) => content,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                let language =
                    serde_saphyr::to_string(&Language::default()).map_err(io::Error::other)?;
                let defaults = format!(
                    "language: {language}\n{}",
                    include_str!("../config/settings.yaml")
                );
                create_if_missing(path, &defaults)?;
                fs::read_to_string(path)?
            }
            Err(error) => return Err(error),
        };
        let (mut settings, mut rewritten) = match Self::parse(&content) {
            Ok(settings) => (settings, false),
            Err(_) => (
                Self::repair(&content).map_err(|error| {
                    io::Error::new(error.kind(), format!("{}：{error}", path.display()))
                })?,
                true,
            ),
        };
        rewritten |= settings.window.clamp_widths();
        for device in crate::devices::gamepad::DEVICES {
            if let std::collections::btree_map::Entry::Vacant(entry) =
                settings.devices.entry(device.id.into())
            {
                entry.insert(DeviceProfiles::default());
                rewritten = true;
            }
        }
        if rewritten {
            let updated = serde_saphyr::to_string(&settings).map_err(io::Error::other)?;
            Self::parse(&updated)?;
            save_file(path, &updated, WriteMode::Overwrite)?;
        }
        Ok(settings)
    }

    /// 只修复可解析的 YAML：保留有效字段，忽略未知字段，损坏部分使用默认值。
    fn repair(content: &str) -> io::Result<Self> {
        use serde_json::Value;
        let value: BTreeMap<String, Value> = serde_saphyr::from_str(content)
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
        let mut settings = Self::parse(include_str!("../config/settings.yaml"))?;
        macro_rules! field {
            ($source:expr, $target:expr, $name:ident) => {
                if let Some(value) = $source.get(stringify!($name))
                    && let Ok(value) = serde_json::from_value(value.clone())
                {
                    $target.$name = value;
                }
            };
        }
        field!(value, settings, language);
        field!(value, settings, theme);
        field!(value, settings, debug);
        field!(value, settings, restore_mapping);
        if let Some(window) = value.get("window").and_then(Value::as_object) {
            field!(window, settings.window, left_width);
            field!(window, settings.window, main_width);
            field!(window, settings.window, right_width);
            field!(window, settings.window, height);
            let defaults = WindowLayout::default();
            for (width, fallback) in [
                (&mut settings.window.left_width, defaults.left_width),
                (&mut settings.window.main_width, defaults.main_width),
                (&mut settings.window.right_width, defaults.right_width),
                (&mut settings.window.height, defaults.height),
            ] {
                if !width.is_finite() || *width <= 0.0 {
                    *width = fallback;
                }
            }
            settings.window.clamp_widths();
        }
        if let Some(state) = value.get("controller_state").and_then(Value::as_object) {
            field!(state, settings.controller_state, mapped);
            field!(state, settings.controller_state, device_names);
            field!(state, settings.controller_state, hidden);
            field!(state, settings.controller_state, applications);
            field!(state, settings.controller_state, activated);
        }
        if let Some(sources) = value
            .get("repositories")
            .and_then(|value| value.get("third_party"))
            .and_then(Value::as_array)
        {
            for source in sources {
                if let Some(url) = source.get("url").and_then(Value::as_str)
                    && settings.repositories.add(url).is_ok()
                {
                    let enabled = source
                        .get("enabled")
                        .and_then(Value::as_bool)
                        .unwrap_or(true);
                    settings.repositories.set_enabled(url, enabled)?;
                }
            }
        }
        if let Some(devices) = value.get("devices").and_then(Value::as_object) {
            for (name, value) in devices {
                if validate_component(name).is_err()
                    || settings
                        .devices
                        .keys()
                        .any(|key| key != name && key.eq_ignore_ascii_case(name))
                {
                    continue;
                }
                let Some(value) = value.as_object() else {
                    continue;
                };
                let mut catalog = DeviceProfiles::default();
                field!(value, catalog, profiles);
                field!(value, catalog, active);
                let mut names = BTreeSet::new();
                catalog.profiles.retain(|name| {
                    validate_component(name).is_ok()
                        && name.len() > 5
                        && name.to_ascii_lowercase().ends_with(".yaml")
                        && names.insert(name.to_lowercase())
                });
                if catalog.profiles.is_empty() {
                    catalog = DeviceProfiles::default();
                }
                if !catalog.profiles.contains(&catalog.active) {
                    catalog.active = catalog.profiles[0].clone();
                }
                settings.devices.insert(name.clone(), catalog);
            }
        }
        Ok(settings)
    }

    /// 在内存中合并应用各模块的修改，验证成功后原子覆盖磁盘，不采纳外部文件内容。
    pub(crate) fn update_at(
        path: &Path,
        update: impl FnOnce(&mut Self) -> io::Result<()>,
    ) -> io::Result<Self> {
        let mut loaded = SETTINGS
            .lock()
            .map_err(|error| io::Error::other(error.to_string()))?;
        let mut settings = match loaded.get(path) {
            Some(settings) => settings.clone(),
            None => Self::read_disk(path)?,
        };
        update(&mut settings)?;
        let content = serde_saphyr::to_string(&settings).map_err(io::Error::other)?;
        Self::parse(&content)?;
        save_file(path, &content, WriteMode::Overwrite)?;
        loaded.insert(path.to_owned(), settings.clone());
        Ok(settings)
    }

    /// 严格解析和验证，不读取文件；应用生成的设置必须通过此校验。
    pub(crate) fn parse(content: &str) -> io::Result<Self> {
        let mut settings: Self = serde_saphyr::from_str(content)
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
        settings.repositories.validate()?;
        for (name, value) in [
            ("left_width", settings.window.left_width),
            ("main_width", settings.window.main_width),
            ("right_width", settings.window.right_width),
        ] {
            if !value.is_finite() {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    i18n!(err_settings_finite_width, name = name),
                ));
            }
        }
        if !settings.window.height.is_finite() || settings.window.height <= 0.0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                i18n!(err_settings_positive_height),
            ));
        }
        if settings.devices.is_empty() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                i18n!(err_settings_empty_devices),
            ));
        }
        let mut device_names = BTreeSet::new();
        for (device, catalog) in &settings.devices {
            validate_component(device)?;
            if !device_names.insert(device.to_lowercase()) {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    i18n!(err_settings_duplicate_device, device = device),
                ));
            }
            let mut profile_names = BTreeSet::new();
            for name in &catalog.profiles {
                validate_component(name).map_err(|error| {
                    io::Error::new(
                        error.kind(),
                        i18n!(err_settings_device, device = device, error = error),
                    )
                })?;
                if name.len() <= 5 || !name.to_ascii_lowercase().ends_with(".yaml") {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        i18n!(err_settings_yaml_profile, device = device, name = name),
                    ));
                }
                if !profile_names.insert(name.to_lowercase()) {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        i18n!(err_settings_duplicate_profile, device = device, name = name),
                    ));
                }
            }
            if !catalog.profiles.contains(&catalog.active) {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    i18n!(err_settings_active_profile, catalog.active, device = device),
                ));
            }
        }
        Ok(settings)
    }

    /// 合并内存中的设置并覆盖保存窗口布局。
    pub(crate) fn save_window_at(path: &Path, window: WindowLayout) -> io::Result<()> {
        Self::update_at(path, |settings| {
            settings.window = window;
            settings.window.clamp_widths();
            Ok(())
        })
        .map(|_| ())
    }

    /// 合并最新设置，只移除草稿明确删除的映射记录，保留后台刚记住的设备及隐藏清理信息。
    pub(crate) fn save_preferences_at(
        path: &Path,
        repositories: &crate::plugins::repository::Sources,
        language: Language,
        theme: Option<padnorm_plugin_api::ControlId>,
        restore_mapping: bool,
        removed_mappings: &BTreeSet<String>,
    ) -> io::Result<Self> {
        Self::update_at(path, |settings| {
            settings.repositories = repositories.clone();
            settings.language = language;
            settings.theme = theme;
            #[cfg(windows)]
            if settings.theme.is_some() {
                settings.clear_unavailable_theme(crate::plugins::registry()?.as_ref());
            }
            settings.restore_mapping = restore_mapping;
            for id in removed_mappings {
                settings.controller_state.mapped.remove(id);
                settings.controller_state.device_names.remove(id);
            }
            Ok(())
        })
    }

    /// 只清除已停用或卸载的主题引用，锁内复核以保留并发保存的其它设置。
    #[cfg(windows)]
    pub(crate) fn reconcile_theme_at(path: &Path) -> io::Result<Self> {
        let mut current = Self::current_at(path)?;
        if !current.clear_unavailable_theme(crate::plugins::registry()?.as_ref()) {
            return Ok(current);
        }
        Self::update_at(path, |settings| {
            settings.clear_unavailable_theme(crate::plugins::registry()?.as_ref());
            Ok(())
        })
    }

    #[cfg(windows)]
    fn clear_unavailable_theme(&mut self, registry: &crate::plugins::Registry) -> bool {
        if self
            .theme
            .as_ref()
            .is_some_and(|selection| registry.theme_plugin(selection).is_none())
        {
            self.theme = None;
            return true;
        }
        false
    }

    /// 在同一把写锁内读取并修改设备状态，所有权刷新不能覆盖界面刚删除的映射意图。
    pub(crate) fn save_controller_state_at(
        path: &Path,
        update: impl FnOnce(&mut ControllerState),
    ) -> io::Result<ControllerState> {
        Self::update_at(path, |settings| {
            update(&mut settings.controller_state);
            Ok(())
        })
        .map(|settings| settings.controller_state)
    }

    /// 同型号目录的基线比较与替换必须处于同一把设置写锁内，回滚也不能覆盖后续修改。
    pub(crate) fn save_device_profiles_at(
        path: &Path,
        device: &str,
        expected: &DeviceProfiles,
        catalog: DeviceProfiles,
    ) -> io::Result<Self> {
        Self::update_at(path, |settings| {
            if settings.devices.get(device) != Some(expected) {
                return Err(io::Error::other(i18n!(err_mapping_external_change)));
            }
            settings.devices.insert(device.to_owned(), catalog);
            Ok(())
        })
    }

    pub(crate) fn active_profile_path(
        &self,
        config_dir: &Path,
        device: &str,
    ) -> io::Result<PathBuf> {
        let catalog = self.devices.get(device).ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                i18n!(err_settings_missing_device, device = device),
            )
        })?;
        Ok(config_dir.join(device).join(&catalog.active))
    }
}

fn validate_component(name: &str) -> io::Result<()> {
    let stem = name
        .split('.')
        .next()
        .unwrap_or_default()
        .to_ascii_uppercase();
    let reserved = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (stem.len() == 4
            && (stem.starts_with("COM") || stem.starts_with("LPT"))
            && matches!(stem.as_bytes()[3], b'1'..=b'9'));
    if name.is_empty()
        || name.ends_with(['.', ' '])
        || name
            .chars()
            .any(|character| character.is_control() || "<>:\"/\\|?*".contains(character))
        || reserved
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            i18n!(err_settings_invalid_name, name = name),
        ));
    }
    Ok(())
}

/// 所有运行配置相对于实际 EXE 定位，不依赖当前工作目录。
pub(crate) fn directory() -> io::Result<PathBuf> {
    let executable = std::env::current_exe()?;
    let parent = executable
        .parent()
        .ok_or_else(|| io::Error::other(i18n!(err_settings_exe_directory)))?;
    Ok(parent.join("config"))
}

/// 只创建缺失的配置；首次写入失败时直接报告，已有内容绝不重置。
pub(crate) fn create_if_missing(path: &Path, content: &str) -> io::Result<()> {
    match save_file(path, content, WriteMode::CreateNew) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => Ok(()),
        Err(error) => Err(error),
    }
}

/// 配置文件统一写盘入口；串行完成原文检查和替换，首次创建保留排他语义。
pub(crate) fn save_file(path: &Path, content: &str, mode: WriteMode<'_>) -> io::Result<()> {
    use std::sync::atomic::{AtomicU64, Ordering};

    let _write = FILE_WRITE
        .lock()
        .map_err(|error| io::Error::other(error.to_string()))?;
    static NEXT_FILE: AtomicU64 = AtomicU64::new(0);
    let filename = path.file_name().ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            i18n!(err_settings_missing_filename),
        )
    })?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let destination = if matches!(mode, WriteMode::CreateNew) {
        path.to_owned()
    } else {
        path.with_file_name(format!(
            ".{}.{}.{}.tmp",
            filename.to_string_lossy(),
            std::process::id(),
            NEXT_FILE.fetch_add(1, Ordering::Relaxed),
        ))
    };
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&destination)?;
    let result = (|| {
        file.write_all(content.as_bytes())?;
        file.sync_all()?;
        drop(file);
        if matches!(mode, WriteMode::CreateNew) {
            return Ok(());
        }
        if let WriteMode::IfUnchanged(expected) = mode
            && fs::read_to_string(path)? != expected
        {
            return Err(io::Error::other(i18n!(err_settings_external_change)));
        }
        fs::rename(&destination, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&destination);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_saves_serialize_compare_and_replace_without_overwriting_new_files() {
        let root = std::env::temp_dir().join(format!(
            "padnorm-file-save-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let path = root.join("settings.yaml");
        save_file(&path, "baseline", WriteMode::CreateNew).unwrap();
        assert_eq!(
            save_file(&path, "unexpected", WriteMode::CreateNew)
                .unwrap_err()
                .kind(),
            io::ErrorKind::AlreadyExists
        );
        assert_eq!(fs::read_to_string(&path).unwrap(), "baseline");
        let start = std::sync::Barrier::new(2);
        std::thread::scope(|scope| {
            let first = scope.spawn(|| {
                start.wait();
                save_file(&path, "first", WriteMode::IfUnchanged("baseline"))
            });
            let second = scope.spawn(|| {
                start.wait();
                save_file(&path, "second", WriteMode::IfUnchanged("baseline"))
            });
            let results = [first.join().unwrap(), second.join().unwrap()];
            assert_eq!(results.iter().filter(|result| result.is_ok()).count(), 1);
        });
        assert!(matches!(
            fs::read_to_string(&path).unwrap().as_str(),
            "first" | "second"
        ));
        assert_eq!(fs::read_dir(&root).unwrap().count(), 1);
        assert!(root.starts_with(std::env::temp_dir()));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn remembered_mapping_survives_preferences_and_window_saves() {
        let root = std::env::temp_dir().join(format!(
            "padnorm-controller-state-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let path = root.join("settings.yaml");
        let settings = Settings::load_at(&path).unwrap();
        assert!(settings.restore_mapping);
        let state = ControllerState {
            mapped: BTreeMap::from([(
                "controller-path".into(),
                vec!["HID\\test".into(), "BTHENUM\\test".into()],
            )]),
            device_names: BTreeMap::from([("controller-path".into(), "DualSense Edge".into())]),
            hidden: vec!["HID\\test".into(), "BTHENUM\\test".into()],
            applications: vec!["application-path".into()],
            activated: true,
        };
        Settings::save_controller_state_at(&path, |current| *current = state.clone()).unwrap();
        Settings::save_preferences_at(
            &path,
            &settings.repositories,
            Language::En,
            None,
            false,
            &BTreeSet::new(),
        )
        .unwrap();
        Settings::save_window_at(&path, settings.window).unwrap();
        let saved = Settings::load_at(&path).unwrap();
        assert!(!saved.restore_mapping);
        assert_eq!(saved.controller_state, state);
        assert_eq!(saved.language, Language::En);
        assert_eq!(saved.theme, None);
        assert_eq!(
            saved.controller_state.remembered_devices()["controller-path"],
            "DualSense Edge"
        );
        // 名称和取消意图只由对应写入者修改；晚到的隐藏所有权快照不能恢复已删除记录。
        Settings::save_controller_state_at(&path, |current| {
            current
                .mapped
                .insert("new-controller".into(), vec!["HID\\new".into()]);
            current
                .device_names
                .insert("new-controller".into(), "Xbox 360".into());
        })
        .unwrap();
        let removed = BTreeSet::from(["controller-path".into()]);
        let saved = Settings::save_preferences_at(
            &path,
            &saved.repositories,
            saved.language,
            saved.theme.clone(),
            true,
            &removed,
        )
        .unwrap();
        assert_eq!(saved.theme, None);
        assert_eq!(
            saved.controller_state.remembered_devices(),
            BTreeMap::from([("new-controller".into(), "Xbox 360".into())])
        );
        let refreshed =
            Settings::save_controller_state_at(&path, |current| current.update_hiding(&state))
                .unwrap();
        assert_eq!(refreshed.mapped, saved.controller_state.mapped);
        assert_eq!(refreshed.device_names, saved.controller_state.device_names);
        assert_eq!(refreshed.hidden, state.hidden);
        let mut legacy = ControllerState::default();
        for id in [
            r"\\?\hid#vid_054c&pid_0df2&mi_03#old",
            r"\\?\hid#{service}_vid&0002054c_pid&0df2#old",
        ] {
            legacy.mapped.insert(id.into(), Vec::new());
        }
        assert!(
            legacy
                .remembered_devices()
                .values()
                .all(|name| name == "DualSense Edge")
        );
        assert!(root.starts_with(std::env::temp_dir()));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn window_layout_uses_memory_and_overwrites_external_edits() {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let directory =
            std::env::temp_dir().join(format!("padnorm-window-{}-{unique}", std::process::id()));
        let path = directory.join("settings.yaml");
        let legacy = "debug: false\ndevices:\n  dualsense_5: {}\n";
        assert_eq!(
            Settings::parse(legacy).unwrap().language,
            Language::default()
        );
        for (locale, language) in [
            ("en", Language::En),
            ("ja", Language::Ja),
            ("ko", Language::Ko),
            ("fr", Language::Fr),
            ("de", Language::De),
        ] {
            let settings = Settings::parse(&format!("{legacy}language: {locale}\n")).unwrap();
            assert_eq!(settings.language, language);
            assert_eq!(
                Settings::parse(&serde_saphyr::to_string(&settings).unwrap())
                    .unwrap()
                    .language,
                language
            );
        }
        assert!(Settings::parse(&format!("{legacy}language: unknown\n")).is_err());
        assert_eq!(
            Settings::parse(legacy).unwrap().window,
            WindowLayout::default()
        );
        let latest = legacy.replace("debug: false", "debug: true").replace(
            "dualsense_5: {}",
            "dualsense_5: {profiles: [default.yaml, custom.yaml], active: custom.yaml}",
        );
        let latest = format!("{latest}language: zh-hant\n");
        create_if_missing(&path, &latest).unwrap();
        let window = WindowLayout {
            left_width: 280.5,
            main_width: 1050.25,
            right_width: 460.0,
            height: 840.75,
        };
        Settings::save_window_at(&path, window).unwrap();
        let content = fs::read_to_string(&path).unwrap();
        let saved = Settings::parse(&content).unwrap();
        assert_eq!(saved.window, window);
        assert_eq!(saved.language, Language::ZhHant);
        assert!(content.contains("language: zh-hant"));
        Settings::save_preferences_at(
            &path,
            &saved.repositories,
            Language::De,
            None,
            saved.restore_mapping,
            &BTreeSet::new(),
        )
        .unwrap();
        assert_eq!(
            Settings::parse(&fs::read_to_string(&path).unwrap())
                .unwrap()
                .language,
            Language::De
        );
        let preferences = Settings::parse(&fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(preferences.window, saved.window);
        assert_eq!(preferences.debug, saved.debug);
        assert_eq!(preferences.devices, saved.devices);
        assert_eq!(preferences.repositories, saved.repositories);
        assert!(saved.debug);
        assert_eq!(saved.devices["dualsense_5"].active, "custom.yaml");
        assert_eq!(
            saved.devices["dualsense_5"].profiles,
            ["default.yaml", "custom.yaml"]
        );
        assert_eq!(
            Settings::parse(&serde_saphyr::to_string(&saved).unwrap())
                .unwrap()
                .window,
            window
        );
        for (field, minimum) in [
            ("left_width", MIN_LEFT_WIDTH),
            ("main_width", MIN_MAIN_WIDTH),
            ("right_width", MIN_RIGHT_WIDTH),
        ] {
            for too_small in [-1.0, 0.0, minimum - 1.0] {
                let mut edited = saved.clone();
                let (width, expected) = match field {
                    "left_width" => (
                        &mut edited.window.left_width,
                        WindowLayout {
                            left_width: minimum,
                            ..window
                        },
                    ),
                    "main_width" => (
                        &mut edited.window.main_width,
                        WindowLayout {
                            main_width: minimum,
                            ..window
                        },
                    ),
                    _ => (
                        &mut edited.window.right_width,
                        WindowLayout {
                            right_width: minimum,
                            ..window
                        },
                    ),
                };
                *width = too_small;
                fs::write(&path, serde_saphyr::to_string(&edited).unwrap()).unwrap();
                let corrected = Settings::load_at(&path).unwrap();
                assert_eq!(corrected.window, expected);
                assert!(corrected.debug);
                assert_eq!(
                    corrected.devices["dualsense_5"],
                    saved.devices["dualsense_5"]
                );
                let rewritten = fs::read_to_string(&path).unwrap();
                assert_eq!(Settings::parse(&rewritten).unwrap().window, expected);
                assert_eq!(Settings::load_at(&path).unwrap().window, expected);
                assert_eq!(fs::read_to_string(&path).unwrap(), rewritten);
                Settings::save_window_at(&path, edited.window).unwrap();
                assert_eq!(
                    Settings::parse(&fs::read_to_string(&path).unwrap())
                        .unwrap()
                        .window,
                    expected
                );
            }
        }
        fs::write(&path, &content).unwrap();
        for invalid in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            assert!(
                Settings::save_window_at(
                    &path,
                    WindowLayout {
                        left_width: invalid,
                        ..window
                    },
                )
                .is_err()
            );
            assert_eq!(fs::read_to_string(&path).unwrap(), content);
            let invalid_file = serde_saphyr::to_string(&Settings {
                window: WindowLayout {
                    main_width: invalid,
                    ..window
                },
                ..saved.clone()
            })
            .unwrap();
            fs::write(&path, &invalid_file).unwrap();
            assert!(Settings::load_at(&path).is_err());
            assert_eq!(fs::read_to_string(&path).unwrap(), invalid_file);
            fs::write(&path, &content).unwrap();
        }
        fs::write(&path, "debug: [").unwrap();
        Settings::save_window_at(&path, window).unwrap();
        let saved = Settings::parse(&fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(saved.window, window);
        assert_eq!(saved.devices["dualsense_5"].active, "custom.yaml");
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn startup_repairs_known_fields_and_rejects_unparseable_yaml() {
        #[cfg(windows)]
        for (language, expected) in [
            (0x0804, Language::ZhHans),
            (0x1004, Language::ZhHans),
            (0x0004, Language::ZhHans),
            (0x7804, Language::ZhHans),
            (0x0404, Language::ZhHant),
            (0x0c04, Language::ZhHant),
            (0x1404, Language::ZhHant),
            (0x7c04, Language::ZhHant),
            (0x0409, Language::En),
            (0x0809, Language::En),
            (0x040a, Language::En),
            (0x040c, Language::Fr),
            (0x080c, Language::Fr),
            (0x0c0c, Language::Fr),
            (0x000c, Language::Fr),
            (0x0407, Language::De),
            (0x0807, Language::De),
            (0x0c07, Language::De),
            (0x0007, Language::De),
            (0x0411, Language::Ja),
            (0x0011, Language::Ja),
            (0x0412, Language::Ko),
            (0x0012, Language::Ko),
            (0, Language::En),
        ] {
            assert_eq!(Language::from_windows_ui_language(language), expected);
        }
        let executable = std::env::current_exe().unwrap();
        assert_eq!(
            directory().unwrap(),
            executable.parent().unwrap().join("config")
        );
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let directory =
            std::env::temp_dir().join(format!("padnorm-settings-{}-{unique}", std::process::id()));
        let path = directory.join("config/settings.yaml");
        let defaults = Settings::load_at(&path).unwrap();
        assert_eq!(defaults.language, Language::default());
        assert!(!defaults.debug);
        assert_eq!(defaults.devices["dualsense_edge"].active, "default.yaml");
        let original = fs::read_to_string(&path).unwrap();
        assert_eq!(
            original
                .lines()
                .filter(|line| line.starts_with("language:"))
                .count(),
            1
        );
        assert!(original.lines().any(|line| line == "theme: default"));
        assert!(Settings::parse(&original.replace("theme: default", "theme: Default")).is_err());
        assert_eq!(
            Settings::load_at(&path).unwrap().language,
            defaults.language
        );
        assert_eq!(fs::read_to_string(&path).unwrap(), original);
        fs::write(&path, original.replace("debug: false", "debug: true")).unwrap();
        assert!(Settings::load_at(&path).unwrap().debug);
        let mut older = defaults.clone();
        older.language = Language::ZhHant;
        older.debug = true;
        older.devices.remove("dualsense_5");
        older
            .devices
            .get_mut("dualsense_edge")
            .unwrap()
            .profiles
            .push("custom.yaml".into());
        older.devices.get_mut("dualsense_edge").unwrap().active = "custom.yaml".into();
        fs::write(&path, serde_saphyr::to_string(&older).unwrap()).unwrap();
        let expanded = Settings::load_at(&path).unwrap();
        assert_eq!(expanded.language, Language::ZhHant);
        assert!(expanded.debug);
        assert_eq!(expanded.devices["dualsense_edge"].active, "custom.yaml");
        assert_eq!(expanded.devices["dualsense_5"].active, "default.yaml");

        let missing_devices = "debug: true\n";
        for invalid in [
            missing_devices.into(),
            format!("{missing_devices}devices: {{}}\n"),
            format!("{original}highlight_radius: 100.0\n"),
            format!("{original}weight_diameter_scale: 3.0\n"),
        ] {
            fs::write(&path, &invalid).unwrap();
            let repaired = Settings::load_at(&path).unwrap();
            assert_eq!(repaired.devices["dualsense_edge"].active, "default.yaml");
            let content = fs::read_to_string(&path).unwrap();
            assert!(Settings::parse(&content).is_ok());
            assert!(!content.contains("highlight_radius"));
            assert!(!content.contains("weight_diameter_scale"));
        }
        fs::write(&path, "debug: [").unwrap();
        assert!(Settings::load_at(&path).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), "debug: [");
        let repairable = r#"language: ja
debug: true
restore_mapping: false
unknown: discard
window:
  left_width: 333.5
  right_width: broken
  unknown: discard
controller_state:
  mapped: {offline: ['HID\offline']}
  device_names: {offline: DualSense Edge}
  hidden: ['HID\offline']
  unknown: discard
repositories:
  third_party:
    - {url: 'https://example.com/online_repo.yaml', enabled: false, unknown: discard}
    - {url: 'file:///invalid.yaml', enabled: true}
devices:
  dualsense_edge:
    profiles: [custom.yaml, '../escape.yaml', CUSTOM.yaml]
    active: missing.yaml
    unknown: discard
  dualsense_5: broken
"#;
        fs::write(&path, repairable).unwrap();
        let repaired = Settings::load_at(&path).unwrap();
        assert_eq!(repaired.language, Language::Ja);
        assert!(repaired.debug);
        assert!(!repaired.restore_mapping);
        assert_eq!(repaired.window.left_width, 333.5);
        assert_eq!(
            repaired.window.right_width,
            WindowLayout::default().right_width
        );
        assert_eq!(repaired.controller_state.hidden, [r"HID\offline"]);
        assert_eq!(
            repaired.controller_state.device_names["offline"],
            "DualSense Edge"
        );
        assert_eq!(repaired.devices["dualsense_edge"].profiles, ["custom.yaml"]);
        assert_eq!(repaired.devices["dualsense_edge"].active, "custom.yaml");
        assert_eq!(repaired.devices["dualsense_5"], DeviceProfiles::default());
        assert_eq!(repaired.repositories.list().len(), 2);
        assert!(!repaired.repositories.list()[1].enabled);
        assert!(!fs::read_to_string(&path).unwrap().contains("unknown"));
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn device_catalogs_select_profiles_in_separate_directories() {
        let settings = Settings::parse(
            r#"debug: false
devices:
  dualsense_edge:
    profiles: [default.yaml, 自定义.yaml]
    active: 自定义.yaml
  dualsense_5: {}
  xbox_one: {}
"#,
        )
        .unwrap();
        assert_eq!(settings.devices.len(), 3);
        assert_eq!(settings.devices["dualsense_edge"].profiles.len(), 2);
        assert_eq!(settings.devices["xbox_one"].profiles, ["default.yaml"]);
        let root = Path::new("config");
        assert_eq!(
            settings
                .active_profile_path(root, "dualsense_edge")
                .unwrap(),
            root.join("dualsense_edge/自定义.yaml")
        );
        assert_eq!(
            settings.active_profile_path(root, "dualsense_5").unwrap(),
            root.join("dualsense_5/default.yaml")
        );
        assert!(settings.active_profile_path(root, "missing").is_err());
    }

    #[test]
    fn catalogs_reject_invalid_paths_duplicates_and_missing_active_profiles() {
        let initial = Settings::parse(include_str!("../config/settings.yaml")).unwrap();
        for names in [
            vec![],
            vec!["default.yaml", "DEFAULT.yaml"],
            vec!["../default.yaml"],
            vec!["nested/default.yaml"],
            vec!["nested\\default.yaml"],
            vec!["C:\\default.yaml"],
            vec!["con.yaml"],
            vec!["default?.yaml"],
            vec!["default.yaml "],
            vec!["default.json"],
            vec![".yaml"],
            vec!["other.yaml"],
        ] {
            let mut settings = initial.clone();
            settings.devices.get_mut("dualsense_edge").unwrap().profiles =
                names.into_iter().map(String::from).collect();
            assert!(Settings::parse(&serde_saphyr::to_string(&settings).unwrap()).is_err());
        }
        for device in ["../edge", "", "AUX", "edge.", "DUALSENSE_EDGE"] {
            let mut settings = initial.clone();
            settings
                .devices
                .insert(device.into(), DeviceProfiles::default());
            assert!(Settings::parse(&serde_saphyr::to_string(&settings).unwrap()).is_err());
        }
    }
}
