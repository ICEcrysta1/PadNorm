//! 发现插件和配置条目，按型号管理映射快照、跨文件冲突与回滚。

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::Path;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::MutexGuard;
use std::sync::PoisonError;

use fs_kit::WriteMode;
use fs_kit::read_if_present;
use fs_kit::read_or_create_text;
use fs_kit::read_text;
use fs_kit::repair_file;
use fs_kit::save_config;
use fs_kit::save_file;
use padnorm_gamepad::models::DeviceDefinition;
use padnorm_message::message;

use super::store::SETTINGS_WRITE;
use crate::integrations::errors::error_at;
use crate::settings::DeviceProfiles;
use crate::settings::Settings;
use crate::settings::is_default_profile;
use crate::settings::profile::Profile;
use crate::settings::profile_stem;

/// 避免监视器把创建、重命名或回滚的中间文件写入排序。先锁目录，再锁设置。
pub(super) fn lock_catalog() -> MutexGuard<'static, ()> {
    static CATALOG: Mutex<()> = Mutex::new(());
    CATALOG.lock().unwrap_or_else(PoisonError::into_inner)
}

/// 插件和映射只发现直属条目。目录缺失视为空，其余读取错误交给监视器重试。
pub(crate) fn discover(
    directory: &Path,
    folder: &str,
    include: impl Fn(fs::FileType) -> bool,
) -> io::Result<Vec<PathBuf>> {
    let root = fs_kit::checked_target(Some(directory), Path::new(folder))?;
    let entries = match fs::read_dir(root) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    let mut paths = Vec::new();
    for entry in entries {
        let entry = entry?;
        if include(entry.file_type()?) {
            paths.push(entry.path());
        }
    }
    paths.sort_unstable();
    Ok(paths)
}

impl Settings {
    /// 只枚举文件名，未激活的映射在用户选中时才解析。
    pub(super) fn active_profile(
        &self,
        directory: &Path,
        device: &str,
    ) -> io::Result<(DeviceProfiles, PathBuf)> {
        let order = self.devices.get(device).ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                message::err_settings_missing_device(&device),
            )
        })?;
        let mut files = BTreeMap::new();
        for path in discover(directory, device, |kind| kind.is_file())? {
            if let Some(name) = path.file_name().and_then(|name| name.to_str())
                && DeviceProfiles::valid_name(name)
            {
                let key = name.to_lowercase();
                if name == order.active {
                    files.insert(key, name.to_owned());
                } else {
                    files.entry(key).or_insert_with(|| name.to_owned());
                }
            }
        }
        let mut profiles: Vec<_> = order
            .profiles
            .iter()
            .filter_map(|name| files.remove(&name.to_lowercase()))
            .collect();
        profiles.extend(files.into_values());
        let mut catalog = DeviceProfiles {
            profiles,
            active: order.active.clone(),
        };
        catalog.pin_default();
        if let Some(name) = catalog.profiles.iter().find(|name| {
            (padnorm_platform::filesystem::case_insensitive() || is_default_profile(&order.active))
                && name.eq_ignore_ascii_case(&order.active)
        }) {
            catalog.active.clone_from(name);
        }
        let path =
            fs_kit::checked_target(Some(&directory.join(device)), Path::new(&catalog.active))?;
        Ok((catalog, path))
    }
}

pub(super) fn load_active(
    directory: &Path,
    settings: &Settings,
    device: &'static DeviceDefinition,
) -> io::Result<Snapshot> {
    let (mut catalog, path) = settings.active_profile(directory, device.id)?;
    if !catalog.profiles.iter().any(|name| is_default_profile(name)) {
        let name = if is_default_profile(&catalog.active) {
            catalog.active.clone()
        } else {
            DeviceProfiles::default().active
        };
        let default = fs_kit::checked_target(Some(&directory.join(device.id)), Path::new(&name))?;
        read_or_create_text(&default, || Profile::default().to_yaml())?;
        catalog.profiles.insert(0, name);
    }
    load_profile(device, catalog, path)
}

