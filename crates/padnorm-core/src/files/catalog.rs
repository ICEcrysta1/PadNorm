//! 按型号管理映射配置快照、跨文件冲突与回滚。

use std::borrow::Cow;
use std::fs;
use std::io;
use std::path::Path;
use std::path::PathBuf;

use fs_kit::WriteMode;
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

pub(super) fn load_active(
    directory: &Path,
    settings: &Settings,
    device: &'static DeviceDefinition,
) -> io::Result<Snapshot> {
    let (catalog, path) = settings.active_profile(directory, device.id)?;
    let text = if is_default_profile(&catalog.active) {
        read_or_create_text(&path, || Profile::default().to_yaml())?
    } else {
        read_text(&path)?
    };
    // 启动时只抢救可识别的内容，无法解析时保留原文件。
    let (text, profile) =
        parse_or_repair_profile(&path, text, |text| Profile::repair(text)?.to_yaml())?;
    Ok(Snapshot {
        device,
        catalog: catalog.clone(),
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
            catalog: catalog.clone(),
            path,
            profile,
            profile_text,
        })
    }

    /// 保存草稿到其基线文件：磁盘内容合法且被外部改过时三方字段合并（草稿改过的字段优先，
    /// 保留草稿未触碰的外部改动）；磁盘损坏/无法解析或缺失时用草稿整体覆盖。
    /// IfUnchanged 守住保存瞬间的并发写入，不覆盖正在进行的合法保存。
    pub fn save(&self, directory: &Path, edited: &Profile) -> io::Result<Self> {
        // 检查并提交期间串行化应用内的设置写入，外部变更以当前磁盘索引为准。
        let _write = SETTINGS_WRITE
            .lock()
            .map_err(|error| io::Error::other(error.to_string()))?;
        let mut catalog = self.catalog.clone();
        let path = self.path.clone();
        let device = self.device;
        let base = &self.profile;
        // 唯一保存流程 save_config：读盘→解析/抢救（彻底乱码或缺失退基线）→与草稿三方
        // 合并（草稿改过优先、保留外部改动）→校验→IfUnchanged 原子写（缺失 CreateNew）。
        // 读取失败（权限/共享冲突）由 save_config 报错，不退化成无条件覆盖。
        let (profile, profile_text) = save_config(
            &path,
            |text| match text {
                Some(text) => Profile::parse(text)
                    .or_else(|_| Profile::repair(text))
                    .or_else(|_| Ok(base.clone())),
                None => Ok(base.clone()),
            },
            |profile| {
                *profile = Profile::merge_three_way(base, edited, profile);
                Ok(())
            },
            |profile| profile.validate(),
            |profile| {
                let content = profile.to_yaml()?;
                let settings = Settings::read_existing_at(&Settings::path_in(directory))?;
                // 尽量靠近提交读取激活项和索引，拒绝将草稿写入已失效的基线。
                // 目录顺序变化不改变映射草稿所属的配置。
                let (current, active) = settings.active_profile(directory, device.id)?;
                if active != path
                    || current.profiles.len() != catalog.profiles.len()
                    || !current
                        .profiles
                        .iter()
                        .all(|name| catalog.profiles.contains(name))
                {
                    return Err(io::Error::other(message::err_mapping_external_change()));
                }
                catalog.clone_from(current);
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
        let mut catalog = self.catalog.clone();
        let (from, to) = (catalog.index(source)?, catalog.index(target)?);
        let profile = catalog.profiles.remove(from);
        catalog.profiles.insert(to, profile);
        Settings::save_device_profiles_at(
            &Settings::path_in(directory),
            self.device.id,
            &self.catalog,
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
            return Self::read(directory, self.device);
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
                &self.catalog,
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
        Self::read(directory, self.device)
    }

    pub fn delete(&self, directory: &Path, name: &str) -> io::Result<Self> {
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
        let updated = current.publish_active(directory, None)?;
        if let Err(error) = fs::remove_file(directory.join(self.device.id).join(name)) {
            let rollback = Settings::save_device_profiles_at(
                &Settings::path_in(directory),
                self.device.id,
                &updated.catalog,
                &self.catalog,
            );
            return crate::with_cleanup(Err(error), rollback, crate::Cleanup::ProfileDelete);
        }
        Ok(updated)
    }

    /// 冲突检查只比较设置索引与激活文件原文，不解析映射内容；
    /// 操作别的文件时不再全量重解析激活配置。
    fn check_current(&self, directory: &Path) -> io::Result<Baseline<'_>> {
        let settings = Settings::read_existing_at(&Settings::path_in(directory))?;
        let (catalog, path) = settings.active_profile(directory, self.device.id)?;
        if catalog != &self.catalog || path != self.path || read_text(&path)? != self.profile_text {
            return Err(io::Error::other(message::err_mapping_external_change()));
        }
        Ok(Baseline {
            snapshot: self,
            catalog: catalog.clone(),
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
        // 目标文件必须完整有效，不能先切换目录索引再发现配置损坏。
        let profile_text = read_text(&path)?;
        let profile = match created {
            Some((content, profile)) if content == profile_text => profile,
            _ if profile_text == self.snapshot.profile_text => self.snapshot.profile.clone(),
            _ => parse_at(&path, &profile_text)?,
        };
        Settings::save_device_profiles_at(
            &Settings::path_in(directory),
            device.id,
            &self.snapshot.catalog,
            &self.catalog,
        )?;
        Ok(Snapshot {
            device,
            catalog: self.catalog,
            path,
            profile,
            profile_text,
        })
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
