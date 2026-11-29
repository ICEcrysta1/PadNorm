//! 启动时加载并修复 YAML；日常读取以内存设置为权威，文件变更事件经 reload_at 以磁盘为准
//! 热加载（损坏用最后好版本修复），保存时原子覆盖磁盘。

use crate::i18n::display::error_at;
use crate::i18n::message;
pub(crate) mod catalog;
pub(crate) mod export;
pub(crate) mod file;
pub(crate) mod import;
pub(crate) mod profile;

use file::read_if_present;
use file::read_text;
use file::repair_file;
use file::save_config;
use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::error::Error;
use std::io;
use std::path::Path;
use std::path::PathBuf;

use serde::Deserialize;
use serde::Serialize;

static SETTINGS: std::sync::Mutex<BTreeMap<PathBuf, Settings>> =
    std::sync::Mutex::new(BTreeMap::new());
// 读改写与写盘整条链由此锁串行；内存映射锁只保护短暂读写，
// 读设置的线程不再排在序列化与 fsync 后面。
static SETTINGS_WRITE: std::sync::Mutex<()> = std::sync::Mutex::new(());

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

pub use crate::i18n::Language;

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
    /// 从 EXE 同级 config 加载，补齐设备索引并修正过小的分区宽度。
    pub fn load() -> Result<Self, Box<dyn Error>> {
        Ok(Self::load_at(&directory()?.join("settings.yaml"))?)
    }

    /// 提交前检查和监护进程直接读取当前磁盘值，保留缓存和文件原样。
    pub(crate) fn read_existing_at(path: &Path) -> io::Result<Self> {
        let mut settings = Self::parse(&read_text(path)?).map_err(|error| error_at(path, error))?;
        settings.normalize();
        Ok(settings)
    }

    pub(crate) fn load_at(path: &Path) -> io::Result<Self> {
        let _write = SETTINGS_WRITE
            .lock()
            .map_err(|error| io::Error::other(error.to_string()))?;
        let settings = Self::read_disk(path, None)?;
        SETTINGS
            .lock()
            .map_err(|error| io::Error::other(error.to_string()))?
            .insert(path.to_owned(), settings.clone());
        Ok(settings)
    }

    /// 日常读取只走已应用的内存设置，不读盘；外部编辑由监视事件经 reload_at 热加载进内存。
    pub(crate) fn current_at(path: &Path) -> io::Result<Self> {
        {
            let loaded = SETTINGS
                .lock()
                .map_err(|error| io::Error::other(error.to_string()))?;
            if let Some(settings) = loaded.get(path) {
                return Ok(settings.clone());
            }
        }
        let _write = SETTINGS_WRITE
            .lock()
            .map_err(|error| io::Error::other(error.to_string()))?;
        // 等待写锁期间可能已被其他线程加载；磁盘修复不持有内存锁，读线程不被 fsync 阻塞。
        {
            let loaded = SETTINGS
                .lock()
                .map_err(|error| io::Error::other(error.to_string()))?;
            if let Some(settings) = loaded.get(path) {
                return Ok(settings.clone());
            }
        }
        let settings = Self::read_disk(path, None)?;
        SETTINGS
            .lock()
            .map_err(|error| io::Error::other(error.to_string()))?
            .insert(path.to_owned(), settings.clone());
        Ok(settings)
    }

    /// 文件变更通知触发的热加载：完整解析校验并经 normalize 补齐后以磁盘为准替换内存，
    /// 保持内存与磁盘单一权威（窗口实时尺寸仍由 UI 管理、退出时落盘）。区分读到损坏内容
    /// 与读取失败：前者用最后好版本条件恢复，后者（临时访问拒绝/共享冲突）不覆盖磁盘；
    /// 尚无好版本时尝试抢救磁盘字段。日常读取仍走 current_at 内存。
    pub(crate) fn reload_at(path: &Path) -> io::Result<Self> {
        let _write = SETTINGS_WRITE
            .lock()
            .map_err(|error| io::Error::other(error.to_string()))?;
        let cached = SETTINGS
            .lock()
            .map_err(|error| io::Error::other(error.to_string()))?
            .get(path)
            .cloned();
        let settings = Self::read_disk(path, cached)?;
        SETTINGS
            .lock()
            .map_err(|error| io::Error::other(error.to_string()))?
            .insert(path.to_owned(), settings.clone());
        Ok(settings)
    }

    /// 内置默认配置文本（按系统显示语言选择语言），启动创建与无好版本修复共用。
    fn default_content() -> io::Result<String> {
        let language = serde_saphyr::to_string(&Language::default()).map_err(io::Error::other)?;
        Ok(format!(
            "language: {language}\n{}",
            include_str!("../../config/settings.yaml")
        ))
    }

    /// 合法磁盘内容优先；缺失或损坏时保留最后好版本，无缓存则抢救或首次初始化。
    fn decode(original: Option<&str>, cached: Option<Self>) -> io::Result<(Self, bool)> {
        if let Some(settings) = original.and_then(|content| Self::parse(content).ok()) {
            return Ok((settings, false));
        }
        let settings = match (cached, original) {
            (Some(settings), _) => settings,
            (None, Some(content)) => Self::repair(content)?,
            (None, None) => Self::parse(&Self::default_content()?)?,
        };
        Ok((settings, true))
    }

    fn read_disk(path: &Path, cached: Option<Self>) -> io::Result<Self> {
        let original = read_if_present(path)?;
        let original = original.as_deref();
        let initializing = original.is_none() && cached.is_none();
        let (mut settings, repaired) =
            Self::decode(original, cached).map_err(|error| error_at(path, error))?;
        if settings.normalize() || repaired {
            settings.validate()?;
            let updated = if initializing {
                Self::default_content()?
            } else {
                serde_saphyr::to_string(&settings).map_err(io::Error::other)?
            };
            let actual = repair_file(path, original, &updated)?;
            if actual != updated {
                settings = Self::parse(&actual)?;
                settings.normalize();
            }
        }
        Ok(settings)
    }

    /// 修正分区宽度和设备目录，返回是否需要写回。
    fn normalize(&mut self) -> bool {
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
    fn repair(content: &str) -> io::Result<Self> {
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

    /// 与 profile/plugins 同一套保存方法：读磁盘原文→合并应用修改→IfUnchanged 原子写。
    /// 以磁盘当前内容为合并基准，保留外部对其它字段的改动；IfUnchanged 守住读后写前的
    /// 并发外部修改，不静默覆盖。写成功后刷新内存缓存供 current_at 日常读取。
    pub(crate) fn update_at(
        path: &Path,
        update: impl FnOnce(&mut Self) -> io::Result<()>,
    ) -> io::Result<Self> {
        let _write = SETTINGS_WRITE
            .lock()
            .map_err(|error| io::Error::other(error.to_string()))?;
        let cached = SETTINGS
            .lock()
            .map_err(|error| io::Error::other(error.to_string()))?
            .get(path)
            .cloned();
        let (settings, _) = save_config(
            path,
            |text| {
                let (mut settings, _) = Self::decode(text, cached)?;
                settings.normalize();
                Ok(settings)
            },
            update,
            Self::validate,
            |settings| serde_saphyr::to_string(settings).map_err(io::Error::other),
        )?;
        SETTINGS
            .lock()
            .map_err(|error| io::Error::other(error.to_string()))?
            .insert(path.to_owned(), settings.clone());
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

    /// 合并内存中的设置并覆盖保存窗口布局。
    pub(crate) fn save_window_at(path: &Path, window: WindowLayout) -> io::Result<()> {
        Self::update_at(path, |settings| {
            settings.window = window;
            settings.window.clamp_widths();
            Ok(())
        })
        .map(|_| ())
    }

    /// 在同一份磁盘快照上应用标量改动、按 URL 合并仓库和移除明确取消的映射记录。
    /// 调用方在写盘前校验合并后的设置，例如校验最终语言和主题对应的配色。
    pub(crate) fn save_preferences_at(
        path: &Path,
        base: &crate::plugins::repository::Sources,
        repositories: &crate::plugins::repository::Sources,
        changes: PreferenceChanges,
        removed_mappings: &BTreeSet<String>,
        prepare: impl FnOnce(&Self) -> io::Result<()>,
    ) -> io::Result<Self> {
        Self::update_at(path, |settings| {
            settings.repositories = crate::plugins::repository::Sources::merge_three_way(
                base,
                repositories,
                &settings.repositories,
            );
            if let Some(language) = changes.language {
                settings.language = language;
            }
            if let Some(theme) = changes.theme {
                settings.theme = theme;
            }
            #[cfg(windows)]
            if settings.theme.is_some() {
                settings.clear_unavailable_theme(crate::plugins::registry()?.as_ref());
            }
            if let Some(restore_mapping) = changes.restore_mapping {
                settings.restore_mapping = restore_mapping;
            }
            for id in removed_mappings {
                settings.controller_state.mapped.remove(id);
                settings.controller_state.device_names.remove(id);
            }
            prepare(settings)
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
                return Err(io::Error::other(message::err_mapping_external_change()));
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

/// 所有运行配置相对于实际 EXE 定位，不依赖当前工作目录。
pub(crate) fn directory() -> io::Result<PathBuf> {
    let executable = std::env::current_exe()?;
    let parent = executable
        .parent()
        .ok_or_else(|| io::Error::other(message::err_settings_exe_directory()))?;
    Ok(parent.join("config"))
}

/// 只创建缺失的配置；首次写入失败时直接报告，已有内容绝不重置。
#[cfg(test)]
#[path = "../../tests/src/settings/mod_test.rs"]
mod tests;