/// 启动时补齐默认配置，仅在指定文件缺失时切换到默认项。
pub(super) fn load_startup(
    directory: &Path,
    settings: &mut Settings,
    device: &'static DeviceDefinition,
) -> io::Result<Snapshot> {
    let error = match load_active(directory, settings, device) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => error,
        result => return result,
    };
    let (mut catalog, missing) = settings.active_profile(directory, device.id)?;
    if is_default_profile(&catalog.active) {
        return Err(error);
    }
    catalog.activate_default();
    let path =
        fs_kit::checked_target(Some(&directory.join(device.id)), Path::new(&catalog.active))?;
    let snapshot = load_profile(device, catalog, path)?;
    *settings = Settings::write_at(&Settings::path_in(directory), true, |latest| {
        if missing.try_exists()? {
            return Err(io::Error::other(message::err_mapping_external_change()));
        }
        latest.apply_catalog(device.id, &settings.devices[device.id], &snapshot.catalog)
    })?;
    Ok(snapshot)
}

fn load_profile(
    device: &'static DeviceDefinition,
    catalog: DeviceProfiles,
    path: PathBuf,
) -> io::Result<Snapshot> {
    let text = read_text(&path)?;
    // 启动时只抢救可识别的内容，无法解析时保留原文件。
    let (text, profile) =
        parse_or_repair_profile(&path, text, |text| Profile::repair(text)?.to_yaml())?;
    Ok(Snapshot {
        device,
        catalog,
        path,
        profile_text: text,
        profile,
    })
}

fn read_at(path: &Path) -> io::Result<(String, Profile)> {
    let text = read_text(path)?;
    let profile = parse_at(path, &text)?;
    Ok((text, profile))
}

/// 运行中只允许同一路径暂用内存原文，其他读取失败仍上报。
pub(super) fn active_text(path: &Path, previous: Option<&Snapshot>) -> io::Result<String> {
    match read_text(path) {
        Err(error)
            if error.kind() == io::ErrorKind::NotFound
                && let Some(previous) = previous.filter(|previous| previous.path == path) =>
        {
            Ok(previous.profile_text.clone())
        }
        result => result,
    }
}

fn parse_at(path: &Path, text: &str) -> io::Result<Profile> {
    Profile::parse(text).map_err(|error| error_at(path, error))
}

/// 条件写入遇到并发修改时，按新内容重新判断一次。持续冲突交给目录监视器，避免阻塞其他型号。
pub(super) fn parse_or_repair_profile(
    path: &Path,
    mut text: String,
    repair: impl Fn(&str) -> io::Result<String>,
) -> io::Result<(String, Profile)> {
    for _ in 0..2 {
        if let Ok(profile) = Profile::parse(&text) {
            return Ok((text, profile));
        }
        let replacement = repair(&text).map_err(|error| error_at(path, error))?;
        text =
            repair_file(path, Some(&text), &replacement).map_err(|error| error_at(path, error))?;
        if text == replacement {
            break;
        }
    }
    let profile = parse_at(path, &text)?;
    Ok((text, profile))
}

/// 单个型号的编辑基线，包含目录索引、激活配置及其原文。
#[derive(Clone, Debug)]
pub struct Snapshot {
    pub device: &'static DeviceDefinition,
    pub catalog: DeviceProfiles,
    pub path: PathBuf,
    pub profile: Profile,
    pub(super) profile_text: String,
}

impl Snapshot {
    /// 编辑入口使用已应用设置，只读取现有映射文件，不将损坏的映射重建为默认值。
    pub fn read(directory: &Path, device: &'static DeviceDefinition) -> io::Result<Self> {
        let settings = Settings::current_at(&Settings::path_in(directory))?;
        let (catalog, path) = settings.active_profile(directory, device.id)?;
        let (profile_text, profile) = read_at(&path)?;
        Ok(Self {
            device,
            catalog,
            path,
            profile,
            profile_text,
        })
    }

    /// 操作期间错过监视快照时，按相同的缺失处理规则补读。
    pub fn refresh(&self, directory: &Path) -> io::Result<Self> {
        let settings = Settings::current_at(&Settings::path_in(directory))?;
        let (catalog, path) = settings.active_profile(directory, self.device.id)?;
        self.with_catalog(catalog, path, None)
    }

    fn with_catalog(
        &self,
        catalog: DeviceProfiles,
        path: PathBuf,
        created: Option<(&str, Profile)>,
    ) -> io::Result<Self> {
        let profile_text = active_text(&path, Some(self))?;
        let profile = match created {
            Some((content, profile)) if content == profile_text => profile,
            _ if profile_text == self.profile_text => self.profile.clone(),
            _ => parse_at(&path, &profile_text)?,
        };
        Ok(Self {
            device: self.device,
            catalog,
            path,
            profile,
            profile_text,
        })
    }

