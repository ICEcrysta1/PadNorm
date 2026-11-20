//! 已应用设置与映射文件快照、映射文件冲突检查及后台热加载。

use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::mpsc::Sender,
    thread,
    time::Duration,
};

use super::{
    DeviceProfiles, Settings,
    file::{WriteMode, create_if_missing, save_file},
    profile::Profile,
};
use crate::mapping::gamepad::device::models::DeviceDefinition;

pub(crate) fn load_active(
    directory: &Path,
    settings: &Settings,
    device: &'static DeviceDefinition,
) -> io::Result<(PathBuf, Profile)> {
    let path = settings.active_profile_path(directory, device.id)?;
    if settings.devices[device.id].active == "default.yaml" {
        create_if_missing(&path, &Profile::for_device(device).to_yaml()?)?;
    }
    let (_, profile) = read_at(&path, device)?;
    Ok((path, profile))
}

pub(super) fn read_at(path: &Path, device: &DeviceDefinition) -> io::Result<(String, Profile)> {
    let text = read_text(path)?;
    let profile = parse_at(path, &text, device)?;
    Ok((text, profile))
}

fn read_text(path: &Path) -> io::Result<String> {
    fs::read_to_string(path).map_err(|error| profile_error(path, error))
}

fn parse_at(path: &Path, text: &str, device: &DeviceDefinition) -> io::Result<Profile> {
    Profile::parse_for_device(text, device).map_err(|error| profile_error(path, error))
}

