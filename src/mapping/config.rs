//! 已应用设置与映射文件快照、映射文件冲突检查及后台热加载。

use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::mpsc::Sender,
    thread,
    time::Duration,
};

use crate::{
    devices::gamepad::DeviceDefinition,
    settings::{self, DeviceProfiles, Settings, WriteMode},
};

use super::Profile;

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
        let (profile_text, profile) = Profile::read_at(&path, device)?;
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
        let profile_text = edited.to_yaml()?;
        settings::save_file(
            &current.path,
            &profile_text,
            WriteMode::IfUnchanged(&current.profile_text),
        )?;
        Ok(Self {
            profile: edited.clone(),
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
        let (content, _) = Profile::read_at(&path, self.device)?;
        let base = i18n!(profile_copy_name, name = &source[..source.len() - 5]);
        let catalog = &current.settings.devices[self.device.id];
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
        current.create_profile(directory, &name, &content, false)
    }

    fn create_profile(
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
        settings::save_file(&path, content, WriteMode::CreateNew)?;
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
        let (content, _) = Profile::read_at(&source_path, self.device)?;
        let path = directory.join(self.device.id).join(&name);
        // Windows 的仅大小写改名仍指向同一文件，不经过排他新建。
        let case_only = cfg!(windows) && source.eq_ignore_ascii_case(&name);
        if case_only {
            fs::rename(&source_path, &path)?;
        } else {
            settings::save_file(&path, &content, WriteMode::CreateNew)?;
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
        let (content, _) = Profile::read_at(&path, self.device)?;
        settings::save_file(
            &path,
            &Profile::for_device(self.device).to_yaml()?,
            WriteMode::IfUnchanged(&content),
        )?;
        Self::read(directory, self.device)
    }

    fn profile_path(&self, directory: &Path, name: &str) -> io::Result<PathBuf> {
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
        let (profile_text, profile) = Profile::read_at(&path, self.device)?;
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

    fn check_current(&self, directory: &Path) -> io::Result<Self> {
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
        let text = fs::read_to_string(&path).map_err(|error| {
            io::Error::new(error.kind(), format!("{}：{error}", path.display()))
        })?;
        if self
            .previous
            .as_ref()
            .is_some_and(|(previous_path, content)| previous_path == &path && content == &text)
        {
            return Ok(None);
        }
        let profile = Profile::parse_for_device(&text, device).map_err(|error| {
            io::Error::new(error.kind(), format!("{}：{error}", path.display()))
        })?;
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
    let mut profiles: Vec<_> = crate::devices::gamepad::DEVICES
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
mod tests {
    use super::*;
    use crate::devices::gamepad::{
        InputReport as GamepadInputReport, sony::dualsense::InputReport as DualSenseInputReport,
    };
    use crate::mapping::{
        ButtonBinding, Mapper,
        dualsense::{Button as DualSenseButton, Profile as DualSenseProfile},
    };

    fn ds(profile: &Profile) -> &DualSenseProfile {
        let crate::mapping::Layer::DualSense(profile) = &profile.layers[0] else {
            panic!("预期DS配置")
        };
        profile
    }

    fn ds_mut(profile: &mut Profile) -> &mut DualSenseProfile {
        let crate::mapping::Layer::DualSense(profile) = &mut profile.layers[0] else {
            panic!("预期DS配置")
        };
        profile
    }

    fn apply(mapper: &mut Mapper, input: &DualSenseInputReport) -> DualSenseInputReport {
        let GamepadInputReport::DualSense(output) =
            mapper.apply(&GamepadInputReport::DualSense(*input))
        else {
            panic!("预期DS报告")
        };
        output
    }

    fn device() -> &'static DeviceDefinition {
        crate::devices::gamepad::find("dualsense_edge").unwrap()
    }

    fn parse(content: &str) -> io::Result<Profile> {
        Profile::parse_for_device(content, device())
    }

    #[test]
    fn editor_delete_keeps_active_profile_valid_and_rolls_back_failed_file_removal() {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let directory =
            std::env::temp_dir().join(format!("padnorm-delete-{}-{unique}", std::process::id()));
        let settings_path = directory.join("settings.yaml");
        let settings = Settings::load_at(&settings_path).unwrap();
        for model in crate::devices::gamepad::DEVICES {
            Profile::load_active(&directory, &settings, model).unwrap();
            let original = Snapshot::read(&directory, model).unwrap();
            assert!(original.delete(&directory, "default.yaml").is_err());
            assert!(original.delete(&directory, "../越界.yaml").is_err());
            let active = original.create(&directory, "待删除").unwrap();
            let fallback = directory.join(model.id).join("default.yaml");
            let default_text = fs::read_to_string(&fallback).unwrap();
            fs::write(&fallback, "layers: [").unwrap();
            let settings_text = fs::read_to_string(&settings_path).unwrap();
            assert!(active.delete(&directory, "待删除.yaml").is_err());
            assert!(active.path.exists());
            assert_eq!(fs::read_to_string(&settings_path).unwrap(), settings_text);
            fs::write(&fallback, &default_text).unwrap();
            let deleted = active.delete(&directory, "待删除.yaml").unwrap();
            assert!(!active.path.exists());
            assert_eq!(deleted.path, fallback);
            assert_eq!(
                deleted.settings.devices[model.id].profiles,
                ["default.yaml"]
            );
            for (id, catalog) in &original.settings.devices {
                if id != model.id {
                    assert_eq!(&deleted.settings.devices[id], catalog);
                }
            }
            assert!(active.delete(&directory, "default.yaml").is_err());

            let inactive = deleted
                .create(&directory, "非激活")
                .unwrap()
                .activate(&directory, "default.yaml")
                .unwrap();
            let path = directory.join(model.id).join("非激活.yaml");
            // 用同名目录模拟文件无法删除；失败时目录索引必须恢复原文。
            fs::remove_file(&path).unwrap();
            fs::create_dir(&path).unwrap();
            let settings_text = fs::read_to_string(&settings_path).unwrap();
            assert!(inactive.delete(&directory, "非激活.yaml").is_err());
            assert_eq!(fs::read_to_string(&settings_path).unwrap(), settings_text);
            fs::remove_dir(&path).unwrap();
            fs::write(&path, "损坏配置也应能从非激活列表删除").unwrap();
            let deleted = inactive.delete(&directory, "非激活.yaml").unwrap();
            assert_eq!(deleted.path, fallback);
            assert!(!path.exists());
            assert_eq!(Snapshot::read(&directory, model).unwrap().path, fallback);
        }
        let active = Snapshot::read(&directory, device())
            .unwrap()
            .create(&directory, "唯一配置")
            .unwrap();
        let mut settings = active.settings.clone();
        settings
            .devices
            .get_mut(device().id)
            .unwrap()
            .profiles
            .retain(|name| name != "default.yaml");
        Settings::update_at(&settings_path, |current| {
            *current = settings.clone();
            Ok(())
        })
        .unwrap();
        let only = Snapshot::read(&directory, device()).unwrap();
        assert!(only.delete(&directory, "唯一配置.yaml").is_err());
        let second = only.create(&directory, "另一配置").unwrap();
        let restored = second.delete(&directory, "另一配置.yaml").unwrap();
        assert_eq!(restored.path, only.path);
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn editor_creates_profiles_without_overwriting_files_or_other_device_catalogs() {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let directory =
            std::env::temp_dir().join(format!("padnorm-create-{}-{unique}", std::process::id()));
        let settings_path = directory.join("settings.yaml");
        let settings = Settings::load_at(&settings_path).unwrap();
        for model in crate::devices::gamepad::DEVICES {
            Profile::load_active(&directory, &settings, model).unwrap();
            let original = Snapshot::read(&directory, model).unwrap();
            let settings_text = fs::read_to_string(&settings_path).unwrap();
            for name in [
                "",
                "  ",
                "../越界",
                "CON",
                "default",
                "DEFAULT.YAML",
                ".yaml",
            ] {
                assert!(original.create(&directory, name).is_err(), "{name}");
                assert_eq!(fs::read_to_string(&settings_path).unwrap(), settings_text);
            }
            let existing = directory.join(model.id).join("已有.yaml");
            fs::write(&existing, "保留未登记文件").unwrap();
            assert!(original.create(&directory, "已有").is_err());
            assert_eq!(fs::read_to_string(&existing).unwrap(), "保留未登记文件");
            assert_eq!(fs::read_to_string(&settings_path).unwrap(), settings_text);
            let created = original.create(&directory, "  精准瞄准  ").unwrap();
            assert_eq!(created.settings.devices[model.id].active, "精准瞄准.yaml");
            assert_eq!(created.profile, Profile::for_device(model));
            assert_eq!(
                Snapshot::read(&directory, model).unwrap().path,
                created.path
            );
            for (id, catalog) in &original.settings.devices {
                if id != model.id {
                    assert_eq!(&created.settings.devices[id], catalog);
                }
            }
            // 旧快照不能新增或覆盖；重新读取后才能继续切换。
            assert!(original.create(&directory, "过期").is_err());
            assert!(!directory.join(model.id).join("过期.yaml").exists());
            let restored = created.activate(&directory, "default.yaml").unwrap();
            assert!(restored.create(&directory, "精准瞄准.YAML").is_err());
            assert_eq!(restored.settings.devices[model.id].profiles.len(), 2);
        }
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn profile_menu_operations_preserve_content_active_selection_and_existing_files() {
        let root = std::env::temp_dir().join(format!(
            "padnorm-profile-menu-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let settings_path = root.join("settings.yaml");
        let settings = Settings::load_at(&settings_path).unwrap();
        for model in crate::devices::gamepad::DEVICES {
            Profile::load_active(&root, &settings, model).unwrap();
            let original = Snapshot::read(&root, model).unwrap();
            let created = original.create(&root, "原件").unwrap();
            let mut edited = created.profile.clone();
            edited.layers[0]
                .binding_mut(model.buttons[0])
                .unwrap()
                .turbo = true;
            let saved = created.save(&root, &edited).unwrap();
            let content = format!(
                "# 保留注释和映射\n{}",
                fs::read_to_string(&saved.path).unwrap()
            );
            fs::write(&saved.path, &content).unwrap();
            let saved = Snapshot::read(&root, model).unwrap();
            let copied = saved.copy(&root, "原件.yaml").unwrap();
            assert_eq!(copied.path, saved.path);
            let copy_name = copied.settings.devices[model.id]
                .profiles
                .last()
                .unwrap()
                .clone();
            let copy_path = root.join(model.id).join(&copy_name);
            assert_eq!(fs::read_to_string(&copy_path).unwrap(), content);
            let copied_twice = copied.copy(&root, "原件.yaml").unwrap();
            assert_ne!(
                copied_twice.settings.devices[model.id]
                    .profiles
                    .last()
                    .unwrap(),
                &copy_name
            );
            assert_eq!(fs::read_to_string(&copy_path).unwrap(), content);
            let renamed = copied_twice.rename(&root, &copy_name, "副本改名").unwrap();
            assert_eq!(renamed.path, saved.path);
            assert!(!copy_path.exists());
            let renamed_path = root.join(model.id).join("副本改名.yaml");
            assert_eq!(fs::read_to_string(&renamed_path).unwrap(), content);
            let renamed = renamed.rename(&root, "原件.yaml", "Active").unwrap();
            assert_eq!(renamed.path, root.join(model.id).join("Active.yaml"));
            assert!(!saved.path.exists());
            let renamed = renamed.rename(&root, "Active.yaml", "ACTIVE").unwrap();
            assert_eq!(renamed.settings.devices[model.id].active, "ACTIVE.yaml");
            assert_eq!(fs::read_to_string(&renamed.path).unwrap(), content);
            let existing = root.join(model.id).join("未登记.yaml");
            fs::write(&existing, "不能覆盖").unwrap();
            let settings_text = fs::read_to_string(&settings_path).unwrap();
            for name in ["", "../越界", "CON", "default", "副本改名", "未登记"] {
                assert!(
                    renamed.rename(&root, "ACTIVE.yaml", name).is_err(),
                    "{name}"
                );
                assert_eq!(fs::read_to_string(&settings_path).unwrap(), settings_text);
                assert_eq!(fs::read_to_string(&renamed.path).unwrap(), content);
            }
            assert!(renamed.rename(&root, "default.yaml", "新默认").is_err());
            assert_eq!(fs::read_to_string(&existing).unwrap(), "不能覆盖");
            for name in ["../越界.yaml", "未登记.yaml"] {
                assert!(renamed.copy(&root, name).is_err());
                assert!(renamed.reset(&root, name).is_err());
            }
            let reset = renamed.reset(&root, "副本改名.yaml").unwrap();
            assert_eq!(reset.profile, edited);
            assert_eq!(
                Profile::read_at(&renamed_path, model).unwrap().1,
                Profile::for_device(model)
            );
            let reset = reset.reset(&root, "ACTIVE.yaml").unwrap();
            assert_eq!(reset.profile, Profile::for_device(model));
            assert!(renamed.rename(&root, "ACTIVE.yaml", "过期操作").is_err());
            assert!(renamed.copy(&root, "ACTIVE.yaml").is_err());
            assert!(!root.join(model.id).join("过期操作.yaml").exists());
            let copied_default = reset.copy(&root, "default.yaml").unwrap();
            assert_eq!(copied_default.path, reset.path);
            for (id, catalog) in &reset.settings.devices {
                if id != model.id {
                    assert_eq!(&copied_default.settings.devices[id], catalog);
                }
            }
        }
        assert!(root.starts_with(std::env::temp_dir()));
        fs::remove_dir_all(root).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn rename_rolls_back_when_settings_cannot_be_published_or_source_cannot_be_removed() {
        use std::os::windows::fs::OpenOptionsExt;
        let root = std::env::temp_dir().join(format!(
            "padnorm-rename-rollback-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let settings_path = root.join("settings.yaml");
        let settings = Settings::load_at(&settings_path).unwrap();
        Profile::load_active(&root, &settings, device()).unwrap();
        let saved = Snapshot::read(&root, device())
            .unwrap()
            .create(&root, "原件")
            .unwrap();
        let baseline = fs::read_to_string(&settings_path).unwrap();
        let content = fs::read_to_string(&saved.path).unwrap();
        for locked_path in [&settings_path, &saved.path] {
            let lock = fs::OpenOptions::new()
                .read(true)
                .share_mode(1)
                .open(locked_path)
                .unwrap();
            assert!(saved.rename(&root, "原件.yaml", "改名").is_err());
            assert_eq!(fs::read_to_string(&settings_path).unwrap(), baseline);
            assert_eq!(Snapshot::read(&root, device()).unwrap().path, saved.path);
            assert_eq!(fs::read_to_string(&saved.path).unwrap(), content);
            assert!(!root.join(device().id).join("改名.yaml").exists());
            drop(lock);
        }
        assert!(root.starts_with(std::env::temp_dir()));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn editor_save_and_switch_preserve_invalid_or_externally_changed_files() {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let directory =
            std::env::temp_dir().join(format!("padnorm-editor-{}-{unique}", std::process::id()));
        let settings_path = directory.join("settings.yaml");
        let mut settings = Settings::load_at(&settings_path).unwrap();
        Profile::load_active(&directory, &settings, device()).unwrap();
        let original = Snapshot::read(&directory, device()).unwrap();
        let mut edited = original.profile.clone();
        edited.layers[0]
            .binding_mut(DualSenseButton::Cross.into())
            .unwrap()
            .target = DualSenseButton::Circle.into();
        let saved = original.save(&directory, &edited).unwrap();
        assert_eq!(
            Snapshot::read(&directory, device()).unwrap().profile,
            edited
        );

        let mut invalid = edited.clone();
        invalid.layers[0].left_stick_mut().inner_deadzone =
            invalid.layers[0].left_stick().outer_deadzone;
        assert!(saved.save(&directory, &invalid).is_err());
        assert_eq!(fs::read_to_string(&saved.path).unwrap(), saved.profile_text);

        let external = format!("# 外部编辑\n{}", saved.profile_text);
        fs::write(&saved.path, &external).unwrap();
        assert!(
            saved
                .save(&directory, &Profile::for_device(device()))
                .is_err()
        );
        assert_eq!(fs::read_to_string(&saved.path).unwrap(), external);
        // 原子替换入口自身也必须拒绝过期原文，并清理未使用的临时文件。
        assert!(
            settings::save_file(&saved.path, "新内容", WriteMode::IfUnchanged("过期内容")).is_err()
        );
        assert_eq!(fs::read_to_string(&saved.path).unwrap(), external);
        assert_eq!(
            fs::read_dir(saved.path.parent().unwrap()).unwrap().count(),
            1
        );

        settings.debug = true;
        settings
            .devices
            .get_mut(device().id)
            .unwrap()
            .profiles
            .push("自定义.yaml".into());
        Settings::update_at(&settings_path, |current| {
            *current = settings.clone();
            Ok(())
        })
        .unwrap();
        let current = Snapshot::read(&directory, device()).unwrap();
        let settings_text = fs::read_to_string(&settings_path).unwrap();
        assert!(current.activate(&directory, "未登记.yaml").is_err());
        assert!(current.activate(&directory, "自定义.yaml").is_err());
        let custom = directory.join(device().id).join("自定义.yaml");
        fs::write(&custom, "buttons: [").unwrap();
        assert!(current.activate(&directory, "自定义.yaml").is_err());
        assert_eq!(fs::read_to_string(&settings_path).unwrap(), settings_text);

        fs::write(
            &custom,
            serde_saphyr::to_string(&Profile::for_device(device())).unwrap(),
        )
        .unwrap();
        let active = current.activate(&directory, "自定义.yaml").unwrap();
        assert_eq!(active.path, custom);
        assert!(active.settings.debug);
        assert_eq!(active.profile, Profile::for_device(device()));
        assert_eq!(Snapshot::read(&directory, device()).unwrap().path, custom);
        // 切换之后旧编辑基线不能再保存旧活动文件。
        assert!(
            current
                .save(&directory, &Profile::for_device(device()))
                .is_err()
        );
        assert_eq!(fs::read_to_string(&saved.path).unwrap(), external);
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn profile_index_commit_and_rollback_reject_stale_catalogs() {
        let root = std::env::temp_dir().join(format!(
            "padnorm-profile-index-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let path = root.join("settings.yaml");
        let settings = Settings::load_at(&path).unwrap();
        Profile::load_active(&root, &settings, device()).unwrap();
        let baseline = Snapshot::read(&root, device()).unwrap();
        let expected = baseline.settings.devices[device().id].clone();
        let mut first = baseline.clone();
        let mut second = baseline.clone();
        for (snapshot, name) in [(&mut first, "first.yaml"), (&mut second, "second.yaml")] {
            snapshot
                .settings
                .devices
                .get_mut(device().id)
                .unwrap()
                .profiles
                .push(name.into());
            settings::save_file(
                &root.join(device().id).join(name),
                &baseline.profile.to_yaml().unwrap(),
                WriteMode::CreateNew,
            )
            .unwrap();
        }
        // 两份快照均在提交前取得；第二次写入只能在写锁内发现基线已经变化。
        let applied = first.set_active(&root, "first.yaml", &expected).unwrap();
        let content = fs::read_to_string(&path).unwrap();
        assert!(second.set_active(&root, "second.yaml", &expected).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), content);
        assert_eq!(
            Settings::current_at(&path).unwrap().devices[device().id],
            applied.settings.devices[device().id]
        );
        let previous = applied.settings.devices[device().id].clone();
        let mut latest = previous.clone();
        latest.profiles.push("later.yaml".into());
        Settings::save_device_profiles_at(&path, device().id, &previous, latest.clone()).unwrap();
        // 删除失败后的回滚同样不能覆盖已经成功提交的后续修改。
        let content = fs::read_to_string(&path).unwrap();
        assert!(
            Settings::save_device_profiles_at(&path, device().id, &previous, expected).is_err()
        );
        assert_eq!(
            Settings::current_at(&path).unwrap().devices[device().id],
            latest
        );
        assert_eq!(fs::read_to_string(&path).unwrap(), content);
        assert!(root.starts_with(std::env::temp_dir()));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn editor_keeps_other_device_activation_when_saving_and_switching() {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let directory = std::env::temp_dir().join(format!(
            "padnorm-editor-models-{}-{unique}",
            std::process::id()
        ));
        let settings_path = directory.join("settings.yaml");
        let mut settings = Settings::load_at(&settings_path).unwrap();
        let edge = device();
        let standard = crate::devices::gamepad::find("dualsense_5").unwrap();
        for model in [edge, standard] {
            let (_, profile) = Profile::load_active(&directory, &settings, model).unwrap();
            settings
                .devices
                .get_mut(model.id)
                .unwrap()
                .profiles
                .push("custom.yaml".into());
            fs::write(
                directory.join(model.id).join("custom.yaml"),
                serde_saphyr::to_string(&profile).unwrap(),
            )
            .unwrap();
        }
        Settings::update_at(&settings_path, |current| {
            *current = settings.clone();
            Ok(())
        })
        .unwrap();

        let original = Snapshot::read(&directory, edge).unwrap();
        let mut edited = original.profile.clone();
        edited.layers[0]
            .binding_mut(DualSenseButton::Cross.into())
            .unwrap()
            .target = DualSenseButton::Circle.into();
        let other = Snapshot::read(&directory, standard)
            .unwrap()
            .activate(&directory, "custom.yaml")
            .unwrap();
        let saved = original.save(&directory, &edited).unwrap();
        assert_eq!(saved.settings.devices[standard.id].active, "custom.yaml");
        assert_eq!(Snapshot::read(&directory, edge).unwrap().profile, edited);
        assert_eq!(
            Snapshot::read(&directory, standard).unwrap().path,
            other.path
        );

        let other = other.activate(&directory, "default.yaml").unwrap();
        let activated = saved.activate(&directory, "custom.yaml").unwrap();
        assert_eq!(
            activated.settings.devices[standard.id].active,
            "default.yaml"
        );
        assert_eq!(activated.settings.devices[edge.id].active, "custom.yaml");
        assert_eq!(
            Snapshot::read(&directory, standard).unwrap().path,
            other.path
        );
        // 外部修改 settings.yaml 不改变应用内存；保存时覆盖未应用的索引。
        let mut settings = activated.settings.clone();
        settings
            .devices
            .get_mut(edge.id)
            .unwrap()
            .profiles
            .push("another.yaml".into());
        fs::write(
            &settings_path,
            format!(
                "# 外部编辑\n{}",
                serde_saphyr::to_string(&settings).unwrap()
            ),
        )
        .unwrap();
        let saved = activated.save(&directory, &edited).unwrap();
        let saved = saved.activate(&directory, "default.yaml").unwrap();
        assert!(
            !saved.settings.devices[edge.id]
                .profiles
                .contains(&"another.yaml".to_owned())
        );
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn yaml_roundtrip_and_invalid_profiles() {
        let profile = Profile::for_device(device());
        let yaml = serde_saphyr::to_string(&profile).unwrap();
        assert_eq!(parse(&yaml).unwrap(), profile);
        assert!(parse("").is_err());
        assert!(parse(&(yaml.clone() + "unknown: true\n")).is_err());
        let mut missing = profile.clone();
        ds_mut(&mut missing)
            .buttons
            .remove(&DualSenseButton::ALL[0]);
        assert!(parse(&serde_saphyr::to_string(&missing).unwrap()).is_err());
        let mut invalid = profile;
        invalid.layers[0].left_stick_mut().inner_deadzone =
            invalid.layers[0].left_stick().outer_deadzone;
        assert!(parse(&serde_saphyr::to_string(&invalid).unwrap()).is_err());
        assert!(
            parse(&yaml.replace(
                "  cross:",
                "  cross: {target: {dualsense: circle}}\n  cross:"
            ))
            .is_err()
        );
    }

    #[test]
    fn device_capabilities_reject_unsupported_sources_and_targets() {
        let edge = device();
        let standard = crate::devices::gamepad::find("dualsense_5").unwrap();
        let profile = Profile::for_device(standard);
        assert_eq!(ds(&profile).buttons.len(), 18);
        assert!(!ds(&profile).buttons.contains_key(&DualSenseButton::LeftFn));
        let yaml = serde_saphyr::to_string(&profile).unwrap();
        assert_eq!(Profile::parse_for_device(&yaml, standard).unwrap(), profile);
        assert!(Profile::parse_for_device(&yaml, edge).is_err());
        let edge_yaml = serde_saphyr::to_string(&Profile::for_device(edge)).unwrap();
        assert!(Profile::parse_for_device(&edge_yaml, standard).is_err());

        for button in [
            DualSenseButton::LeftFn,
            DualSenseButton::RightFn,
            DualSenseButton::LeftBack,
            DualSenseButton::RightBack,
        ] {
            let mut invalid = profile.clone();
            invalid.layers[0]
                .binding_mut(DualSenseButton::Cross.into())
                .unwrap()
                .target = button.into();
            assert!(invalid.validate_for_device(standard).is_err());
            let mut invalid = profile.clone();
            ds_mut(&mut invalid)
                .buttons
                .insert(button, ButtonBinding::identity(DualSenseButton::Cross));
            assert!(invalid.validate_for_device(standard).is_err());
        }
    }

    #[test]
    fn touchpad_requires_explicit_regions_and_rejects_legacy_sources() {
        let profile = Profile::for_device(device());
        let yaml = serde_saphyr::to_string(&profile).unwrap();
        let legacy_entry =
            "buttons:\n  touchpad_click:\n    target:\n      dualsense: cross\n    toggle: true\n";
        let mixed = yaml.replacen("buttons:\n", legacy_entry, 1);
        assert!(parse(&mixed).is_err());
        let missing = &yaml[..yaml.find("touchpad:\n").unwrap()];
        assert!(parse(missing).is_err());
        let legacy = missing.replacen("buttons:\n", legacy_entry, 1);
        assert!(parse(&legacy).is_err());

        let standard = crate::devices::gamepad::find("dualsense_5").unwrap();
        let mut invalid = Profile::for_device(standard);
        invalid.layers[0].touchpad_mut().unwrap().left.touch =
            Some(ButtonBinding::identity(DualSenseButton::LeftFn));
        assert!(invalid.validate_for_device(standard).is_err());
        invalid.layers[0].touchpad_mut().unwrap().left.touch = Some(ButtonBinding {
            turbo_interval_ms: 1,
            ..ButtonBinding::identity(DualSenseButton::Cross)
        });
        assert!(invalid.validate_for_device(standard).is_err());
    }

    #[test]
    fn file_creation_reload_recovery_and_no_overwrite() {
        use std::sync::{
            atomic::{AtomicBool, Ordering},
            mpsc,
        };
        static STOP: AtomicBool = AtomicBool::new(false);
        struct StopOnDrop;
        impl Drop for StopOnDrop {
            fn drop(&mut self) {
                STOP.store(true, Ordering::Relaxed);
            }
        }
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let directory =
            std::env::temp_dir().join(format!("padnorm-mapping-{}-{unique}", std::process::id()));
        let settings_path = directory.join("settings.yaml");
        let mut settings = Settings::load_at(&settings_path).unwrap();
        let (path, initial) = Profile::load_active(&directory, &settings, device()).unwrap();
        assert_eq!(path, directory.join("dualsense_edge/default.yaml"));
        assert_eq!(initial, Profile::for_device(device()));
        let original = fs::read_to_string(&path).unwrap();
        Profile::load_active(&directory, &settings, device()).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), original);
        let other = crate::devices::gamepad::find("dualsense_5").unwrap();
        let (other_path, _) = Profile::load_active(&directory, &settings, other).unwrap();
        // 启动时损坏的未连接型号没有初始配置，也必须在修复后参与热加载。
        fs::write(&other_path, "buttons: [").unwrap();
        STOP.store(false, Ordering::Relaxed);
        thread::scope(|scope| {
            let _stop = StopOnDrop;
            let (sender, receiver) = mpsc::channel();
            let errors = std::cell::RefCell::new(Vec::new());
            let receive_profile =
                |timeout: Duration| -> Result<DeviceProfile, mpsc::RecvTimeoutError> {
                    let deadline = std::time::Instant::now() + timeout;
                    loop {
                        match receiver.recv_timeout(
                            deadline.saturating_duration_since(std::time::Instant::now()),
                        )? {
                            Update::Profile(profile) => return Ok(*profile),
                            Update::Persistence => continue,
                            Update::Error { device, error } => {
                                errors.borrow_mut().push((device, error))
                            }
                        }
                    }
                };
            let watched = directory.clone();
            scope.spawn(move || {
                watch(
                    watched,
                    vec![DeviceProfile {
                        device: device(),
                        profile: initial,
                    }],
                    sender,
                    || STOP.load(Ordering::Relaxed),
                )
            });
            // 一种型号的损坏配置不能阻止另一种型号继续更新。
            let mut changed = Profile::for_device(device());
            changed.layers[0]
                .binding_mut(DualSenseButton::Cross.into())
                .unwrap()
                .target = DualSenseButton::Circle.into();
            let yaml = serde_saphyr::to_string(&changed).unwrap();
            fs::write(&path, &yaml).unwrap();
            let applied = receive_profile(Duration::from_secs(3)).unwrap();
            assert_eq!(applied.device.id, device().id);
            assert_eq!(applied.profile, changed);
            // 持久列表的新增和移除都必须通知设备线程，不能只观察全局开关。
            for remembered in [true, false] {
                Settings::save_controller_state_at(&settings_path, |state| {
                    if remembered {
                        state
                            .mapped
                            .insert("offline-controller".into(), vec!["HID\\offline".into()]);
                    } else {
                        state.mapped.remove("offline-controller");
                    }
                })
                .unwrap();
                let deadline = std::time::Instant::now() + Duration::from_secs(3);
                loop {
                    if matches!(
                        receiver
                            .recv_timeout(
                                deadline.saturating_duration_since(std::time::Instant::now())
                            )
                            .unwrap(),
                        Update::Persistence
                    ) {
                        break;
                    }
                }
            }
            let mut mapper = Mapper::new(applied.profile);
            let mut bytes = [0; 64];
            bytes[0] = 1;
            bytes[8] = 0x28;
            let input = DualSenseInputReport::from_bytes(bytes).unwrap();
            assert_eq!(apply(&mut mapper, &input).as_bytes()[8], 0x48);
            fs::write(&path, "buttons: [").unwrap();
            assert!(receive_profile(Duration::from_millis(600)).is_err());
            assert!(
                errors
                    .borrow()
                    .iter()
                    .any(|(id, error)| *id == Some(device().id) && error.is_some())
            );
            let reported_errors = errors.borrow().len();
            assert!(receive_profile(Duration::from_millis(300)).is_err());
            assert_eq!(errors.borrow().len(), reported_errors);
            assert!(Profile::load_active(&directory, &settings, device()).is_err());
            assert_eq!(fs::read_to_string(&path).unwrap(), "buttons: [");
            assert_eq!(apply(&mut mapper, &input).as_bytes()[8], 0x48);
            fs::write(&path, format!("# 只改注释\n{yaml}")).unwrap();
            assert!(receive_profile(Duration::from_millis(600)).is_err());
            assert!(
                errors
                    .borrow()
                    .iter()
                    .any(|(id, error)| *id == Some(device().id) && error.is_none())
            );

            // 激活同内容的另一文件不重置状态，随后只观察新文件。
            let alternate = directory.join("dualsense_edge/自定义.yaml");
            fs::write(&alternate, &yaml).unwrap();
            let catalog = settings.devices.get_mut(device().id).unwrap();
            catalog.profiles.push("自定义.yaml".into());
            catalog.active = "自定义.yaml".into();
            Settings::update_at(&settings_path, |current| {
                *current = settings.clone();
                Ok(())
            })
            .unwrap();
            assert!(receive_profile(Duration::from_millis(600)).is_err());
            fs::write(&path, &original).unwrap();
            assert!(receive_profile(Duration::from_millis(600)).is_err());

            // 切换目标缺失、无效或目录索引无效时均保留当前输出，不自动造直通配置。
            fs::remove_file(&alternate).unwrap();
            assert!(receive_profile(Duration::from_millis(600)).is_err());
            assert!(!alternate.exists());
            assert!(Profile::load_active(&directory, &settings, device()).is_err());
            assert!(!alternate.exists());
            fs::write(&alternate, "buttons: [").unwrap();
            assert!(receive_profile(Duration::from_millis(600)).is_err());
            assert_eq!(apply(&mut mapper, &input).as_bytes()[8], 0x48);
            fs::write(&settings_path, "devices: [").unwrap();
            fs::write(&alternate, &original).unwrap();
            // 外部损坏的全局设置不能阻断仍有效的映射配置恢复。
            let restored = receive_profile(Duration::from_secs(3)).unwrap();
            assert!(
                !errors
                    .borrow()
                    .iter()
                    .any(|(id, error)| id.is_none() && error.is_some())
            );
            assert_eq!(restored.device.id, device().id);
            mapper.replace(restored.profile);
            assert_eq!(apply(&mut mapper, &input), input);

            // 改激活项会切换到已有配置；原文件恢复后仍可再次选回。
            fs::write(&path, &yaml).unwrap();
            settings.devices.get_mut(device().id).unwrap().active = "default.yaml".into();
            Settings::update_at(&settings_path, |current| {
                *current = settings.clone();
                Ok(())
            })
            .unwrap();
            mapper.replace(receive_profile(Duration::from_secs(3)).unwrap().profile);
            assert_eq!(apply(&mut mapper, &input).as_bytes()[8], 0x48);
            let mut other_profile = Profile::for_device(other);
            other_profile.layers[0]
                .binding_mut(DualSenseButton::Square.into())
                .unwrap()
                .target = DualSenseButton::Circle.into();
            fs::write(
                &other_path,
                serde_saphyr::to_string(&other_profile).unwrap(),
            )
            .unwrap();
            let other_update = receive_profile(Duration::from_secs(3)).unwrap();
            assert_eq!(other_update.device.id, other.id);
            assert_eq!(other_update.profile, other_profile);
            assert_eq!(apply(&mut mapper, &input).as_bytes()[8], 0x48);
        });
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn active_profiles_and_device_directories_stay_separate() {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let directory =
            std::env::temp_dir().join(format!("padnorm-catalog-{}-{unique}", std::process::id()));
        let mut settings = Settings::load_at(&directory.join("settings.yaml")).unwrap();
        let mut custom = Profile::for_device(device());
        custom.layers[0]
            .binding_mut(DualSenseButton::Cross.into())
            .unwrap()
            .target = DualSenseButton::Circle.into();
        let yaml = format!(
            "# 自定义映射\n{}",
            serde_saphyr::to_string(&custom).unwrap()
        );
        let alternate = directory.join("dualsense_edge/custom.yaml");
        crate::settings::create_if_missing(&alternate, &yaml).unwrap();
        let catalog = settings.devices.get_mut(device().id).unwrap();
        catalog.profiles.push("custom.yaml".into());
        catalog.active = "custom.yaml".into();
        assert_eq!(
            Profile::load_active(&directory, &settings, device())
                .unwrap()
                .1,
            custom
        );
        assert!(!directory.join("dualsense_edge/default.yaml").exists());
        // 其他设备的同名配置保持独立，不由 Edge 后端解析或创建。
        settings
            .devices
            .insert("xbox_one".into(), Default::default());
        let xbox = directory.join("xbox_one/default.yaml");
        crate::settings::create_if_missing(&xbox, "xbox: independent").unwrap();
        settings
            .devices
            .insert("dualsense_5".into(), Default::default());
        assert_eq!(
            Profile::load_active(&directory, &settings, device())
                .unwrap()
                .1,
            custom
        );
        assert_eq!(fs::read_to_string(&xbox).unwrap(), "xbox: independent");
        assert!(!directory.join("dualsense_5").exists());

        settings.devices.get_mut(device().id).unwrap().active = "default.yaml".into();
        let (path, default) = Profile::load_active(&directory, &settings, device()).unwrap();
        assert_eq!(path, directory.join("dualsense_edge/default.yaml"));
        assert_eq!(default, Profile::for_device(device()));
        assert_eq!(fs::read_to_string(&alternate).unwrap(), yaml);
        fs::write(
            directory.join("settings.yaml"),
            serde_saphyr::to_string(&settings).unwrap(),
        )
        .unwrap();
        let standard = crate::devices::gamepad::find("dualsense_5").unwrap();
        let (standard_path, standard_profile) =
            Profile::load_active(&directory, &settings, standard).unwrap();
        assert_eq!(standard_path, directory.join("dualsense_5/default.yaml"));
        assert_eq!(ds(&standard_profile).buttons.len(), 18);
        let edge_before = fs::read_to_string(&path).unwrap();
        let snapshot = Snapshot::read(&directory, standard).unwrap();
        let mut standard_edited = snapshot.profile.clone();
        standard_edited.layers[0]
            .binding_mut(DualSenseButton::Cross.into())
            .unwrap()
            .target = DualSenseButton::Square.into();
        snapshot.save(&directory, &standard_edited).unwrap();
        assert_eq!(
            Snapshot::read(&directory, standard).unwrap().profile,
            standard_edited
        );
        assert_eq!(fs::read_to_string(&path).unwrap(), edge_before);
        fs::remove_dir_all(directory).unwrap();
    }
}

#[cfg(test)]
mod shift_tests {
    use crate::{
        devices::gamepad::{
            self, DeviceDefinition, InputReport,
            sony::dualsense::{InputReport as DualSenseInputReport, buttons},
            xbox::InputReport as XboxInputReport,
        },
        mapping::{
            ButtonBinding, GamepadButton, Mapper, Profile, Target,
            dualsense::Button as DualSenseButton, keyboard::Key as KeyboardKey,
            mouse::Action as MouseAction, system::Button as SystemButton,
            xbox::Button as XboxButton,
        },
    };

    fn sources(device: &DeviceDefinition) -> [GamepadButton; 3] {
        if device.is_xbox() {
            [
                XboxButton::Lb.into(),
                XboxButton::Rb.into(),
                XboxButton::A.into(),
            ]
        } else {
            [
                DualSenseButton::L1.into(),
                DualSenseButton::R1.into(),
                DualSenseButton::Cross.into(),
            ]
        }
    }

    fn input(device: &DeviceDefinition, down: [bool; 3]) -> InputReport {
        if device.is_xbox() {
            InputReport::Xbox(XboxInputReport {
                buttons: down
                    .into_iter()
                    .zip([0x0100, 0x0200, 0x1000])
                    .filter_map(|(down, mask)| down.then_some(mask))
                    .sum(),
                ..XboxInputReport::default()
            })
        } else {
            let mut bytes = [0; 64];
            bytes[0] = 1;
            bytes[1..5].fill(128);
            bytes[8] = 8;
            bytes[33] = 0x80;
            bytes[37] = 0x80;
            let mut report = DualSenseInputReport::from_bytes(bytes).unwrap();
            buttons::shoulder::l1::set(&mut report, down[0]);
            buttons::shoulder::r1::set(&mut report, down[1]);
            buttons::face::cross::set(&mut report, down[2]);
            InputReport::DualSense(report)
        }
    }

    fn profile(device: &DeviceDefinition, toggle: bool) -> Profile {
        let mut profile = Profile::for_device(device);
        let [first, second, output] = sources(device);
        *profile.layers[0].binding_mut(first).unwrap() = ButtonBinding {
            toggle,
            ..ButtonBinding::identity(Target::System {
                system: SystemButton::Shift1,
            })
        };
        profile.layers[1].binding_mut(second).unwrap().target = Target::System {
            system: SystemButton::Shift2,
        };
        for (layer, target) in [
            Target::Keyboard {
                keyboard: KeyboardKey::W,
            },
            Target::Keyboard {
                keyboard: KeyboardKey::E,
            },
            Target::Mouse {
                mouse: MouseAction::Left,
            },
            Target::Keyboard {
                keyboard: KeyboardKey::R,
            },
        ]
        .into_iter()
        .enumerate()
        {
            profile.layers[layer].binding_mut(output).unwrap().target = target;
        }
        profile.validate_for_device(device).unwrap();
        profile
    }

    fn assert_output(mapper: &Mapper, layer: usize) {
        for (index, key) in [KeyboardKey::W, KeyboardKey::E, KeyboardKey::R]
            .into_iter()
            .enumerate()
        {
            let expected = [0, 1, 3][index] == layer;
            assert_eq!(
                mapper.keyboard_state().pressed(key),
                expected,
                "layer={layer}, key={key:?}"
            );
        }
        assert_eq!(mapper.mouse_state().pressed(MouseAction::Left), layer == 2);
    }

    #[test]
    fn nested_shifts_release_in_both_orders_and_release_old_outputs() {
        for device in gamepad::DEVICES {
            for release_parent_first in [false, true] {
                let mut mapper = Mapper::new(profile(device, false));
                mapper.apply(&input(device, [false, false, true]));
                assert_output(&mapper, 0);
                mapper.apply(&input(device, [true, false, true]));
                assert_output(&mapper, 1);
                mapper.apply(&input(device, [true, true, true]));
                assert_output(&mapper, 2);
                mapper.apply(&input(
                    device,
                    [!release_parent_first, release_parent_first, true],
                ));
                assert_output(&mapper, if release_parent_first { 2 } else { 1 });
                mapper.apply(&input(device, [false, false, true]));
                assert_output(&mapper, 0);
            }
        }
    }

    #[test]
    fn toggle_shift_can_be_released_from_another_layer_and_shift0_is_temporary() {
        for device in gamepad::DEVICES {
            let mut profile = profile(device, true);
            profile.layers[1]
                .binding_mut(sources(device)[1])
                .unwrap()
                .target = Target::System {
                system: SystemButton::Shift0,
            };
            let mut mapper = Mapper::new(profile);
            mapper.apply(&input(device, [true, false, true]));
            mapper.apply(&input(device, [false, false, true]));
            assert_output(&mapper, 1);
            mapper.apply(&input(device, [false, true, true]));
            assert_output(&mapper, 0);
            mapper.apply(&input(device, [false, false, true]));
            assert_output(&mapper, 1);
            mapper.apply(&input(device, [true, false, true]));
            assert_output(&mapper, 0);
            mapper.apply(&input(device, [false, false, true]));
            assert_output(&mapper, 0);
        }
    }

    #[test]
    fn shift_edges_use_one_layer_and_reload_does_not_reactivate_held_shift() {
        for device in gamepad::DEVICES {
            let profile = profile(device, false);
            let mut mapper = Mapper::new(profile.clone());
            mapper.apply(&input(device, [true, true, true]));
            assert_output(&mapper, 1);
            mapper.apply(&input(device, [true, true, true]));
            assert_output(&mapper, 1);
            mapper.apply(&input(device, [true, false, true]));
            mapper.apply(&input(device, [true, true, true]));
            assert_output(&mapper, 2);
            mapper.replace(profile);
            assert!(!mapper.keyboard_state().pressed(KeyboardKey::E));
            assert!(!mapper.mouse_state().pressed(MouseAction::Left));
            mapper.apply(&input(device, [true, true, true]));
            assert_output(&mapper, 0);
            mapper.apply(&input(device, [false, false, true]));
            mapper.apply(&input(device, [true, false, true]));
            assert_output(&mapper, 1);
        }
    }

    #[test]
    fn entering_a_layer_preserves_new_toggle_edges_but_does_not_replay_held_keys() {
        for device in gamepad::DEVICES {
            for held_before_shift in [false, true] {
                let mut profile = profile(device, false);
                profile.layers[1]
                    .binding_mut(sources(device)[2])
                    .unwrap()
                    .toggle = true;
                let mut mapper = Mapper::new(profile);
                mapper.apply(&input(device, [false, false, held_before_shift]));
                mapper.apply(&input(device, [true, false, true]));
                assert_eq!(
                    mapper.keyboard_state().pressed(KeyboardKey::E),
                    !held_before_shift
                );
                assert!(!mapper.keyboard_state().pressed(KeyboardKey::W));
                mapper.apply(&input(device, [true, false, false]));
                assert_eq!(
                    mapper.keyboard_state().pressed(KeyboardKey::E),
                    !held_before_shift
                );
                mapper.apply(&input(device, [false, false, false]));
                assert!(!mapper.keyboard_state().pressed(KeyboardKey::E));
            }
        }
    }

    #[test]
    fn captured_trigger_uses_its_origin_threshold_and_never_leaks_analog_output() {
        use crate::plugins::{InputAdapter, Registry};
        use padnorm_plugin_api::{ButtonState, Trigger};
        let mut registry = Registry::default();
        registry.register(serde_saphyr::from_str("id: trigger_probe\nguid: 019b6bae-8fc4-49c9-aef2-2e392d022e7e\nname: {en: 扳机探针}\ntriggers: [{id: captured, name: {en: 系统扳机}}, {id: other, name: {en: 普通扳机}}]\n").unwrap()).unwrap();
        for device in gamepad::DEVICES {
            for side in 0..2 {
                let mut profile = profile(device, false);
                let trigger = if device.is_xbox() {
                    [XboxButton::Lt, XboxButton::Rt][side].into()
                } else {
                    [DualSenseButton::L2, DualSenseButton::R2][side].into()
                };
                profile.layers[0].binding_mut(trigger).unwrap().target = Target::System {
                    system: SystemButton::Shift1,
                };
                if side == 0 {
                    profile.layers[0].left_trigger_mut().actuation = Some(20.0);
                    profile.layers[1].left_trigger_mut().actuation = Some(80.0);
                } else {
                    profile.layers[0].right_trigger_mut().actuation = Some(20.0);
                    profile.layers[1].right_trigger_mut().actuation = Some(80.0);
                }
                profile.layers[1].left_trigger_mut().plugin = Some(registry.triggers()[side]);
                profile.layers[1].right_trigger_mut().plugin = Some(registry.triggers()[1 - side]);
                let mut mapper = Mapper::new(profile);
                for (travel, layer) in [(255, 1), (128, 1), (100, 1), (0, 0)] {
                    let mut input = input(device, [false, false, true]);
                    let mut values = [17; 2];
                    values[side] = travel;
                    match &mut input {
                        InputReport::DualSense(input) => {
                            input.as_bytes_mut()[5..7].copy_from_slice(&values);
                            if side == 0 {
                                buttons::shoulder::l2::set(input, travel != 0);
                            } else {
                                buttons::shoulder::r2::set(input, travel != 0);
                            }
                        }
                        InputReport::Xbox(input) => {
                            input.left_trigger = values[0];
                            input.right_trigger = values[1];
                        }
                    }
                    let output = mapper.apply(&input);
                    assert_output(&mapper, layer);
                    let values = match output {
                        InputReport::DualSense(output) => {
                            [output.as_bytes()[5], output.as_bytes()[6]]
                        }
                        InputReport::Xbox(output) => [output.left_trigger, output.right_trigger],
                    };
                    assert_eq!(values[side], 0);
                    assert_eq!(values[1 - side], 17);
                    if layer == 1 {
                        let raw = match &input {
                            InputReport::DualSense(input) => input.plugin_input(device.id).unwrap(),
                            InputReport::Xbox(input) => input.plugin_input(device.id).unwrap(),
                        };
                        let frames = mapper.plugin_inputs(raw.clone(), &registry);
                        assert_eq!(frames[0].raw, raw);
                        assert_eq!(
                            frames[0].raw.triggers[&[Trigger::Left, Trigger::Right][side]].value,
                            travel
                        );
                        assert_eq!(
                            frames[0].controls.triggers["captured"],
                            ButtonState::default(),
                            "{} 第{}个扳机不应向插件泄漏Shift输入",
                            device.id,
                            side
                        );
                        assert_eq!(
                            frames[0].controls.triggers["other"],
                            ButtonState {
                                pressed: false,
                                value: 17
                            }
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn nested_shift_release_stays_consumed_when_plugin_outputs_are_remixed() {
        for device in gamepad::DEVICES {
            for side in 0..2 {
                let mut profile = Profile::for_device(device);
                profile.layers[0]
                    .binding_mut(sources(device)[2])
                    .unwrap()
                    .target = Target::System {
                    system: SystemButton::Shift1,
                };
                let trigger = if device.is_xbox() {
                    [XboxButton::Lt, XboxButton::Rt][side].into()
                } else {
                    [DualSenseButton::L2, DualSenseButton::R2][side].into()
                };
                profile.layers[1].binding_mut(trigger).unwrap().target = Target::System {
                    system: SystemButton::Shift2,
                };
                if side == 0 {
                    profile.layers[1].left_trigger_mut().actuation = Some(20.0);
                } else {
                    profile.layers[1].right_trigger_mut().actuation = Some(20.0);
                }
                let value = |report: InputReport| match report {
                    InputReport::DualSense(report) => report.as_bytes()[5 + side],
                    InputReport::Xbox(report) => [report.left_trigger, report.right_trigger][side],
                };
                let mut mapper = Mapper::new(profile);
                for (parent, travel) in [(true, 0), (true, 255), (false, 255), (false, 40)] {
                    let mut report = input(device, [false, false, parent]);
                    match &mut report {
                        InputReport::DualSense(report) => {
                            report.as_bytes_mut()[5 + side] = travel;
                            if side == 0 {
                                buttons::shoulder::l2::set(report, travel != 0);
                            } else {
                                buttons::shoulder::r2::set(report, travel != 0);
                            }
                        }
                        InputReport::Xbox(report) => {
                            if side == 0 {
                                report.left_trigger = travel;
                            } else {
                                report.right_trigger = travel;
                            }
                        }
                    }
                    assert_eq!(value(mapper.apply(&report)), 0);
                    let reset = mapper.take_plugin_reset();
                    if reset {
                        mapper.set_plugin_outputs(vec![]);
                        assert_eq!(value(mapper.remix()), 0);
                    }
                    if travel == 40 {
                        assert!(reset);
                        assert_eq!(mapper.shifts.layer, 0);
                        for _ in 0..3 {
                            assert_eq!(value(mapper.remix()), 0, "{} side={side}", device.id);
                            assert_eq!(mapper.output.triggers[side], (0, false));
                        }
                        // 下一份实体报告即使字节相同，也应重新计算消费结果。
                        assert_eq!(value(mapper.apply(&report)), 40);
                    }
                }
            }
        }
    }

    #[test]
    fn captured_touch_remains_consumed_in_an_unmapped_layer() {
        for device in gamepad::DEVICES.iter().filter(|device| !device.is_xbox()) {
            let mut profile = profile(device, false);
            profile.layers[0].touchpad_mut().unwrap().left.touch =
                Some(ButtonBinding::identity(Target::System {
                    system: SystemButton::Shift1,
                }));
            let mut mapper = Mapper::new(profile);
            let InputReport::DualSense(mut report) = input(device, [false, false, true]) else {
                unreachable!()
            };
            report.as_bytes_mut()[33] = 0;
            report.as_bytes_mut()[34] = 100;
            for _ in 0..2 {
                let InputReport::DualSense(output) = mapper.apply(&InputReport::DualSense(report))
                else {
                    unreachable!()
                };
                assert_output(&mapper, 1);
                assert_eq!(output.as_bytes()[33] & 0x80, 0x80);
            }
            report.as_bytes_mut()[33] = 0x80;
            mapper.apply(&InputReport::DualSense(report));
            assert_output(&mapper, 0);
        }
    }

    #[test]
    fn reload_keeps_the_last_touch_region_while_click_remains_held() {
        for device in gamepad::DEVICES.iter().filter(|device| !device.is_xbox()) {
            let mut profile = profile(device, false);
            profile.layers[0].touchpad_mut().unwrap().left.press =
                Some(ButtonBinding::identity(Target::Keyboard {
                    keyboard: KeyboardKey::W,
                }));
            let mut mapper = Mapper::new(profile.clone());
            let InputReport::DualSense(mut report) = input(device, [false; 3]) else {
                unreachable!()
            };
            report.as_bytes_mut()[33] = 0;
            report.as_bytes_mut()[34] = 100;
            buttons::system::touchpad_click::set(&mut report, true);
            mapper.apply(&InputReport::DualSense(report));
            report.as_bytes_mut()[33] = 0x80;
            mapper.apply(&InputReport::DualSense(report));
            mapper.replace(profile);
            assert!(!mapper.keyboard_state().pressed(KeyboardKey::W));
            let InputReport::DualSense(output) = mapper.apply(&InputReport::DualSense(report))
            else {
                unreachable!()
            };
            assert!(mapper.keyboard_state().pressed(KeyboardKey::W));
            assert!(!buttons::system::touchpad_click::pressed(&output));
        }
    }
}

// 跨设备绑定、触发行为与配置往返的集成验证，集中在公共映射层。