    /// 将草稿与磁盘内容三方合并，草稿改过的字段优先。
    /// 磁盘内容损坏时先抢救并备份原文，无法解析或文件缺失时用编辑基线参与合并。
    pub fn save(&self, directory: &Path, edited: &Profile) -> io::Result<Self> {
        // 检查并提交期间串行化应用内的设置写入，外部变更以当前磁盘索引为准。
        let _write = SETTINGS_WRITE
            .lock()
            .map_err(|error| io::Error::other(error.to_string()))?;
        let mut catalog = self.catalog.clone();
        let path = self.path.clone();
        let device = self.device;
        let base = &self.profile;
        let (profile, profile_text) = save_config(
            &path,
            |text| {
                let (profile, repaired) = match text {
                    Some(text) => match Profile::parse(text) {
                        Ok(profile) => (profile, false),
                        Err(_) => (Profile::repair(text).unwrap_or_else(|_| base.clone()), true),
                    },
                    None => (base.clone(), false),
                };
                Ok((Profile::merge_three_way(base, edited, &profile), repaired))
            },
            |profile| profile.validate(),
            |profile| {
                let content = profile.to_yaml()?;
                let settings = Settings::read_existing_at(&Settings::path_in(directory))?;
                // 文件增删和排序不改变草稿归属，只有激活路径变化才拒绝保存。
                let (current, active) = settings.active_profile(directory, device.id)?;
                if active != path {
                    return Err(io::Error::other(message::err_mapping_external_change()));
                }
                catalog = current;
                if !catalog.profiles.contains(&catalog.active) {
                    catalog.profiles.push(catalog.active.clone());
                    catalog.pin_default();
                }
                Ok(content)
            },
        )?;
        Ok(Self {
            device,
            catalog,
            path,
            profile,
            profile_text,
        })
    }

    pub fn activate(&self, directory: &Path, name: &str) -> io::Result<Self> {
        let mut current = self.check_current(directory)?;
        current.catalog.index(name)?;
        current.catalog.active = name.into();
        current.publish_active(directory, None)
    }

    pub fn move_profile(&self, directory: &Path, source: &str, target: &str) -> io::Result<Self> {
        if source == target || is_default_profile(source) || is_default_profile(target) {
            return Ok(self.clone());
        }
        let _catalog = lock_catalog();
        let settings_path = Settings::path_in(directory);
        let settings = Settings::read_existing_at(&settings_path)?;
        let (mut catalog, path) = settings.active_profile(directory, self.device.id)?;
        // 增删其他文件不妨碍拖动，已有项被并发重排时才拒绝覆盖。
        let prior: BTreeMap<_, _> = self
            .catalog
            .profiles
            .iter()
            .enumerate()
            .map(|(position, name)| (name, position))
            .collect();
        if path != self.path
            || !catalog
                .profiles
                .iter()
                .filter_map(|name| prior.get(name))
                .is_sorted()
        {
            return Err(io::Error::other(message::err_mapping_external_change()));
        }
        let (from, to) = (catalog.index(source)?, catalog.index(target)?);
        let profile = catalog.profiles.remove(from);
        catalog.profiles.insert(to, profile);
        Settings::save_device_profiles_at(
            &settings_path,
            self.device.id,
            &settings.devices[self.device.id],
            &catalog,
        )?;
        Ok(Self {
            catalog,
            ..self.clone()
        })
    }

    pub fn create(&self, directory: &Path, name: &str) -> io::Result<Self> {
        let profile = Profile::default();
        self.check_current(directory)?.create_profile(
            directory,
            name,
            &profile.to_yaml()?,
            Some(profile),
        )
    }

    pub fn copy(
        &self,
        directory: &Path,
        source: &str,
        copy_name: impl FnOnce(&str) -> String,
    ) -> io::Result<Self> {
        let current = self.check_current(directory)?;
        let path = current.profile_path(directory, source)?;
        let content = current.profile_text(&path)?;
        let base = copy_name(profile_stem(source).unwrap_or(source));
        let name = current.available_profile_name(directory, &base);
        current.create_profile(directory, &name, &content, None)
    }

