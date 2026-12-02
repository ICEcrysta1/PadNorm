//! 按型号管理映射配置快照、跨文件冲突与回滚。

use std::borrow::Cow;
use std::fs;
use std::io;
use std::path::Path;
use std::path::PathBuf;

use padnorm_message::message;

use super::store::SETTINGS_WRITE;
use crate::files::io::WriteMode;
use crate::files::io::create_if_missing;
use crate::files::io::error_at;
use crate::files::io::read_text;
use crate::files::io::repair_file;
use crate::files::io::save_config;
use crate::files::io::save_file;
use crate::mapping::gamepad::device::models::DeviceDefinition;
use crate::settings::DeviceProfiles;
use crate::settings::Settings;
use crate::settings::is_default_profile;
use crate::settings::profile::Profile;

pub(crate) mod watch;

/// 已解析的设备配置与其对应的原文。
pub(crate) struct LoadedProfile {
    pub(crate) device: &'static DeviceDefinition,
    pub(crate) path: PathBuf,
    pub(crate) text: String,
    pub(crate) profile: Profile,
}

pub(crate) fn load_active(
    directory: &Path,
    settings: &Settings,
    device: &'static DeviceDefinition,
) -> io::Result<LoadedProfile> {
    let path = settings.active_profile_path(directory, device.id)?;
    let text = match read_text(&path) {
        Err(error)
            if error.kind() == io::ErrorKind::NotFound
                && is_default_profile(&settings.devices[device.id].active) =>
        {
            create_if_missing(&path, &Profile::for_device(device).to_yaml()?)?;
            read_text(&path)?
        }
        result => result?,
    };
    let (text, profile) = match parse_at(&path, &text, device) {
        Ok(profile) => (text, profile),
        Err(_) => {
            // 与 settings 启动一视同仁：抢救可识别字段并修复落盘；抢救不出则报错，
            // 由配置监视线程后续恢复（读取失败仍直接报错，不覆盖）。
            let profile = Profile::repair(&text, device)?;
            repair_profile(&path, &text, &profile.to_yaml()?, device)?
        }
    };
    Ok(LoadedProfile {
        device,
        path,
        text,
        profile,
    })
}

fn read_at(path: &Path, device: &DeviceDefinition) -> io::Result<(String, Profile)> {
    let text = read_text(path)?;
    let profile = parse_at(path, &text, device)?;
    Ok((text, profile))
}

fn parse_at(path: &Path, text: &str, device: &DeviceDefinition) -> io::Result<Profile> {
    Profile::parse_for_device(text, device).map_err(|error| error_at(path, error))
}

/// 启动与热加载都以修复后的实际磁盘内容为准，并保留真实的写入错误。
fn repair_profile(
    path: &Path,
    corrupt: &str,
    replacement: &str,
    device: &DeviceDefinition,
) -> io::Result<(String, Profile)> {
    let actual =
        repair_file(path, Some(corrupt), replacement).map_err(|error| error_at(path, error))?;
    let profile = parse_at(path, &actual, device)?;
    Ok((actual, profile))
}

/// 界面编辑基线；设置来自应用内存，映射文件保存前检查其磁盘内容。
#[derive(Clone, Debug)]
pub(crate) struct Snapshot {
    pub(crate) device: &'static DeviceDefinition,
    pub(crate) settings: Settings,
    pub(crate) path: PathBuf,
    pub(crate) profile: Profile,
    profile_text: String,
}

impl Snapshot {
    /// 编辑入口使用已应用设置，只读取现有映射文件，不将损坏的映射重建为默认值。
    pub(crate) fn read(directory: &Path, device: &'static DeviceDefinition) -> io::Result<Self> {
        let settings = Settings::current_at(&directory.join("settings.yaml"))?;
        let path = settings.active_profile_path(directory, device.id)?;
        let (profile_text, profile) = read_at(&path, device)?;
        Ok(Self {
            device,
            settings,
            path,
            profile,
            profile_text,
        })
    }