fn profile_error(path: &Path, error: io::Error) -> io::Error {
    io::Error::new(error.kind(), format!("{}：{error}", path.display()))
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

    pub(crate) fn save(&self, directory: &Path, edited: &Profile) -> io::Result<Self> {
        edited.validate_for_device(self.device)?;
        let current = self.check_current(directory)?;
        let mut profile = edited.clone();
        profile.identify_device(self.device);
        let profile_text = profile.to_yaml()?;
        save_file(
            &current.path,
            &profile_text,
            WriteMode::IfUnchanged(&current.profile_text),
        )?;
        Ok(Self {
            profile,
            profile_text,
            ..current
        })
    }

    pub(crate) fn activate(&self, directory: &Path, name: &str) -> io::Result<Self> {
        let current = self.check_current(directory)?;
        current.set_active(directory, name, &self.settings.devices[self.device.id])
    }

    pub(crate) fn create(&self, directory: &Path, name: &str) -> io::Result<Self> {
        self.create_profile(
            directory,
            name,
            &Profile::for_device(self.device).to_yaml()?,
            true,
        )
    }

    pub(crate) fn copy(&self, directory: &Path, source: &str) -> io::Result<Self> {
        let current = self.check_current(directory)?;
        let path = current.profile_path(directory, source)?;
        let (content, _) = read_at(&path, self.device)?;
        let base = i18n!(profile_copy_name, name = &source[..source.len() - 5]);
        let name = current.available_profile_name(directory, &base);
        current.create_profile(directory, &name, &content, false)
    }

    pub(super) fn available_profile_name(&self, directory: &Path, base: &str) -> String {
        let catalog = &self.settings.devices[self.device.id];
        let mut name = format!("{base}.yaml");
        let mut number = 2;
        while catalog
            .profiles
            .iter()
            .any(|item| item.eq_ignore_ascii_case(&name))
            || directory.join(self.device.id).join(&name).exists()
        {
            name = format!("{base} ({number}).yaml");
            number += 1;
        }
        name
    }

    pub(super) fn create_profile(
        &self,
        directory: &Path,
        name: &str,
        content: &str,
        activate: bool,
    ) -> io::Result<Self> {
        let mut current = self.check_current(directory)?;
        let name = profile_filename(name)?;
        current
            .settings
            .devices
            .get_mut(self.device.id)
            .unwrap()
            .profiles
            .push(name.clone());
        // 复用目录索引的路径和重名校验，验证通过后才允许创建文件。
        Settings::parse(&serde_saphyr::to_string(&current.settings).map_err(io::Error::other)?)?;
        let path = directory.join(self.device.id).join(&name);
        save_file(&path, content, WriteMode::CreateNew)?;
        let active = if activate {
            name
        } else {
            current.settings.devices[self.device.id].active.clone()
        };
        let result = current.set_active(directory, &active, &self.settings.devices[self.device.id]);
        if result.is_err() {
            // 仅回收本次新建的文件，索引发布失败时不遗留半成品。
            let _ = fs::remove_file(&path);
        }
        result
    }

    pub(crate) fn rename(&self, directory: &Path, source: &str, name: &str) -> io::Result<Self> {
        let mut current = self.check_current(directory)?;
        let source_path = current.profile_path(directory, source)?;
        if source.eq_ignore_ascii_case("default.yaml") {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                i18n!(err_mapping_rename_default),
            ));
        }
        let name = profile_filename(name)?;
        if source == name {
            return Ok(current);
        }
        let previous = current.settings.devices[self.device.id].clone();
        let catalog = current.settings.devices.get_mut(self.device.id).unwrap();
        *catalog
            .profiles
            .iter_mut()
            .find(|item| item.as_str() == source)
            .unwrap() = name.clone();
        if catalog.active == source {
            catalog.active = name.clone();
        }
        let active = catalog.active.clone();
        Settings::parse(&serde_saphyr::to_string(&current.settings).map_err(io::Error::other)?)?;
        let (content, _) = read_at(&source_path, self.device)?;
        let path = directory.join(self.device.id).join(&name);
        // Windows 的仅大小写改名仍指向同一文件，不经过排他新建。
        let case_only = cfg!(windows) && source.eq_ignore_ascii_case(&name);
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
                rollback.map_err(|rollback| {
                    io::Error::other(i18n!(
                        err_mapping_rename_rollback,
                        error = error,
                        rollback = rollback
                    ))
                })?;
                return Err(error);
            }
        };
        let removal = if case_only {
            Ok(())
        } else {
            fs::read_to_string(&source_path).and_then(|latest| {
                if latest != content {
                    return Err(io::Error::other(i18n!(err_mapping_external_change)));
                }
                fs::remove_file(&source_path)
            })
        };
        if let Err(error) = removal {
            Settings::save_device_profiles_at(
                &directory.join("settings.yaml"),
                self.device.id,
                &updated.settings.devices[self.device.id],
                previous,
            )
            .and_then(|_| fs::remove_file(&path))
            .map_err(|rollback| {
                io::Error::other(i18n!(
                    err_mapping_rename_rollback,
                    error = error,
                    rollback = rollback
                ))
            })?;
            return Err(error);
        }
        Ok(updated)
    }

    pub(crate) fn reset(&self, directory: &Path, name: &str) -> io::Result<Self> {
        let current = self.check_current(directory)?;
        let path = current.profile_path(directory, name)?;
        let (content, _) = read_at(&path, self.device)?;
        save_file(
            &path,
            &Profile::for_device(self.device).to_yaml()?,
            WriteMode::IfUnchanged(&content),
        )?;
        Self::read(directory, self.device)
    }

    pub(super) fn profile_path(&self, directory: &Path, name: &str) -> io::Result<PathBuf> {
        if !self.settings.devices[self.device.id]
            .profiles
            .iter()
            .any(|item| item == name)
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                i18n!(err_mapping_registered),
            ));
        }
        Ok(directory.join(self.device.id).join(name))
    }

    pub(crate) fn delete(&self, directory: &Path, name: &str) -> io::Result<Self> {
        let mut current = self.check_current(directory)?;
        let previous_catalog = current.settings.devices[self.device.id].clone();
        let catalog = current.settings.devices.get_mut(self.device.id).unwrap();
        let index = catalog
            .profiles
            .iter()
            .position(|profile| profile == name)
            .ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::InvalidInput,
                    i18n!(err_mapping_delete_registered),
                )
            })?;
        if name.eq_ignore_ascii_case("default.yaml") || catalog.profiles.len() == 1 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                i18n!(err_mapping_delete_default),
            ));
        }
        catalog.profiles.remove(index);
        if catalog.active == name {
            catalog.active = catalog
                .profiles
                .iter()
                .find(|profile| profile.eq_ignore_ascii_case("default.yaml"))
                .unwrap_or(&catalog.profiles[0])
                .clone();
        }
        let active = catalog.active.clone();
        // 先验证并发布仍然有效的激活项，再删除文件，热加载不会读取到已删除的激活文件。
        let updated = current.set_active(directory, &active, &previous_catalog)?;
        if let Err(error) = fs::remove_file(directory.join(self.device.id).join(name)) {
            Settings::save_device_profiles_at(
                &directory.join("settings.yaml"),
                self.device.id,
                &updated.settings.devices[self.device.id],
                previous_catalog,
            )
            .map_err(|rollback| {
                io::Error::other(i18n!(
                    err_mapping_delete_rollback,
                    error = error,
                    rollback = rollback
                ))
            })?;
            return Err(error);
        }
        Ok(updated)
    }

    fn set_active(
        self,
        directory: &Path,
        name: &str,
        expected: &DeviceProfiles,
    ) -> io::Result<Self> {
        let mut settings = self.settings;
        let catalog = settings.devices.get_mut(self.device.id).unwrap();
        if !catalog.profiles.iter().any(|profile| profile == name) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                i18n!(err_mapping_switch_registered),
            ));
        }
        catalog.active = name.into();
        let path = settings.active_profile_path(directory, self.device.id)?;
        // 目标文件必须完整有效，不能先切换目录索引再发现配置损坏。
        let (profile_text, profile) = read_at(&path, self.device)?;
        let catalog = settings.devices[self.device.id].clone();
        let settings = Settings::save_device_profiles_at(
            &directory.join("settings.yaml"),
            self.device.id,
            expected,
            catalog,
        )?;
        Ok(Self {
            device: self.device,
            settings,
            path,
            profile,
            profile_text,
        })
    }

    pub(super) fn check_current(&self, directory: &Path) -> io::Result<Self> {
        let current = Self::read(directory, self.device)?;
        if current.settings.devices.get(self.device.id) != self.settings.devices.get(self.device.id)
            || current.path != self.path
            || current.profile_text != self.profile_text
        {
            return Err(io::Error::other(i18n!(err_mapping_external_change)));
        }
        Ok(current)
    }
}