    /// 导入并激活所选文件的独立副本，不修改源文件。
    pub fn import(&self, directory: &Path, source: &Path) -> io::Result<Self> {
        let current = self.check_current(directory)?;
        let name = source
            .file_stem()
            .and_then(|name| name.to_str())
            .ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::InvalidInput,
                    message::err_settings_missing_filename(),
                )
            })?
            .trim();
        if name.is_empty() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                message::err_mapping_profile_name(),
            ));
        }
        let (_, profile) = read_at(source)?;
        let name = current.available_profile_name(directory, name);
        current.create_profile(directory, &name, &profile.to_yaml()?, Some(profile))
    }

    /// 导出指定的已保存配置；调用方负责确认覆盖已有文件。
    pub fn export(&self, directory: &Path, name: &str, destination: &Path) -> io::Result<()> {
        let current = self.check_current(directory)?;
        let path = current.profile_path(directory, name)?;
        let content = current.profile_text(&path)?;
        save_file(destination, &content, WriteMode::Overwrite)
    }

    pub fn rename(&self, directory: &Path, source: &str, name: &str) -> io::Result<Self> {
        let _catalog = lock_catalog();
        let mut current = self.check_current(directory)?;
        let index = current.catalog.index(source)?;
        let source_path = directory.join(self.device.id).join(source);
        if is_default_profile(source) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                message::err_mapping_rename_default(),
            ));
        }
        let name = profile_filename(name)?;
        if source == name {
            return self.refresh(directory);
        }
        let catalog = &mut current.catalog;
        catalog.profiles[index] = name.clone();
        if catalog.active == source {
            catalog.active = name.clone();
        }
        catalog.validate(self.device.id)?;
        let content = current.profile_text(&source_path)?;
        let path = directory.join(self.device.id).join(&name);
        // 大小写不敏感时，仅改变大小写仍指向同一文件。
        let case_only =
            padnorm_platform::filesystem::case_insensitive() && source.eq_ignore_ascii_case(&name);
        if case_only {
            fs::rename(&source_path, &path)?;
        } else {
            save_file(&path, &content, WriteMode::CreateNew)?;
        }
        let previous = current.expected.clone();
        let result = current.publish_active(directory, None);
        let updated = match result {
            Ok(updated) => updated,
            Err(error) => {
                let rollback = if case_only {
                    fs::rename(&path, &source_path)
                } else {
                    fs::remove_file(&path)
                };
                return crate::with_cleanup(Err(error), rollback, crate::Cleanup::ProfileRename);
            }
        };
        let removal = if case_only {
            Ok(())
        } else {
            read_text(&source_path).and_then(|latest| {
                if latest != content.as_ref() {
                    return Err(io::Error::other(message::err_mapping_external_change()));
                }
                fs::remove_file(&source_path)
            })
        };
        if let Err(error) = removal {
            let rollback = Settings::save_device_profiles_at(
                &Settings::path_in(directory),
                self.device.id,
                &updated.catalog,
                &previous,
            )
            .and_then(|_| fs::remove_file(&path));
            return crate::with_cleanup(Err(error), rollback, crate::Cleanup::ProfileRename);
        }
        Ok(updated)
    }

    pub fn reset(&self, directory: &Path, name: &str) -> io::Result<Self> {
        let current = self.check_current(directory)?;
        let path = current.profile_path(directory, name)?;
        let content = current.profile_text(&path)?;
        save_file(
            &path,
            &Profile::default().to_yaml()?,
            WriteMode::IfUnchanged(&content),
        )?;
        self.refresh(directory)
    }

    pub fn delete(&self, directory: &Path, name: &str) -> io::Result<Self> {
        let _catalog = lock_catalog();
        let mut current = self.check_current(directory)?;
        let catalog = &mut current.catalog;
        let index = catalog.index(name)?;
        if is_default_profile(name) || catalog.profiles.len() == 1 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                message::err_mapping_delete_default(),
            ));
        }
        catalog.profiles.remove(index);
        if catalog.active == name {
            // 读取索引时已将存在的默认配置排到首位。
            catalog.active = catalog.profiles[0].clone();
        }
        // 先验证并发布仍然有效的激活项，再删除文件，热加载不会读取到已删除的激活文件。
        let previous = current.expected.clone();
        let updated = current.publish_active(directory, None)?;
        if let Err(error) = fs::remove_file(directory.join(self.device.id).join(name)) {
            let rollback = Settings::save_device_profiles_at(
                &Settings::path_in(directory),
                self.device.id,
                &updated.catalog,
                &previous,
            );
            return crate::with_cleanup(Err(error), rollback, crate::Cleanup::ProfileDelete);
        }
        Ok(updated)
    }

    /// 以最新目录执行操作。激活文件移走后仍允许切换到其他有效配置。
    fn check_current(&self, directory: &Path) -> io::Result<Baseline<'_>> {
        let settings = Settings::read_existing_at(&Settings::path_in(directory))?;
        let (catalog, path) = settings.active_profile(directory, self.device.id)?;
        if path != self.path
            || read_if_present(&path)?.is_some_and(|text| text != self.profile_text)
        {
            return Err(io::Error::other(message::err_mapping_external_change()));
        }
        Ok(Baseline {
            snapshot: self,
            expected: settings.devices[self.device.id].clone(),
            catalog,
        })
    }
}