    /// 保存草稿到其基线文件：磁盘内容合法且被外部改过时三方字段合并（草稿改过的字段优先，
    /// 保留草稿未触碰的外部改动）；磁盘损坏/无法解析或缺失时用草稿整体覆盖。
    /// IfUnchanged 守住保存瞬间的并发写入，不覆盖正在进行的合法保存。
    pub(crate) fn save(&self, directory: &Path, edited: &Profile) -> io::Result<Self> {
        edited.validate_for_device(self.device)?;
        // 检查并提交期间串行化应用内的设置写入，外部变更以当前磁盘索引为准。
        let _write = SETTINGS_WRITE
            .lock()
            .map_err(|error| io::Error::other(error.to_string()))?;
        let mut settings = self.settings.clone();
        let path = self.path.clone();
        let device = self.device;
        let base = self.profile.clone();
        // 唯一保存流程 save_config：读盘→解析/抢救（彻底乱码或缺失退基线）→与草稿三方
        // 合并（草稿改过优先、保留外部改动）→校验→IfUnchanged 原子写（缺失 CreateNew）。
        // 读取失败（权限/共享冲突）由 save_config 报错，不退化成无条件覆盖。
        let (profile, profile_text) = save_config(
            &path,
            |text| match text {
                Some(text) => parse_at(&path, text, device)
                    .or_else(|_| Profile::repair(text, device))
                    .or_else(|_| Ok(base.clone())),
                None => Ok(base.clone()),
            },
            |profile| {
                *profile = Profile::merge_three_way(&base, edited, profile);
                profile.identify_device(device);
                Ok(())
            },
            |profile| profile.validate_for_device(device),
            |profile| {
                let content = profile.to_yaml()?;
                settings = Settings::read_existing_at(&directory.join("settings.yaml"))?;
                // 尽量靠近提交读取激活项和索引，拒绝将草稿写入已失效的基线。
                // 目录顺序变化不改变映射草稿所属的配置。
                let expected = &self.settings.devices[device.id];
                let current = &settings.devices[device.id];
                if current.profiles.len() != expected.profiles.len()
                    || !current
                        .profiles
                        .iter()
                        .all(|name| expected.profiles.contains(name))
                    || settings.active_profile_path(directory, device.id)? != path
                {
                    return Err(io::Error::other(message::err_mapping_external_change()));
                }
                Ok(content)
            },
        )?;
        Ok(Self {
            device: self.device,
            settings,
            path,
            profile,
            profile_text,
        })
    }

    pub(crate) fn activate(&self, directory: &Path, name: &str) -> io::Result<Self> {
        self.check_current(directory)?.set_active(
            directory,
            name,
            &self.settings.devices[self.device.id],
        )
    }

    pub(crate) fn move_profile(
        &self,
        directory: &Path,
        source: &str,
        target: &str,
    ) -> io::Result<Self> {
        if source == target || is_default_profile(source) || is_default_profile(target) {
            return Ok(self.clone());
        }
        let expected = &self.settings.devices[self.device.id];
        let mut catalog = expected.clone();
        let index = |name| {
            catalog
                .profiles
                .iter()
                .position(|profile| profile == name)
                .ok_or_else(|| {
                    io::Error::new(
                        io::ErrorKind::InvalidInput,
                        message::err_mapping_registered(),
                    )
                })
        };
        let (from, to) = (index(source)?, index(target)?);
        let profile = catalog.profiles.remove(from);
        catalog.profiles.insert(to, profile);
        let settings = Settings::save_device_profiles_at(
            &directory.join("settings.yaml"),
            self.device.id,
            expected,
            catalog,
        )?;
        Ok(Self {
            settings,
            ..self.clone()
        })
    }

    pub(crate) fn create(&self, directory: &Path, name: &str) -> io::Result<Self> {
        let profile = Profile::for_device(self.device);
        self.check_current(directory)?.create_profile(
            directory,
            name,
            &profile.to_yaml()?,
            Some(profile),
        )
    }

    pub(crate) fn copy(
        &self,
        directory: &Path,
        source: &str,
        copy_name: impl FnOnce(&str) -> String,
    ) -> io::Result<Self> {
        let current = self.check_current(directory)?;
        let path = current.profile_path(directory, source)?;
        let content = current.profile_text(&path)?;
        let base = copy_name(&source[..source.len() - 5]);
        let name = current.available_profile_name(directory, &base);
        current.create_profile(directory, &name, &content, None)
    }

