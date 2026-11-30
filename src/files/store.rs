//! 启动时加载并修复 YAML；日常读取以内存设置为权威，文件变更事件经 reload_at 以磁盘为准
//! 热加载（损坏用最后好版本修复），保存时原子覆盖磁盘。

use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::error::Error;
use std::io;
use std::path::Path;
use std::path::PathBuf;

use super::io::read_if_present;
use super::io::read_text;
use super::io::repair_file;
use super::io::save_config;
use crate::i18n::display::error_at;
use crate::i18n::message;
use crate::settings::ControllerState;
use crate::settings::DeviceProfiles;
use crate::settings::Language;
use crate::settings::PreferenceChanges;
use crate::settings::Settings;
use crate::settings::WindowLayout;

static SETTINGS: std::sync::Mutex<BTreeMap<PathBuf, Settings>> =
    std::sync::Mutex::new(BTreeMap::new());
// 读改写与写盘整条链由此锁串行；内存映射锁只保护短暂读写，
// 读设置的线程不再排在序列化与 fsync 后面。
pub(super) static SETTINGS_WRITE: std::sync::Mutex<()> = std::sync::Mutex::new(());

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
}

/// 所有运行配置相对于实际 EXE 定位，不依赖当前工作目录。
pub(crate) fn directory() -> io::Result<PathBuf> {
    let executable = std::env::current_exe()?;
    let parent = executable
        .parent()
        .ok_or_else(|| io::Error::other(message::err_settings_exe_directory()))?;
    Ok(parent.join("config"))
}

#[cfg(test)]
#[path = "../../tests/src/files/store_test.rs"]
mod tests;
