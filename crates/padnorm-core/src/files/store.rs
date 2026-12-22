//! 启动时加载并修复 YAML；日常读取以内存设置为权威，文件变更事件经 reload_at 以磁盘为准
//! 热加载（损坏用最后好版本修复），保存时原子覆盖磁盘。

use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::io;
use std::path::Path;
use std::path::PathBuf;

use fs_kit::read_if_present;
use fs_kit::read_text;
use fs_kit::repair_file;
use fs_kit::save_config;
use padnorm_message::message;

use crate::integrations::errors::error_at;
use crate::settings::ControllerState;
use crate::settings::DeviceProfiles;
use crate::settings::PreferenceChanges;
use crate::settings::Settings;
use crate::settings::merge_checked;

static SETTINGS: std::sync::Mutex<BTreeMap<PathBuf, Settings>> =
    std::sync::Mutex::new(BTreeMap::new());
// 读改写与写盘整条链由此锁串行；内存映射锁只保护短暂读写，
// 读设置的线程不再排在序列化与 fsync 后面。
pub(super) static SETTINGS_WRITE: std::sync::Mutex<()> = std::sync::Mutex::new(());

impl Settings {
    pub fn path_in(directory: &Path) -> PathBuf {
        directory.join("settings.yaml")
    }

    pub(crate) fn path() -> io::Result<PathBuf> {
        Ok(Self::path_in(&directory()?))
    }

    /// 从 EXE 同级 config 加载并补齐设备索引。
    pub fn load() -> io::Result<Self> {
        Self::load_at(&Self::path()?)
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
        Self::cache_at(path, Self::read_disk(path, None)?)
    }

    /// 日常读取只走已应用的内存设置，不读盘；外部编辑由监视事件经 reload_at 热加载进内存。
    pub fn current_at(path: &Path) -> io::Result<Self> {
        if let Some(settings) = Self::cached_at(path)? {
            return Ok(settings);
        }
        let _write = SETTINGS_WRITE
            .lock()
            .map_err(|error| io::Error::other(error.to_string()))?;
        // 等待写锁期间可能已被其他线程加载；磁盘修复不持有内存锁，读线程不被 fsync 阻塞。
        if let Some(settings) = Self::cached_at(path)? {
            return Ok(settings);
        }
        Self::cache_at(path, Self::read_disk(path, None)?)
    }

    /// 文件变更通知触发的热加载：完整解析校验并经 normalize 补齐后以磁盘为准替换内存，
    /// 保持内存与磁盘单一权威。区分读到损坏内容
    /// 与读取失败：前者用最后好版本条件恢复，后者（临时访问拒绝/共享冲突）不覆盖磁盘；
    /// 尚无好版本时尝试抢救磁盘字段。日常读取仍走 current_at 内存。
    pub fn reload_at(path: &Path) -> io::Result<Self> {
        let _write = SETTINGS_WRITE
            .lock()
            .map_err(|error| io::Error::other(error.to_string()))?;
        let cached = Self::cached_at(path)?;
        Self::cache_at(path, Self::read_disk(path, cached)?)
    }

    fn cached_at(path: &Path) -> io::Result<Option<Self>> {
        Ok(SETTINGS
            .lock()
            .map_err(|error| io::Error::other(error.to_string()))?
            .get(path)
            .cloned())
    }

    fn cache_at(path: &Path, settings: Self) -> io::Result<Self> {
        SETTINGS
            .lock()
            .map_err(|error| io::Error::other(error.to_string()))?
            .insert(path.to_owned(), settings.clone());
        // 与设置提交共用写锁，按实际生效顺序通知插件。
        #[cfg(padnorm_desktop)]
        if Self::path().is_ok_and(|runtime| runtime == path) {
            crate::settings::set_language(settings.language);
        }
        Ok(settings)
    }

    /// 合法磁盘内容优先；缺失或损坏时保留最后好版本，无缓存则抢救或首次初始化。
    fn decode(original: Option<&str>, cached: Option<Self>) -> io::Result<(Self, bool)> {
        let (mut settings, repaired) = match original {
            Some(content) => match Self::parse(content) {
                Ok(settings) => (settings, false),
                Err(_) => (cached.map_or_else(|| Self::repair(content), Ok)?, true),
            },
            None => (cached.unwrap_or_else(Self::defaults), true),
        };
        let repaired = settings.normalize() || repaired;
        Ok((settings, repaired))
    }

    fn read_disk(path: &Path, cached: Option<Self>) -> io::Result<Self> {
        let original = read_if_present(path)?;
        let original = original.as_deref();
        let (mut settings, repaired) =
            Self::decode(original, cached).map_err(|error| error_at(path, error))?;
        if repaired {
            settings.validate()?;
            let updated = serde_saphyr::to_string(&settings).map_err(io::Error::other)?;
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
        Self::write_at(path, false, update)
    }

    pub(super) fn write_at(
        path: &Path,
        repair: bool,
        update: impl FnOnce(&mut Self) -> io::Result<()>,
    ) -> io::Result<Self> {
        let _write = SETTINGS_WRITE
            .lock()
            .map_err(|error| io::Error::other(error.to_string()))?;
        let cached = Self::cached_at(path)?;
        let (settings, _) = save_config(
            path,
            |text| {
                let (mut settings, repaired) = Self::decode(text, cached)?;
                update(&mut settings)?;
                Ok((settings, repaired || repair))
            },
            Self::validate,
            |settings| serde_saphyr::to_string(settings).map_err(io::Error::other),
        )?;
        Self::cache_at(path, settings)
    }

    /// 在同一份磁盘快照上应用标量改动、按 URL 合并仓库和移除明确取消的映射记录。
    /// 调用方可在写盘前检查合并后的设置。
    pub fn save_preferences_at(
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
            if let Some(restore_mapping) = changes.restore_mapping {
                settings.restore_mapping = restore_mapping;
            }
            for id in removed_mappings {
                settings.controller_state.set_mapping(id, None);
            }
            prepare(settings)
        })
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

    /// 目录发现、主动操作和回滚都在设置写锁内核对激活路径并合并排序。
    pub(super) fn apply_catalog(
        &mut self,
        device: &str,
        expected: &DeviceProfiles,
        catalog: &DeviceProfiles,
    ) -> io::Result<()> {
        let conflict = || io::Error::other(message::err_mapping_external_change());
        let current = self
            .devices
            .get_mut(device)
            .filter(|current| current.active == expected.active)
            .ok_or_else(conflict)?;
        current.profiles = merge_checked(&expected.profiles, &catalog.profiles, &current.profiles)
            .ok_or_else(conflict)?
            .clone();
        current.active.clone_from(&catalog.active);
        Ok(())
    }

    pub(super) fn save_device_profiles_at(
        path: &Path,
        device: &str,
        expected: &DeviceProfiles,
        catalog: &DeviceProfiles,
    ) -> io::Result<()> {
        Self::update_at(path, |settings| {
            settings.apply_catalog(device, expected, catalog)
        })
        .map(drop)
    }
}

/// 所有运行配置相对于实际 EXE 定位，不依赖当前工作目录。
pub fn directory() -> io::Result<PathBuf> {
    let executable = std::env::current_exe()?;
    let parent = executable
        .parent()
        .ok_or_else(|| io::Error::other(message::err_settings_exe_directory()))?;
    Ok(parent.join("config"))
}

#[cfg(test)]
#[path = "../../tests/src/files/store_test.rs"]
mod tests;