    /// 导入并激活所选文件的独立副本，不修改源文件。
    pub(crate) fn import(&self, directory: &Path, source: &Path) -> io::Result<Self> {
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
        let (_, profile) = read_at(source, self.device)?;
        let name = current.available_profile_name(directory, name);
        current.create_profile(directory, &name, &profile.to_yaml()?, Some(profile))
    }

    /// 导出指定的已保存配置；调用方负责确认覆盖已有文件。
    pub(crate) fn export(
        &self,
        directory: &Path,
        name: &str,
        destination: &Path,
    ) -> io::Result<()> {
        let current = self.check_current(directory)?;
        let path = current.profile_path(directory, name)?;
        let content = current.profile_text(&path)?;
        save_file(destination, &content, WriteMode::Overwrite)
    }

    pub(crate) fn rename(&self, directory: &Path, source: &str, name: &str) -> io::Result<Self> {
        let mut current = self.check_current(directory)?;
        let source_path = current.profile_path(directory, source)?;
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
        let catalog = current.catalog_mut()?;
        let previous = catalog.clone();
        *catalog
            .profiles
            .iter_mut()
            .find(|item| item.as_str() == source)
            .ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::InvalidInput,
                    message::err_mapping_registered(),
                )
            })? = name.clone();
        if catalog.active == source {
            catalog.active = name.clone();
        }
        let active = catalog.active.clone();
        current.settings.validate()?;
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
        let result = current.set_active(directory, &active, &previous);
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
                &directory.join("settings.yaml"),
                self.device.id,
                &updated.settings.devices[self.device.id],
                previous,
            )
            .and_then(|_| fs::remove_file(&path));
            return crate::with_cleanup(Err(error), rollback, crate::Cleanup::ProfileRename);
        }
        Ok(updated)
    }

    pub(crate) fn reset(&self, directory: &Path, name: &str) -> io::Result<Self> {
        let current = self.check_current(directory)?;
        let path = current.profile_path(directory, name)?;
        let content = current.profile_text(&path)?;
        save_file(
            &path,
            &Profile::for_device(self.device).to_yaml()?,
            WriteMode::IfUnchanged(&content),
        )?;
        Self::read(directory, self.device)
    }

    pub(crate) fn delete(&self, directory: &Path, name: &str) -> io::Result<Self> {
        let mut current = self.check_current(directory)?;
        let catalog = current.catalog_mut()?;
        let previous_catalog = catalog.clone();
        let index = catalog
            .profiles
            .iter()
            .position(|profile| profile == name)
            .ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::InvalidInput,
                    message::err_mapping_delete_registered(),
                )
            })?;
        if is_default_profile(name) || catalog.profiles.len() == 1 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                message::err_mapping_delete_default(),
            ));
        }
        catalog.profiles.remove(index);
        if catalog.active == name {
            catalog.active = catalog
                .profiles
                .iter()
                .find(|profile| is_default_profile(profile))
                .unwrap_or(&catalog.profiles[0])
                .clone();
        }
        let active = catalog.active.clone();
        // 先验证并发布仍然有效的激活项，再删除文件，热加载不会读取到已删除的激活文件。
        let updated = current.set_active(directory, &active, &previous_catalog)?;
        if let Err(error) = fs::remove_file(directory.join(self.device.id).join(name)) {
            let rollback = Settings::save_device_profiles_at(
                &directory.join("settings.yaml"),
                self.device.id,
                &updated.settings.devices[self.device.id],
                previous_catalog,
            )
            .map(|_| ());
            return crate::with_cleanup(Err(error), rollback, crate::Cleanup::ProfileDelete);
        }
        Ok(updated)
    }

    /// 冲突检查只比较设置索引与激活文件原文，不解析映射内容；
    /// 操作别的文件时不再全量重解析激活配置。
    fn check_current(&self, directory: &Path) -> io::Result<Baseline<'_>> {
        let settings = Settings::read_existing_at(&directory.join("settings.yaml"))?;
        let path = settings.active_profile_path(directory, self.device.id)?;
        let profile_text = read_text(&path)?;
        if settings.devices.get(self.device.id) != self.settings.devices.get(self.device.id)
            || path != self.path
            || profile_text != self.profile_text
        {
            return Err(io::Error::other(message::err_mapping_external_change()));
        }
        Ok(Baseline {
            snapshot: self,
            settings,
        })
    }
}

