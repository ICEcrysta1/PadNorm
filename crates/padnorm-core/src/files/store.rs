//! 启动时加载并修复 YAML；日常读取以内存设置为权威，文件变更事件经 reload_at 以磁盘为准
//! 热加载（损坏用最后好版本修复），保存时原子覆盖磁盘。

use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::io;
use std::path::Path;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::MutexGuard;

use fs_kit::ConfigFile;
use fs_kit::read_text;
use padnorm_message::message;

use crate::integrations::errors::error_at;
use crate::settings::ControllerState;
use crate::settings::DeviceProfiles;
use crate::settings::PreferenceChanges;
use crate::settings::Settings;
use crate::settings::merge_checked;

static SETTINGS: Mutex<BTreeMap<PathBuf, Settings>> = Mutex::new(BTreeMap::new());

/// 串行提交磁盘和缓存。插件操作可能等待设备写入接管记录，持锁时不能等待插件。
pub(super) fn lock_settings() -> io::Result<MutexGuard<'static, ()>> {
    static SETTINGS_WRITE: Mutex<()> = Mutex::new(());
    SETTINGS_WRITE
        .lock()
        .map_err(|error| io::Error::other(error.to_string()))
}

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
        let _write = lock_settings()?;
        Self::cache_at(path, Self::read_disk(path, None)?)
    }

    /// 日常读取只走已应用的内存设置，不读盘；外部编辑由监视事件经 reload_at 热加载进内存。
    pub fn current_at(path: &Path) -> io::Result<Self> {
        if let Some(settings) = Self::cached_at(path)? {
            return Ok(settings);
        }
        let _write = lock_settings()?;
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
        let _write = lock_settings()?;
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

    /// 缺失或损坏时优先沿用同路径的有效设置。
    fn decode(file: &ConfigFile<'_>, cached: Option<&Self>) -> io::Result<(Self, bool)> {
        if file.bytes().is_none() {
            return Ok((cached.cloned().unwrap_or_else(Self::defaults), true));
        }
        let (mut settings, repaired) = file.parse_or_repair(Self::parse, |content| {
            let content = content?;
            cached.cloned().map_or_else(|| Self::repair(content), Ok)
        })?;
        let normalized = settings.normalize();
        if normalized && !repaired {
            file.backup()?;
        }
        Ok((settings, repaired || normalized))
    }

    fn persist(&self, file: &ConfigFile<'_>) -> io::Result<Self> {
        let content = serde_saphyr::to_string(self).map_err(io::Error::other)?;
        file.write(&content, Self::parse)
    }

    fn read_disk(path: &Path, cached: Option<Self>) -> io::Result<Self> {
        ConfigFile::read(path)?
            .load_with(|file| {
                let (settings, repaired) = Self::decode(file, cached.as_ref())?;
                if repaired {
                    settings.persist(file)
                } else {
                    Ok(settings)
                }
            })
            .map_err(|error| error_at(path, error))
    }

    /// 只在条件写入成功后刷新内存缓存。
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
        let _write = lock_settings()?;
        let cached = Self::cached_at(path)?;
        let file = ConfigFile::read(path)?;
        let (mut settings, repaired) = Self::decode(&file, cached.as_ref())?;
        if repair && !repaired {
            file.backup()?;
        }
        update(&mut settings)?;
        Self::cache_at(path, settings.persist(&file)?)
    }

    /// 在同一份磁盘快照上应用标量改动、按 URL 合并仓库和移除明确取消的映射记录。
    /// 在写锁外检查合并结果，期间磁盘变化时重新合并并检查一次。
    pub fn save_preferences_at(
        path: &Path,
        base: &crate::plugins::repository::Sources,
        repositories: &crate::plugins::repository::Sources,
        changes: PreferenceChanges,
        removed_mappings: &BTreeSet<String>,
        mut prepare: impl FnMut(&Self) -> io::Result<()>,
    ) -> io::Result<Self> {
        ConfigFile::read(path)?.load_with(|file| {
            let (mut settings, _) = Self::decode(file, Self::cached_at(path)?.as_ref())?;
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
            prepare(&settings)?;
            let _write = lock_settings()?;
            Self::cache_at(path, settings.persist(file)?)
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