fn profile_filename(name: &str) -> io::Result<String> {
    let name = name.trim();
    if name.is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            i18n!(err_mapping_profile_name),
        ));
    }
    Ok(if name.to_ascii_lowercase().ends_with(".yaml") {
        name.to_owned()
    } else {
        format!("{name}.yaml")
    })
}

/// 配置始终携带所属型号，避免切换界面或热加载时应用到另一种设备。
#[derive(Clone, Debug)]
pub(crate) struct DeviceProfile {
    pub(crate) device: &'static DeviceDefinition,
    pub(crate) profile: Profile,
}

/// 配置更新与错误恢复共用同一条通道，错误不会替换正在使用的有效配置。
#[derive(Clone, Debug)]
pub(crate) enum Update {
    Persistence,
    Profile(Box<DeviceProfile>),
    Error {
        device: Option<&'static str>,
        error: Option<String>,
    },
}

struct ProfileWatch {
    device: &'static DeviceDefinition,
    current: Option<Profile>,
    previous: Option<(PathBuf, String)>,
    error: Option<String>,
}

impl ProfileWatch {
    fn refresh(
        &mut self,
        directory: &Path,
        settings: &Settings,
    ) -> io::Result<Option<DeviceProfile>> {
        let device = self.device;
        let path = settings.active_profile_path(directory, device.id)?;
        let text = read_text(&path)?;
        if self
            .previous
            .as_ref()
            .is_some_and(|(previous_path, content)| previous_path == &path && content == &text)
        {
            return Ok(None);
        }
        let profile = parse_at(&path, &text, device)?;
        self.previous = Some((path, text));
        if self.current.as_ref() == Some(&profile) {
            return Ok(None);
        }
        self.current = Some(profile.clone());
        Ok(Some(DeviceProfile { device, profile }))
    }
}

/// 文件 I/O 和 YAML 解析只在本线程执行；各型号独立保留上次有效配置。
pub(crate) fn watch(
    directory: PathBuf,
    initial: Vec<DeviceProfile>,
    updates: Sender<Update>,
    should_stop: fn() -> bool,
) {
    let settings_path = directory.join("settings.yaml");
    let mut previous_settings: Option<Settings> = None;
    let mut settings_error = None;
    let mut profiles: Vec<_> = crate::mapping::gamepad::device::models::DEVICES
        .iter()
        .map(|&device| ProfileWatch {
            device,
            current: initial
                .iter()
                .find(|profile| profile.device.id == device.id)
                .map(|profile| profile.profile.clone()),
            previous: None,
            error: None,
        })
        .collect();
    while !should_stop() {
        let result = Settings::current_at(&settings_path)
            .map(|settings| {
                if previous_settings.as_ref().is_some_and(|previous| {
                    previous.restore_mapping != settings.restore_mapping
                        || previous.controller_state.mapped != settings.controller_state.mapped
                        || previous.controller_state.device_names
                            != settings.controller_state.device_names
                }) {
                    let _ = updates.send(Update::Persistence);
                }
                previous_settings = Some(settings);
            })
            .map_err(|error| {
                io::Error::new(
                    error.kind(),
                    format!("{}：{error}", settings_path.display()),
                )
            });
        match result {
            Ok(()) => {
                report_reload_error(&mut settings_error, None, None, &updates);
                let settings = previous_settings.as_ref().unwrap();
                for profile in &mut profiles {
                    let result = profile.refresh(&directory, settings);
                    let device = profile.device;
                    match result {
                        Ok(changed) => {
                            report_reload_error(
                                &mut profile.error,
                                None,
                                Some(device.id),
                                &updates,
                            );
                            if let Some(changed) = changed
                                && updates.send(Update::Profile(Box::new(changed))).is_err()
                            {
                                return;
                            }
                        }
                        Err(error) => report_reload_error(
                            &mut profile.error,
                            Some(error),
                            Some(device.id),
                            &updates,
                        ),
                    }
                }
            }
            Err(error) => report_reload_error(&mut settings_error, Some(error), None, &updates),
        }
        thread::sleep(Duration::from_millis(250));
    }
}

fn report_reload_error(
    previous: &mut Option<String>,
    error: Option<io::Error>,
    device: Option<&'static str>,
    updates: &Sender<Update>,
) {
    let error = error.map(|error| error.to_string());
    if *previous != error {
        *previous = error.clone();
        let _ = updates.send(Update::Error { device, error });
    }
}

#[cfg(test)]
#[path = "../../tests/src/settings/catalog_test.rs"]
mod tests;
