//! 全局设置的 YAML 结构、默认值、校验与修复。

use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::io;
use std::path::Path;
use std::path::PathBuf;
#[cfg(padnorm_desktop)]
use std::sync::LazyLock;

use padnorm_message::Language;
use padnorm_message::message;
use serde::Deserialize;
use serde::Serialize;
#[cfg(padnorm_desktop)]
use tokio::sync::watch;

/// 草稿未动时保留磁盘值；同一修改单位内冲突时采用草稿值。
pub(crate) fn apply_draft_diff<T: Clone + PartialEq>(base: &T, ours: &T, theirs: &T) -> T {
    if base == ours {
        theirs.clone()
    } else {
        ours.clone()
    }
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
    pub hidden_devices: Vec<String>,
    pub allowed_clients: Vec<String>,
    pub owns_activation: bool,
}

impl ControllerState {
    #[cfg(test)]
    pub(crate) fn update_hiding(&mut self, next: &Self) {
        self.hidden_devices.clone_from(&next.hidden_devices);
        self.allowed_clients.clone_from(&next.allowed_clients);
        self.owns_activation = next.owns_activation;
    }

    pub(crate) fn remembered_devices(&self) -> BTreeMap<String, String> {
        self.mapped
            .keys()
            .map(|id| {
                let name = self.device_names.get(id).cloned().unwrap_or_default();
                (id.clone(), name)
            })
            .collect()
    }
}

// 三个分区的最小宽度统一在此定义，配置修正与界面布局共用。
pub(crate) const MIN_LEFT_WIDTH: f32 = 280.0;
pub(crate) const MIN_MAIN_WIDTH: f32 = 680.0;
pub(crate) const MIN_RIGHT_WIDTH: f32 = 400.0;

/// 使用系统显示语言，找不到对应译文时使用英语。
pub fn system_language() -> Language {
    let system = padnorm_platform::locale::ui_language();
    Language::ALL
        .iter()
        .copied()
        .find(|language| language.code() == system)
        .unwrap_or(Language::En)
}

#[cfg(padnorm_desktop)]
static LANGUAGE_UPDATES: LazyLock<watch::Sender<Language>> =
    LazyLock::new(|| watch::channel(Language::ZhHans).0);

/// 当前应用语言也用于插件的语言环境。
#[cfg(padnorm_desktop)]
pub(crate) fn language() -> Language {
    *LANGUAGE_UPDATES.borrow()
}

/// 更新应用语言，并通知正在运行的插件。
#[cfg(padnorm_desktop)]
pub(crate) fn set_language(language: Language) {
    LANGUAGE_UPDATES.send_if_modified(|current| {
        let changed = *current != language;
        *current = language;
        changed
    });
}

#[cfg(padnorm_desktop)]
pub(crate) fn subscribe_language() -> watch::Receiver<Language> {
    LANGUAGE_UPDATES.subscribe()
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
    #[serde(default = "system_language")]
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

/// 设置页提交的标量改动。空选项表示沿用当前磁盘值。
#[derive(Default)]
pub(crate) struct PreferenceChanges {
    pub(crate) language: Option<Language>,
    pub(crate) theme: Option<Option<padnorm_plugin_api::ControlId>>,
    pub(crate) restore_mapping: Option<bool>,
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

/// 文件名相对于对应设备目录，顺序用于侧栏展示，激活项必须属于配置列表。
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

pub(crate) fn is_default_profile(name: &str) -> bool {
    name.eq_ignore_ascii_case("default.yaml")
}

impl Settings {
    /// 修正分区宽度和设备目录，返回是否需要写回。
    pub(crate) fn normalize(&mut self) -> bool {
        let mut rewritten = self.window.clamp_widths();
        for device in crate::mapping::gamepad::device::models::DEVICES {
            if let std::collections::btree_map::Entry::Vacant(entry) =
                self.devices.entry(device.id.into())
            {
                entry.insert(DeviceProfiles::default());
                rewritten = true;
            }
        }
        for catalog in self.devices.values_mut() {
            if let Some(index) = catalog
                .profiles
                .iter()
                .position(|name| is_default_profile(name))
                && index != 0
            {
                catalog.profiles[..=index].rotate_right(1);
                rewritten = true;
            }
        }
        rewritten
    }

    /// 只修复可解析的 YAML：保留有效字段，忽略未知字段，损坏部分使用默认值。
    pub(crate) fn repair(content: &str) -> io::Result<Self> {
        use serde_json::Value;
        let value: BTreeMap<String, Value> = serde_saphyr::from_str(content)
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
        let mut settings = Self::parse(include_str!("../../config/settings.yaml"))?;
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
            field!(state, settings.controller_state, hidden_devices);
            field!(state, settings.controller_state, allowed_clients);
            field!(state, settings.controller_state, owns_activation);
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

    /// 严格解析和验证，不读取文件；应用生成的设置必须通过此校验。
    pub(crate) fn parse(content: &str) -> io::Result<Self> {
        let mut settings: Self = serde_saphyr::from_str(content)
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
        settings.validate()?;
        Ok(settings)
    }

    /// 直接校验内存结构；保存与目录索引提交不再经过序列化往返。
    pub(crate) fn validate(&mut self) -> io::Result<()> {
        self.repositories.validate()?;
        for (name, value) in [
            ("left_width", self.window.left_width),
            ("main_width", self.window.main_width),
            ("right_width", self.window.right_width),
        ] {
            if !value.is_finite() {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    message::err_settings_finite_width(&name),
                ));
            }
        }
        if !self.window.height.is_finite() || self.window.height <= 0.0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                message::err_settings_positive_height(),
            ));
        }
        if self.devices.is_empty() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                message::err_settings_empty_devices(),
            ));
        }
        let mut device_names = BTreeSet::new();
        for (device, catalog) in &self.devices {
            validate_component(device)?;
            if !device_names.insert(device.to_lowercase()) {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    message::err_settings_duplicate_device(&device),
                ));
            }
            let mut profile_names = BTreeSet::new();
            for name in &catalog.profiles {
                validate_component(name).map_err(|error| {
                    io::Error::new(error.kind(), message::err_settings_device(&device, &error))
                })?;
                if name.len() <= 5 || !name.to_ascii_lowercase().ends_with(".yaml") {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        message::err_settings_yaml_profile(&device, &name),
                    ));
                }
                if !profile_names.insert(name.to_lowercase()) {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        message::err_settings_duplicate_profile(&device, &name),
                    ));
                }
            }
            if !catalog.profiles.contains(&catalog.active) {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    message::err_settings_active_profile(&catalog.active, &device),
                ));
            }
        }
        Ok(())
    }

    pub(crate) fn active_profile_path(
        &self,
        config_dir: &Path,
        device: &str,
    ) -> io::Result<PathBuf> {
        let catalog = self.devices.get(device).ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                message::err_settings_missing_device(&device),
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
            message::err_settings_invalid_name(&name),
        ));
    }
    Ok(())
}

#[cfg(test)]
#[path = "../../tests/src/settings/configuration_test.rs"]
mod tests;