impl DeviceProfiles {
    fn index(&self, name: &str) -> io::Result<usize> {
        self.profiles
            .iter()
            .position(|profile| profile == name)
            .ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::InvalidInput,
                    message::err_mapping_registered(),
                )
            })
    }
}

/// 目录操作的已检查基线；提交激活项时才解析目标文件。
struct Baseline<'a> {
    snapshot: &'a Snapshot,
    expected: DeviceProfiles,
    catalog: DeviceProfiles,
}

impl<'a> Baseline<'a> {
    /// 激活配置原文已核对；其他配置单独读取并校验。
    fn profile_text(&self, path: &Path) -> io::Result<Cow<'a, str>> {
        if path == self.snapshot.path {
            return Ok(Cow::Borrowed(&self.snapshot.profile_text));
        }
        read_at(path).map(|(text, _)| Cow::Owned(text))
    }

    fn available_profile_name(&self, directory: &Path, base: &str) -> String {
        let mut name = format!("{base}.yaml");
        let mut number = 2;
        while self
            .catalog
            .profiles
            .iter()
            .any(|item| item.eq_ignore_ascii_case(&name))
            || directory.join(self.snapshot.device.id).join(&name).exists()
        {
            name = format!("{base} ({number}).yaml");
            number += 1;
        }
        name
    }

    fn create_profile(
        mut self,
        directory: &Path,
        name: &str,
        content: &str,
        activate: Option<Profile>,
    ) -> io::Result<Snapshot> {
        let _catalog = lock_catalog();
        let name = profile_filename(name)?;
        let device = self.snapshot.device;
        let path = directory.join(device.id).join(&name);
        if activate.is_some() {
            self.catalog.active = name.clone();
        }
        self.catalog.profiles.push(name);
        // 复用目录索引的路径和重名校验，验证通过后才允许创建文件。
        self.catalog.validate(device.id)?;
        save_file(&path, content, WriteMode::CreateNew)?;
        let result = self.publish_active(directory, activate.map(|profile| (content, profile)));
        if let Err(error) = result {
            // 仅回收本次新建的文件，索引发布失败时不遗留半成品。
            return crate::with_cleanup(
                Err(error),
                fs::remove_file(&path),
                crate::Cleanup::FileWrite,
            );
        }
        result
    }

    fn profile_path(&self, directory: &Path, name: &str) -> io::Result<PathBuf> {
        self.catalog.index(name)?;
        Ok(directory.join(self.snapshot.device.id).join(name))
    }

    fn publish_active(
        mut self,
        directory: &Path,
        created: Option<(&str, Profile)>,
    ) -> io::Result<Snapshot> {
        let device = self.snapshot.device;
        // 原目录可以没有默认项，新建或重命名补回它时，写盘顺序应与加载时一致。
        self.catalog.pin_default();
        let path = directory.join(device.id).join(&self.catalog.active);
        let updated = self.snapshot.with_catalog(self.catalog, path, created)?;
        Settings::save_device_profiles_at(
            &Settings::path_in(directory),
            device.id,
            &self.expected,
            &updated.catalog,
        )?;
        Ok(updated)
    }
}

fn profile_filename(name: &str) -> io::Result<String> {
    let name = name.trim();
    if name.is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            message::err_mapping_profile_name(),
        ));
    }
    Ok(if profile_stem(name).is_some() {
        name.to_owned()
    } else {
        format!("{name}.yaml")
    })
}

#[cfg(test)]
#[path = "../../tests/src/files/catalog_test.rs"]
mod tests;