/// 目录操作的已检查基线；提交激活项时才解析目标文件。
#[derive(Clone)]
struct Baseline<'a> {
    snapshot: &'a Snapshot,
    settings: Settings,
}

impl<'a> Baseline<'a> {
    fn catalog_mut(&mut self) -> io::Result<&mut DeviceProfiles> {
        let id = self.snapshot.device.id;
        self.settings.devices.get_mut(id).ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                message::err_settings_missing_device(&id),
            )
        })
    }

    /// 激活配置原文已核对；其他配置单独读取并校验。
    fn profile_text(&self, path: &Path) -> io::Result<Cow<'a, str>> {
        if path == self.snapshot.path {
            return Ok(Cow::Borrowed(&self.snapshot.profile_text));
        }
        read_at(path, self.snapshot.device).map(|(text, _)| Cow::Owned(text))
    }

    fn available_profile_name(&self, directory: &Path, base: &str) -> String {
        let catalog = &self.settings.devices[self.snapshot.device.id];
        let mut name = format!("{base}.yaml");
        let mut number = 2;
        while catalog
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
        let catalog = self.catalog_mut()?;
        let expected = catalog.clone();
        catalog.profiles.push(name.clone());
        // 复用目录索引的路径和重名校验，验证通过后才允许创建文件。
        self.settings.validate()?;
        let path = directory.join(device.id).join(&name);
        save_file(&path, content, WriteMode::CreateNew)?;
        let result = if let Some(profile) = activate {
            (|| {
                let text = read_text(&path)?;
                // 新建或导入已得到校验过的配置。外部改写时按当前原文校验。
                let profile = if text == content {
                    profile
                } else {
                    parse_at(&path, &text, device)?
                };
                let loaded = LoadedProfile {
                    device,
                    path: path.clone(),
                    text,
                    profile,
                };
                self.publish_active(directory, &name, &expected, loaded)
            })()
        } else {
            let active = self.settings.devices[device.id].active.clone();
            self.set_active(directory, &active, &expected)
        };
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
        let id = self.snapshot.device.id;
        if !self.settings.devices[id]
            .profiles
            .iter()
            .any(|item| item == name)
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                message::err_mapping_registered(),
            ));
        }
        Ok(directory.join(id).join(name))
    }

    fn set_active(
        self,
        directory: &Path,
        name: &str,
        expected: &DeviceProfiles,
    ) -> io::Result<Snapshot> {
        let device = self.snapshot.device;
        let catalog = &self.settings.devices[device.id];
        if !catalog.profiles.iter().any(|profile| profile == name) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                message::err_mapping_switch_registered(),
            ));
        }
        let path = directory.join(device.id).join(name);
        // 目标文件必须完整有效，不能先切换目录索引再发现配置损坏。
        let text = read_text(&path)?;
        let profile = if text == self.snapshot.profile_text {
            self.snapshot.profile.clone()
        } else {
            parse_at(&path, &text, device)?
        };
        let loaded = LoadedProfile {
            device,
            path,
            text,
            profile,
        };
        self.publish_active(directory, name, expected, loaded)
    }

    fn publish_active(
        mut self,
        directory: &Path,
        name: &str,
        expected: &DeviceProfiles,
        loaded: LoadedProfile,
    ) -> io::Result<Snapshot> {
        let device = self.snapshot.device;
        let catalog = self.catalog_mut()?;
        catalog.active = name.into();
        let settings = Settings::save_device_profiles_at(
            &directory.join("settings.yaml"),
            device.id,
            expected,
            catalog.clone(),
        )?;
        Ok(Snapshot {
            device,
            settings,
            path: loaded.path,
            profile: loaded.profile,
            profile_text: loaded.text,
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
    Ok(if name.to_ascii_lowercase().ends_with(".yaml") {
        name.to_owned()
    } else {
        format!("{name}.yaml")
    })
}

#[cfg(test)]
#[path = "../../tests/src/files/catalog_test.rs"]
mod tests;
