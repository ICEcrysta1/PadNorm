//! 发现插件和配置条目，按型号管理映射快照、跨文件冲突与回滚。

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::path::Path;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::MutexGuard;
use std::sync::PoisonError;

use fs_kit::ConfigFile;
use fs_kit::WriteMode;
use fs_kit::read_if_present;
use fs_kit::read_or_create_text;
use fs_kit::read_text;
use fs_kit::save_file;
use padnorm_gamepad::models::DeviceDefinition;
use padnorm_message::message;

use super::store::lock_settings;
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
                let key = DeviceProfiles::name_key(name);
                if name == order.active {
                    files.insert(key, name.to_owned());
                } else {
                    files.entry(key).or_insert_with(|| name.to_owned());
                }
            }
        }
        let mut active = order.active.clone();
        if (padnorm_platform::filesystem::case_insensitive() || is_default_profile(&active))
            && let Some(name) = files.get(&DeviceProfiles::name_key(&active))
        {
            active.clone_from(name);
        }
        let mut profiles: Vec<_> = order
            .profiles
            .iter()
            .filter_map(|name| files.remove(&DeviceProfiles::name_key(name)))
            .collect();
        profiles.extend(files.into_values());
        let mut catalog = DeviceProfiles { profiles, active };
        catalog.pin_default();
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
    load_profile(device, catalog, path, ProfileLoad::Startup).map(Cow::into_owned)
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
    // 默认项尚未激活，不能因另一配置丢失就覆盖无法修复的默认项。
    let snapshot = load_profile(device, catalog, path, ProfileLoad::Target)?.into_owned();
    *settings = Settings::write_at(&Settings::path_in(directory), true, |latest| {
        if missing.try_exists()? {
            return Err(io::Error::other(message::err_mapping_external_change()));
        }
        latest.apply_catalog(device.id, &settings.devices[device.id], &snapshot.catalog)
    })?;
    Ok(snapshot)
}

#[derive(Clone, Copy)]
pub(super) enum ProfileLoad<'a> {
    Startup,
    Target,
    Reload(&'a Snapshot),
}

/// 所有激活项从这里加载。只有同一路径可以沿用内存快照。
pub(super) fn load_profile<'a>(
    device: &'static DeviceDefinition,
    catalog: DeviceProfiles,
    path: PathBuf,
    load: ProfileLoad<'a>,
) -> io::Result<Cow<'a, Snapshot>> {
    let (load, previous) = match load {
        ProfileLoad::Reload(current) if current.path == path => (load, Some(current)),
        ProfileLoad::Startup => (load, None),
        _ => (ProfileLoad::Target, None),
    };
    ConfigFile::read(&path)?
        .load_with(|file| {
            if let Some(current) = previous
                && current.catalog == catalog
                && current.matches_file(file)
            {
                return Ok(Cow::Borrowed(current));
            }
            let (mut profile, repaired) = decode_profile(file, load)?;
            let profile_text = if repaired {
                let replacement = match previous {
                    Some(current) if current.profile == profile => current.profile_text.clone(),
                    _ => profile.to_yaml()?,
                };
                profile = file.write(&replacement, Profile::parse)?;
                if let Some(current) = previous.filter(|current| {
                    current.catalog == catalog && current.profile_text == replacement
                }) {
                    return Ok(Cow::Borrowed(current));
                }
                replacement
            } else if let Some(current) = previous
                && file.bytes().is_none()
            {
                current.profile_text.clone()
            } else {
                file.text()?.to_owned()
            };
            Ok(Cow::Owned(Snapshot {
                device,
                catalog: catalog.clone(),
                path: path.clone(),
                profile_text,
                profile,
            }))
        })
        .map_err(|error| error_at(&path, error))
}

/// 复制、导入和导出的源文件只读。
fn read_at(path: &Path) -> io::Result<(String, Profile)> {
    let text = read_text(path)?;
    let profile = Profile::parse(&text).map_err(|error| error_at(path, error))?;
    Ok((text, profile))
}

