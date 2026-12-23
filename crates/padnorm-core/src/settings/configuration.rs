//! 全局设置的 YAML 结构、默认值、校验与修复。

use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::io;
#[cfg(padnorm_desktop)]
use std::sync::LazyLock;

use padnorm_gamepad::discovery::RememberedDevice;
use padnorm_message::Language;
use padnorm_message::message;
#[cfg(padnorm_desktop)]
use padnorm_platform::discovery::same_path;
#[cfg(padnorm_desktop)]
use padnorm_platform::gamepad::find_by_path;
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

/// 目录顺序和插件表单字段不允许静默覆盖同一项上的并发修改。
pub(crate) fn merge_checked<'a, T: PartialEq>(
    base: &'a T,
    edited: &'a T,
    disk: &'a T,
) -> Option<&'a T> {
    (base == edited || base == disk || edited == disk)
        .then(|| apply_draft_diff(&base, &edited, &disk))
}

fn enabled_by_default() -> bool {
    true
}

/// 设备上次启用的映射和本程序拥有的隐藏条目；不接管其他工具的配置。
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct ControllerState {
    pub mapped: BTreeMap<String, RememberedDevice>,
    pub hidden_devices: Vec<String>,
    pub allowed_clients: Vec<String>,
    pub owns_activation: bool,
}

impl ControllerState {
    #[cfg(padnorm_desktop)]
    fn merge_duplicate_paths(&mut self) -> bool {
        let original = self.mapped.len();
        if original < 2 {
            return false;
        }
        // 沿用原先恢复时匹配到的首条记录，保留每个别名已登记的隔离目标。
        for (id, device) in std::mem::take(&mut self.mapped) {
            if let Some((_, saved)) = self.mapped.iter_mut().find(|(key, _)| same_path(key, &id)) {
                for target in device.targets {
                    if !saved.targets.iter().any(|old| same_path(old, &target)) {
                        saved.targets.push(target);
                    }
                }
            } else {
                self.mapped.insert(id, device);
            }
        }
        self.mapped.len() != original
    }

    pub(crate) fn set_mapping(&mut self, id: &str, mapping: Option<RememberedDevice>) {
        #[cfg(padnorm_desktop)]
        let id = find_by_path(&self.mapped, id).map_or(id, |(key, _)| key);
        let key = id.to_owned();
        if let Some(mapping) = mapping {
            self.mapped.insert(key, mapping);
        } else {
            self.mapped.remove(&key);
        }
    }

    pub(crate) fn remembered_devices(&self) -> BTreeMap<String, String> {
        self.mapped
            .iter()
            .map(|(id, device)| (id.clone(), device.name.clone()))
            .collect()
    }
}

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
    pub restore_mapping: bool,
    #[serde(default)]
    pub(crate) controller_state: ControllerState,
    /// 应用及插件使用的语言，缺失时按系统显示语言选择。
    #[serde(default = "system_language")]
    pub language: Language,
    /// 官方源固定提供；这里只保存用户添加的第三方仓库。
    #[serde(default)]
    pub repositories: crate::plugins::repository::Sources,
    /// 每个型号的侧栏顺序和激活项。
    pub devices: BTreeMap<String, DeviceProfiles>,
}

/// 设置页提交的标量改动。空选项表示沿用当前磁盘值。
#[derive(Default)]
pub struct PreferenceChanges {
    pub language: Option<Language>,
    pub restore_mapping: Option<bool>,
}

/// profiles 只记录排序。激活文件暂时移走时，active 仍指向内存中使用的配置。
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct DeviceProfiles {
    pub profiles: Vec<String>,
    pub active: String,
}

const DEFAULT_PROFILE: &str = "default.yaml";

impl Default for DeviceProfiles {
    fn default() -> Self {
        Self {
            profiles: vec![DEFAULT_PROFILE.into()],
            active: DEFAULT_PROFILE.into(),
        }
    }
}

pub fn is_default_profile(name: &str) -> bool {
    name.eq_ignore_ascii_case(DEFAULT_PROFILE)
}

/// 去掉登记配置的 YAML 后缀，保留名称原有的大小写和其他点号。
pub fn profile_stem(filename: &str) -> Option<&str> {
    let (stem, extension) = filename.rsplit_once('.')?;
    extension.eq_ignore_ascii_case("yaml").then_some(stem)
}

