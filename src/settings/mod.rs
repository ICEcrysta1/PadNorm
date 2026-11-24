//! 启动时加载并修复 YAML；日常读取以内存设置为权威，文件变更事件经 reload_at 以磁盘为准
//! 热加载（损坏用最后好版本修复），保存时原子覆盖磁盘。

pub(crate) mod catalog;
pub(crate) mod export;
pub(crate) mod file;
pub(crate) mod import;
pub(crate) mod profile;

use file::{WriteMode, create_if_missing, repair_file, save_config, save_file};
use std::{
    collections::{BTreeMap, BTreeSet},
    error::Error,
    fs, io,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

static SETTINGS: std::sync::Mutex<BTreeMap<PathBuf, Settings>> =
    std::sync::Mutex::new(BTreeMap::new());
// 读改写与写盘整条链由此锁串行；内存映射锁只保护短暂读写，
// 读设置的线程不再排在序列化与 fsync 后面。
static SETTINGS_WRITE: std::sync::Mutex<()> = std::sync::Mutex::new(());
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
                let name = self
                    .device_names
                    .get(id)
                    .cloned()
                    .unwrap_or_else(|| i18n!(settings_remembered_controller).to_owned());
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
        let _write = SETTINGS_WRITE
            .lock()
            .map_err(|error| io::Error::other(error.to_string()))?;
        let settings = Self::read_disk(path)?;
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
        let settings = Self::read_disk(path)?;
        SETTINGS
            .lock()
            .map_err(|error| io::Error::other(error.to_string()))?
            .insert(path.to_owned(), settings.clone());
        Ok(settings)
    }

    /// 文件变更通知触发的热加载：完整解析校验并经 normalize 补齐后以磁盘为准替换内存，
    /// 保持内存与磁盘单一权威（窗口实时尺寸仍由 UI 管理、退出时落盘）。区分读到损坏内容
    /// 与读取失败：前者用最后好版本条件恢复，后者（临时访问拒绝/共享冲突）不覆盖磁盘；
    /// 启动尚无好版本则退回磁盘修复/默认。日常读取仍走 current_at 内存。
    pub(crate) fn reload_at(path: &Path) -> io::Result<Self> {
        let _write = SETTINGS_WRITE
            .lock()
            .map_err(|error| io::Error::other(error.to_string()))?;
        let cached = SETTINGS
            .lock()
            .map_err(|error| io::Error::other(error.to_string()))?
            .get(path)
            .cloned();
        // 缺失视为待重建；其它读取失败不得触发覆盖恢复，保留内存权威。
        let text = match fs::read_to_string(path) {
            Ok(text) => Some(text),
            Err(error) if error.kind() == io::ErrorKind::NotFound => None,
            Err(error) => return cached.ok_or(error),
        };
        if let Some(original) = text.as_deref()
            && let Ok(mut settings) = Self::parse(original)
        {
            settings.normalize(path, original, false)?;
            SETTINGS
                .lock()
                .map_err(|error| io::Error::other(error.to_string()))?
                .insert(path.to_owned(), settings.clone());
            return Ok(settings);
        }
        // 读到损坏内容或缺失：用最后好版本经 repair_file 修复（并发修改采纳、I/O 故障报错）。
        if let Some(good) = cached {
            let content = serde_saphyr::to_string(&good).map_err(io::Error::other)?;
            repair_file(path, text.as_deref(), &content)?;
            return Ok(good);
        }
        // 启动尚无好版本：read_disk 修复可解析部分或创建默认；仍不可解析则用校验过的默认修复。
        let settings = match Self::read_disk(path) {
            Ok(settings) => settings,
            Err(_) => {
                let defaults = Self::default_content()?;
                let settings = Self::parse(&defaults)?;
                save_file(path, &defaults, WriteMode::Overwrite)?;
                settings
            }
        };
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

    /// 严格解析失败则松散抢救可识别字段（启动与保存共用），返回是否经过抢救。
    fn parse_or_repair(content: &str) -> io::Result<(Self, bool)> {
        match Self::parse(content) {
            Ok(settings) => Ok((settings, false)),
            Err(_) => Ok((Self::repair(content)?, true)),
        }
    }

    fn read_disk(path: &Path) -> io::Result<Self> {
        let content = match fs::read_to_string(path) {
            Ok(content) => content,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                create_if_missing(path, &Self::default_content()?)?;
                fs::read_to_string(path)?
            }
            Err(error) => return Err(error),
        };
        let (mut settings, repaired) = Self::parse_or_repair(&content).map_err(|error| {
            io::Error::new(error.kind(), format!("{}：{error}", path.display()))
        })?;
        settings.normalize(path, &content, repaired)?;
        Ok(settings)
    }

    /// 启动与热加载共用的完整性规则：修正过小的分区宽度、补齐缺失设备条目，
    /// 有改动（含修复标志）则校验后以原始内容作 IfUnchanged 条件落盘，
    /// 避免覆盖读取之后并发提交的外部修改（落盘失败不阻断内存采纳，下一轮事件再补齐）。
    fn normalize(&mut self, path: &Path, original: &str, force: bool) -> io::Result<()> {
        let mut rewritten = force || self.window.clamp_widths();
        for device in crate::mapping::gamepad::device::models::DEVICES {
            if let std::collections::btree_map::Entry::Vacant(entry) =
                self.devices.entry(device.id.into())
            {
                entry.insert(DeviceProfiles::default());
                rewritten = true;
            }
        }
        if rewritten {
            self.validate()?;
            let updated = serde_saphyr::to_string(self).map_err(io::Error::other)?;
            if let Err(error) = save_file(path, &updated, WriteMode::IfUnchanged(original)) {
                // 内容已被外部并发修改则放弃本次规范化（下一轮事件再补齐）；
                // 内容未变却是权限/磁盘等真实 I/O 故障须报错，避免内存补齐而磁盘未写仍静默成功。
                if fs::read_to_string(path)
                    .map(|current| current == original)
                    .unwrap_or(true)
                {
                    return Err(error);
                }
            }
        }
        Ok(())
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
        // 唯一保存流程 save_config：读盘→解析抢救（彻底乱码退缓存/默认）→修改→校验→
        // IfUnchanged 原子写。合并基准取磁盘当前内容，保留外部改动。
        let (settings, _) = save_config(
            path,
            |text| match text {
                Some(text) => Self::parse_or_repair(text)
                    .map(|(settings, _)| settings)
                    .or_else(|_| match cached.clone() {
                        Some(settings) => Ok(settings),
                        None => Self::parse(&Self::default_content()?),
                    }),
                None => Self::parse(&Self::default_content()?),
            },
            update,
            |settings| settings.validate(),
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
                    i18n!(err_settings_finite_width, name = name),
                ));
            }
        }
        if !self.window.height.is_finite() || self.window.height <= 0.0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                i18n!(err_settings_positive_height),
            ));
        }
        if self.devices.is_empty() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                i18n!(err_settings_empty_devices),
            ));
        }
        let mut device_names = BTreeSet::new();
        for (device, catalog) in &self.devices {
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

    /// 合并最新设置，只移除草稿明确删除的映射记录，保留后台刚记住的设备及隐藏清理信息。
    /// 仓库在 update_at 读得的磁盘基准上按 base 三方合并（与 profile 保存同一流程：
    /// 一次读盘→锁内合并→IfUnchanged 落盘），保留外部对其它仓库的改动。
    pub(crate) fn save_preferences_at(
        path: &Path,
        base: &crate::plugins::repository::Sources,
        repositories: &crate::plugins::repository::Sources,
        language: Language,
        theme: Option<padnorm_plugin_api::ControlId>,
        restore_mapping: bool,
        removed_mappings: &BTreeSet<String>,
    ) -> io::Result<Self> {
        Self::update_at(path, |settings| {
            settings.repositories = crate::plugins::repository::Sources::merge_three_way(
                base,
                repositories,
                &settings.repositories,
            );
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
#[cfg(test)]
#[path = "../../tests/src/settings/mod_test.rs"]
mod tests;