/// 启动时原配置无法修复才恢复出厂映射。运行中不能用默认值覆盖手选的目标文件。
fn decode_profile(file: &ConfigFile<'_>, load: ProfileLoad<'_>) -> io::Result<(Profile, bool)> {
    if let ProfileLoad::Reload(current) = load
        && current.matches_file(file)
    {
        return Ok((current.profile.clone(), false));
    }
    file.parse_or_repair(Profile::parse, |text| match load {
        ProfileLoad::Startup => Ok(text.and_then(Profile::repair).unwrap_or_default()),
        ProfileLoad::Target => Profile::repair(text?),
        ProfileLoad::Reload(current) => {
            let text = text?;
            if text.trim().is_empty() {
                return Ok(current.profile.clone());
            }
            Profile::repair(text).or_else(|_| Ok(current.profile.clone()))
        }
    })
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
    fn matches_file(&self, file: &ConfigFile<'_>) -> bool {
        file.bytes()
            .is_none_or(|bytes| bytes == self.profile_text.as_bytes())
    }

    pub fn read(directory: &Path, device: &'static DeviceDefinition) -> io::Result<Self> {
        let settings = Settings::current_at(&Settings::path_in(directory))?;
        let (catalog, path) = settings.active_profile(directory, device.id)?;
        load_profile(device, catalog, path, ProfileLoad::Target).map(Cow::into_owned)
    }

    /// 操作期间错过监视快照时，按相同的缺失处理规则补读。
    pub fn refresh(&self, directory: &Path) -> io::Result<Self> {
        let settings = Settings::current_at(&Settings::path_in(directory))?;
        let (catalog, path) = settings.active_profile(directory, self.device.id)?;
        load_profile(self.device, catalog, path, ProfileLoad::Reload(self)).map(Cow::into_owned)
    }

    /// 将草稿与磁盘内容三方合并，草稿改过的字段优先。
    pub fn save(&self, directory: &Path, edited: &Profile) -> io::Result<Self> {
        // 检查并提交期间串行化应用内的设置写入，外部变更以当前磁盘索引为准。
        let _write = lock_settings()?;
        let path = self.path.clone();
        let device = self.device;
        let file = ConfigFile::read(&path)?;
        let (disk, _) = decode_profile(&file, ProfileLoad::Reload(self))?;
        let merged = Profile::merge_three_way(&self.profile, edited, &disk);
        merged.validate()?;
        let profile_text = merged.to_yaml()?;
        // 文件增删和排序不改变草稿归属，只有激活路径变化才拒绝保存。
        let mut catalog = self.check_catalog(directory)?.catalog;
        if !catalog.profiles.contains(&catalog.active) {
            catalog.profiles.push(catalog.active.clone());
            catalog.pin_default();
        }
        let profile = file.write(&profile_text, Profile::parse)?;
        Ok(Self {
            device,
            catalog,
            path,
            profile,
            profile_text,
        })
    }

    pub fn activate(&self, directory: &Path, name: &str) -> io::Result<Self> {
        let _catalog = lock_catalog();
        let mut current = self.check_catalog(directory)?;
        current.catalog.index(name)?;
        current.catalog.active = name.into();
        current.publish_active(directory)
    }

    fn publish_catalog(self, directory: &Path, expected: &DeviceProfiles) -> io::Result<Self> {
        Settings::save_device_profiles_at(
            &Settings::path_in(directory),
            self.device.id,
            expected,
            &self.catalog,
        )?;
        Ok(self)
    }

    pub fn move_profile(&self, directory: &Path, source: &str, target: &str) -> io::Result<Self> {
        if source == target || is_default_profile(source) || is_default_profile(target) {
            return Ok(self.clone());
        }
        let _catalog = lock_catalog();
        let Baseline {
            mut catalog,
            expected,
            ..
        } = self.check_catalog(directory)?;
        // 增删其他文件不妨碍拖动，已有项被并发重排时才拒绝覆盖。
        let prior: BTreeMap<_, _> = self
            .catalog
            .profiles
            .iter()
            .enumerate()
            .map(|(position, name)| (name, position))
            .collect();
        if !catalog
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
        Self {
            catalog,
            ..self.clone()
        }
        .publish_catalog(directory, &expected)
    }

    pub fn create(&self, directory: &Path, name: &str) -> io::Result<Self> {
        self.check_catalog(directory)?.create_profile(
            directory,
            name,
            &Profile::default().to_yaml()?,
            true,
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
        current.create_profile(directory, &name, &content, false)
    }

    /// 导入并激活所选文件的独立副本，不修改源文件。
    pub fn import(&self, directory: &Path, source: &Path) -> io::Result<Self> {
        let current = self.check_catalog(directory)?;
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
        current.create_profile(directory, &name, &profile.to_yaml()?, true)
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
        let path = fs_kit::checked_target(Some(&directory.join(self.device.id)), Path::new(&name))?;
        // Unicode 小写相同不保证指向同一文件，只有原路径才能直接改名。
        let case_only = padnorm_platform::filesystem::case_insensitive()
            && DeviceProfiles::name_key(source) == DeviceProfiles::name_key(&name)
            && path.try_exists()?
            && source_path.canonicalize()? == path.canonicalize()?;
        if case_only {
            fs::rename(&source_path, &path)?;
        } else {
            save_file(&path, &content, WriteMode::CreateNew)?;
        }
        let previous = current.expected.clone();
        let result = current.publish_active(directory);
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
            WriteMode::IfUnchanged(content.as_bytes()),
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
        let updated = current.publish_active(directory)?;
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

    /// 切换和排序只依赖目录与激活路径，原文件损坏或移走时仍能切换。
    fn check_catalog(&self, directory: &Path) -> io::Result<Baseline<'_>> {
        let settings = Settings::read_existing_at(&Settings::path_in(directory))?;
        let (catalog, path) = settings.active_profile(directory, self.device.id)?;
        if path != self.path {
            return Err(io::Error::other(message::err_mapping_external_change()));
        }
        Ok(Baseline {
            snapshot: self,
            expected: settings.devices[self.device.id].clone(),
            catalog,
        })
    }

    fn check_current(&self, directory: &Path) -> io::Result<Baseline<'_>> {
        let current = self.check_catalog(directory)?;
        if read_if_present(&self.path)?.is_some_and(|text| text != self.profile_text) {
            return Err(io::Error::other(message::err_mapping_external_change()));
        }
        Ok(current)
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
        let occupied: BTreeSet<_> = self
            .catalog
            .profiles
            .iter()
            .map(|item| DeviceProfiles::name_key(item))
            .collect();
        let folder = directory.join(self.snapshot.device.id);
        let mut name = format!("{base}.yaml");
        let mut number = 2;
        while occupied.contains(&DeviceProfiles::name_key(&name)) || folder.join(&name).exists() {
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
        activate: bool,
    ) -> io::Result<Snapshot> {
        let _catalog = lock_catalog();
        let name = profile_filename(name)?;
        let device = self.snapshot.device;
        let path = directory.join(device.id).join(&name);
        if activate {
            self.catalog.active = name.clone();
        }
        self.catalog.profiles.push(name);
        // 复用目录索引的路径和重名校验，验证通过后才允许创建文件。
        self.catalog.validate(device.id)?;
        save_file(&path, content, WriteMode::CreateNew)?;
        let result = self.publish_active(directory);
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

    fn publish_active(mut self, directory: &Path) -> io::Result<Snapshot> {
        let device = self.snapshot.device;
        // 原目录可以没有默认项，新建或重命名补回它时，写盘顺序应与加载时一致。
        self.catalog.pin_default();
        let path = fs_kit::checked_target(
            Some(&directory.join(device.id)),
            Path::new(&self.catalog.active),
        )?;
        load_profile(
            device,
            self.catalog,
            path,
            ProfileLoad::Reload(self.snapshot),
        )?
        .into_owned()
        .publish_catalog(directory, &self.expected)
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