impl DeviceProfiles {
    /// 配置列表跨平台按 Unicode 小写去重，实际路径保留原拼写。
    pub(crate) fn name_key(name: &str) -> String {
        name.to_lowercase()
    }

    pub(crate) fn valid_name(name: &str) -> bool {
        profile_stem(name).is_some_and(|stem| !stem.is_empty()) && validate_component(name).is_ok()
    }

    pub(crate) fn activate_default(&mut self) {
        if let Some(name) = self.profiles.iter().find(|name| is_default_profile(name)) {
            self.active.clone_from(name);
        } else {
            if !is_default_profile(&self.active) {
                self.active = DEFAULT_PROFILE.into();
            }
            self.profiles.insert(0, self.active.clone());
        }
    }

    pub(crate) fn pin_default(&mut self) -> bool {
        if let Some(index) = self
            .profiles
            .iter()
            .position(|name| is_default_profile(name))
            && index != 0
        {
            self.profiles[..=index].rotate_right(1);
            return true;
        }
        false
    }

    pub(crate) fn validate(&self, device: &str) -> io::Result<()> {
        let mut names = BTreeSet::new();
        for name in &self.profiles {
            validate_component(name).map_err(|error| {
                io::Error::new(error.kind(), message::err_settings_device(&device, &error))
            })?;
            if profile_stem(name).is_none_or(str::is_empty) {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    message::err_settings_yaml_profile(&device, &name),
                ));
            }
            if !names.insert(Self::name_key(name)) {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    message::err_settings_duplicate_profile(&device, &name),
                ));
            }
        }
        if !Self::valid_name(&self.active) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                message::err_settings_active_profile(&self.active, &device),
            ));
        }
        Ok(())
    }
}

impl Settings {
    pub(crate) fn defaults() -> Self {
        let mut settings = Self {
            restore_mapping: enabled_by_default(),
            controller_state: ControllerState::default(),
            language: system_language(),
            repositories: crate::plugins::repository::Sources::default(),
            devices: BTreeMap::new(),
        };
        settings.normalize();
        settings
    }

    /// 当前保留映射的设备，用于在设置页展示和清理。
    pub fn remembered_devices(&self) -> BTreeMap<String, String> {
        self.controller_state.remembered_devices()
    }

    /// 合并重复的手柄路径，按当前型号同步设备目录并调整默认配置顺序，返回是否需要写回。
    pub(crate) fn normalize(&mut self) -> bool {
        let count = self.devices.len();
        self.devices
            .retain(|id, _| padnorm_gamepad::models::find(id).is_some());
        let mut rewritten = count != self.devices.len();
        #[cfg(padnorm_desktop)]
        if self.controller_state.merge_duplicate_paths() {
            rewritten = true;
        }
        for device in padnorm_gamepad::models::DEVICES {
            if let std::collections::btree_map::Entry::Vacant(entry) =
                self.devices.entry(device.id.into())
            {
                entry.insert(DeviceProfiles::default());
                rewritten = true;
            }
        }
        for catalog in self.devices.values_mut() {
            rewritten |= catalog.pin_default();
        }
        rewritten
    }

    /// 只修复可解析的 YAML：保留有效字段，忽略未知字段，损坏部分使用默认值。
    pub(crate) fn repair(content: &str) -> io::Result<Self> {
        use serde_json::Value;
        let value: BTreeMap<String, Value> = serde_saphyr::from_str(content)
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
        let mut settings = Self::defaults();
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
        field!(value, settings, restore_mapping);
        if let Some(state) = value.get("controller_state").and_then(Value::as_object) {
            field!(state, settings.controller_state, mapped);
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
                if !settings.devices.contains_key(name) {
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
                    DeviceProfiles::valid_name(name) && names.insert(DeviceProfiles::name_key(name))
                });
                if !DeviceProfiles::valid_name(&catalog.active) {
                    catalog.activate_default();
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

    pub(crate) fn validate(&mut self) -> io::Result<()> {
        self.repositories.validate()?;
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
            catalog.validate(device)?;
        }
        Ok(())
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
