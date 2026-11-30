//! 已应用设置与映射文件快照、映射文件冲突检查及后台热加载。

use std::borrow::Cow;
use std::fs;
use std::io;
use std::path::Path;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicU64;
use std::sync::atomic::Ordering;
use std::sync::mpsc::Sender;
use std::time::Duration;
use std::time::Instant;

use super::store::SETTINGS_WRITE;
use crate::files::io::WriteMode;
use crate::files::io::create_if_missing;
use crate::files::io::read_text;
use crate::files::io::repair_file;
use crate::files::io::save_config;
use crate::files::io::save_file;
use crate::i18n::display::error_at;
use crate::i18n::message;
use crate::mapping::gamepad::device::models::DeviceDefinition;
use crate::settings::DeviceProfiles;
use crate::settings::Settings;
use crate::settings::is_default_profile;
use crate::settings::profile::Profile;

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

pub(super) fn read_at(path: &Path, device: &DeviceDefinition) -> io::Result<(String, Profile)> {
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

/// 热加载修复内容依次采用同路径上次原文、已应用配置、抢救结果或设备默认。
fn repair_content(
    device: &DeviceDefinition,
    path: &Path,
    text: &str,
    previous: Option<(&Path, &str)>,
    current: Option<&Profile>,
) -> io::Result<String> {
    if let Some((_, previous)) = previous.filter(|(previous_path, _)| *previous_path == path) {
        return Ok(previous.to_owned());
    }
    let content = match current {
        Some(profile) => profile.to_yaml(),
        None => Profile::repair(text, device)
            .unwrap_or_else(|_| Profile::for_device(device))
            .to_yaml(),
    };
    content.map_err(|error| error_at(path, error))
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

    pub(crate) fn copy(&self, directory: &Path, source: &str) -> io::Result<Self> {
        let current = self.check_current(directory)?;
        let path = current.profile_path(directory, source)?;
        let content = current.profile_text(&path)?;
        let base = message::profile_copy_name(&(&source[..source.len() - 5]));
        let name = current.available_profile_name(directory, &base);
        current.create_profile(directory, &name, &content, None)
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
        let previous = current.settings.devices[self.device.id].clone();
        let catalog = current
            .settings
            .devices
            .get_mut(self.device.id)
            .expect("有效设置包含当前设备的配置目录");
        *catalog
            .profiles
            .iter_mut()
            .find(|item| item.as_str() == source)
            .expect("待重命名的配置已登记") = name.clone();
        if catalog.active == source {
            catalog.active = name.clone();
        }
        let active = catalog.active.clone();
        current.settings.validate()?;
        let content = current.profile_text(&source_path)?;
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
        let previous_catalog = current.settings.devices[self.device.id].clone();
        let catalog = current
            .settings
            .devices
            .get_mut(self.device.id)
            .expect("有效设置包含当前设备的配置目录");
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
    pub(super) fn check_current(&self, directory: &Path) -> io::Result<Baseline<'_>> {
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

    /// 供 watch 比对内存基线是否变化；经此方法暴露比较所需，不直接公开私有原文字段。
    #[cfg(test)]
    fn fingerprint(&self) -> (PathBuf, String, DeviceProfiles) {
        (
            self.path.clone(),
            self.profile_text.clone(),
            self.settings.devices[self.device.id].clone(),
        )
    }
}

/// 目录操作的已检查基线；提交激活项时才解析目标文件。
#[derive(Clone)]
pub(super) struct Baseline<'a> {
    snapshot: &'a Snapshot,
    settings: Settings,
}

impl<'a> Baseline<'a> {
    /// 激活配置原文已核对；其他配置单独读取并校验。
    pub(super) fn profile_text(&self, path: &Path) -> io::Result<Cow<'a, str>> {
        if path == self.snapshot.path {
            return Ok(Cow::Borrowed(&self.snapshot.profile_text));
        }
        read_at(path, self.snapshot.device).map(|(text, _)| Cow::Owned(text))
    }

    pub(super) fn available_profile_name(&self, directory: &Path, base: &str) -> String {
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

    pub(super) fn create_profile(
        mut self,
        directory: &Path,
        name: &str,
        content: &str,
        activate: Option<Profile>,
    ) -> io::Result<Snapshot> {
        let name = profile_filename(name)?;
        let device = self.snapshot.device;
        let expected = self.settings.devices[device.id].clone();
        self.settings
            .devices
            .get_mut(device.id)
            .expect("有效设置包含当前设备的配置目录")
            .profiles
            .push(name.clone());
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

    pub(super) fn profile_path(&self, directory: &Path, name: &str) -> io::Result<PathBuf> {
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

    pub(super) fn set_active(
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
        let catalog = self
            .settings
            .devices
            .get_mut(device.id)
            .expect("有效设置包含当前设备的配置目录");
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

/// 配置始终携带所属型号，避免切换界面或热加载时应用到另一种设备。
#[derive(Clone, Debug)]
pub(crate) struct DeviceProfile {
    pub(crate) device: &'static DeviceDefinition,
    pub(crate) profile: Profile,
}

/// 配置更新通道；读错误改经 messages 原生弹窗投递，不再占用此通道。
#[derive(Clone, Debug)]
pub(crate) enum Update {
    Persistence,
    Profile(Box<DeviceProfile>),
}

struct ProfileWatch {
    device: &'static DeviceDefinition,
    current: Option<Arc<Snapshot>>,
    error: Option<String>,
}

impl ProfileWatch {
    fn seed(
        device: &'static DeviceDefinition,
        settings: &Settings,
        loaded: io::Result<LoadedProfile>,
    ) -> Self {
        let mut error = None;
        let current = match loaded {
            Ok(loaded) => Some(Arc::new(Snapshot {
                device: loaded.device,
                path: loaded.path,
                profile: loaded.profile,
                profile_text: loaded.text,
                settings: settings.clone(),
            })),
            Err(err) => {
                report_reload_error(&mut error, Some(err), Some(device.id));
                None
            }
        };
        Self {
            device,
            current,
            error,
        }
    }

    fn read(&self, directory: &Path, settings: &Settings) -> io::Result<Option<Snapshot>> {
        let device = self.device;
        let path = settings.active_profile_path(directory, device.id)?;
        let text = read_text(&path)?;
        let unchanged = |text: &str| {
            self.current.as_ref().is_some_and(|current| {
                current.path == path
                    && current.profile_text == text
                    && current.settings.devices[device.id] == settings.devices[device.id]
            })
        };
        if unchanged(&text) {
            return Ok(None);
        }
        let (profile_text, profile) = if let Some(current) = self
            .current
            .as_ref()
            .filter(|current| current.profile_text == text)
        {
            (text, current.profile.clone())
        } else {
            match parse_at(&path, &text, device) {
                Ok(profile) => (text, profile),
                Err(_) => {
                    let last_good = repair_content(
                        device,
                        &path,
                        &text,
                        self.current
                            .as_ref()
                            .map(|current| (current.path.as_path(), current.profile_text.as_str())),
                        self.current.as_ref().map(|current| &current.profile),
                    )?;
                    repair_profile(&path, &text, &last_good, device)?
                }
            }
        };
        Ok((!unchanged(&profile_text)).then(|| Snapshot {
            device,
            settings: settings.clone(),
            path,
            profile,
            profile_text,
        }))
    }
}

/// 一轮读取的快照同时供设备线程和界面使用。界面订阅也能读到订阅建立前的最新状态。
#[derive(Clone, Default)]
pub(crate) struct Observations {
    pub(crate) settings: Option<Arc<Settings>>,
    pub(crate) profiles: std::collections::BTreeMap<&'static str, Observation>,
}

#[derive(Clone)]
pub(crate) struct Observation {
    pub(crate) revision: u64,
    pub(crate) started: Instant,
    pub(crate) snapshot: Arc<Snapshot>,
}

#[derive(Clone)]
pub(crate) struct CatalogFeed {
    pub(crate) updates: tokio::sync::watch::Receiver<Observations>,
    pub(crate) revision: Arc<AtomicU64>,
}

pub(crate) struct CatalogWatch {
    directory: PathBuf,
    settings: Settings,
    profiles: Vec<ProfileWatch>,
}

impl CatalogWatch {
    /// 按型号加载后立即发布同一份启动快照，避免界面等待其余型号或再次解析。
    pub(crate) fn load(
        directory: PathBuf,
        settings: Settings,
        observations: &tokio::sync::watch::Sender<Observations>,
        revision: &AtomicU64,
    ) -> Self {
        let profiles = crate::mapping::gamepad::device::models::DEVICES
            .iter()
            .map(|&device| {
                let revision = revision.load(Ordering::Relaxed);
                let started = Instant::now();
                let profile = ProfileWatch::seed(
                    device,
                    &settings,
                    load_active(&directory, &settings, device),
                );
                if let Some(snapshot) = &profile.current {
                    observations.send_modify(|view| {
                        view.profiles.insert(
                            device.id,
                            Observation {
                                revision,
                                started,
                                snapshot: snapshot.clone(),
                            },
                        );
                    });
                }
                profile
            })
            .collect();
        Self {
            directory,
            settings,
            profiles,
        }
    }

    pub(crate) fn initial_profiles(&self) -> Vec<DeviceProfile> {
        self.profiles
            .iter()
            .filter_map(|profile| {
                let snapshot = profile.current.as_ref()?;
                Some(DeviceProfile {
                    device: snapshot.device,
                    profile: snapshot.profile.clone(),
                })
            })
            .collect()
    }
}

impl CatalogFeed {
    pub(crate) fn channel() -> (tokio::sync::watch::Sender<Observations>, Self) {
        let (sender, updates) = tokio::sync::watch::channel(Observations::default());
        (
            sender,
            Self {
                updates,
                revision: Arc::new(AtomicU64::new(0)),
            },
        )
    }
}

/// 配置目录的系统变更通知，刷新失败时允许按退避期限唤醒。
#[cfg(windows)]
struct ChangeWatch {
    directory: std::os::windows::io::OwnedHandle,
    event: std::os::windows::io::OwnedHandle,
    buffer: Vec<u32>,
    overlapped: windows_sys::Win32::System::IO::OVERLAPPED,
}

#[cfg(windows)]
impl ChangeWatch {
    fn new(directory: &Path) -> io::Result<Self> {
        use std::os::windows::ffi::OsStrExt;
        use std::os::windows::io::AsRawHandle;
        use std::os::windows::io::FromRawHandle;

        use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
        use windows_sys::Win32::Storage::FileSystem::CreateFileW;
        use windows_sys::Win32::Storage::FileSystem::FILE_FLAG_BACKUP_SEMANTICS;
        use windows_sys::Win32::Storage::FileSystem::FILE_FLAG_OVERLAPPED;
        use windows_sys::Win32::Storage::FileSystem::FILE_LIST_DIRECTORY;
        use windows_sys::Win32::Storage::FileSystem::FILE_SHARE_DELETE;
        use windows_sys::Win32::Storage::FileSystem::FILE_SHARE_READ;
        use windows_sys::Win32::Storage::FileSystem::FILE_SHARE_WRITE;
        use windows_sys::Win32::Storage::FileSystem::OPEN_EXISTING;
        use windows_sys::Win32::System::Threading::CreateEventW;

        let wide: Vec<u16> = directory
            .as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let handle = unsafe {
            CreateFileW(
                wide.as_ptr(),
                FILE_LIST_DIRECTORY,
                FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                std::ptr::null(),
                OPEN_EXISTING,
                FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OVERLAPPED,
                std::ptr::null_mut(),
            )
        };
        if handle == INVALID_HANDLE_VALUE {
            return Err(io::Error::last_os_error());
        }
        let directory = unsafe { std::os::windows::io::OwnedHandle::from_raw_handle(handle) };
        let event = unsafe { CreateEventW(std::ptr::null(), 1, 0, std::ptr::null()) };
        if event.is_null() {
            return Err(io::Error::last_os_error());
        }
        let event = unsafe { std::os::windows::io::OwnedHandle::from_raw_handle(event) };
        let mut overlapped: windows_sys::Win32::System::IO::OVERLAPPED =
            unsafe { std::mem::zeroed() };
        overlapped.hEvent = event.as_raw_handle();
        Ok(Self {
            directory,
            event,
            buffer: vec![0; 1024],
            overlapped,
        })
    }

    /// 武装一次目录变更通知，返回是否成功。先于刷新调用，使刷新读盘期间的变更也被捕获，
    /// 避免“读盘—重新武装”间隙漏事件。
    fn arm(&mut self) -> bool {
        use std::os::windows::io::AsRawHandle;

        use windows_sys::Win32::Storage::FileSystem::FILE_NOTIFY_CHANGE_DIR_NAME;
        use windows_sys::Win32::Storage::FileSystem::FILE_NOTIFY_CHANGE_FILE_NAME;
        use windows_sys::Win32::Storage::FileSystem::FILE_NOTIFY_CHANGE_LAST_WRITE;
        use windows_sys::Win32::Storage::FileSystem::FILE_NOTIFY_CHANGE_SIZE;
        use windows_sys::Win32::Storage::FileSystem::ReadDirectoryChangesW;
        use windows_sys::Win32::System::Threading::ResetEvent;

        unsafe {
            ResetEvent(self.event.as_raw_handle());
            ReadDirectoryChangesW(
                self.directory.as_raw_handle(),
                self.buffer.as_mut_ptr().cast(),
                (self.buffer.len() * std::mem::size_of::<u32>()) as u32,
                1,
                FILE_NOTIFY_CHANGE_FILE_NAME
                    | FILE_NOTIFY_CHANGE_DIR_NAME
                    | FILE_NOTIFY_CHANGE_SIZE
                    | FILE_NOTIFY_CHANGE_LAST_WRITE,
                std::ptr::null_mut(),
                &mut self.overlapped,
                None,
            ) != 0
        }
    }

    /// 等待已武装的通知到达；按 250ms 切片轮询停止标志以便及时退出，通知到达即时唤醒。
    /// 返回前完成或取消本次 I/O，可立即重新武装。
    fn wait(&mut self, should_stop: &impl Fn() -> bool, retry: Option<Duration>) {
        use std::os::windows::io::AsRawHandle;

        use windows_sys::Win32::Foundation::WAIT_OBJECT_0;
        use windows_sys::Win32::Foundation::WAIT_TIMEOUT;
        use windows_sys::Win32::System::IO::GetOverlappedResult;
        use windows_sys::Win32::System::Threading::WaitForSingleObject;

        let deadline = retry.map(|delay| Instant::now() + delay);
        let outcome = crate::wait::wait_until(
            deadline,
            WATCH_WAIT_SLICE,
            |chunk| {
                // Win32 以整毫秒计时，向上取整避免在不足 1ms 时空转。
                let timeout = chunk.as_nanos().div_ceil(1_000_000) as u32;
                match unsafe { WaitForSingleObject(self.event.as_raw_handle(), timeout) } {
                    WAIT_OBJECT_0 => Ok(Some(())),
                    WAIT_TIMEOUT => Ok(None),
                    _ => Err(io::Error::last_os_error()),
                }
            },
            should_stop,
        );
        match outcome {
            Ok(crate::wait::WaitOutcome::Ready(())) => unsafe {
                // 缓冲溢出等错误同样视为有变更；内容无需解读，刷新以磁盘原文为准。
                let mut returned = 0;
                GetOverlappedResult(
                    self.directory.as_raw_handle(),
                    &self.overlapped,
                    &mut returned,
                    0,
                );
            },
            outcome => {
                // 内核等待失败时短暂退避，避免重新武装后空转。
                if outcome.is_err() {
                    sleep_until_stop(WATCH_WAIT_SLICE, should_stop);
                }
                self.cancel();
            }
        }
    }

    /// 取消并等待已武装的异步通知完成，确保内核停止写入缓冲区后才释放缓冲区与 OVERLAPPED。
    /// 关闭目录句柄不能替代等待异步取消完成，提前退出路径必须先调用本方法再销毁监视器。
    fn cancel(&mut self) {
        use std::os::windows::io::AsRawHandle;

        use windows_sys::Win32::System::IO::CancelIoEx;
        use windows_sys::Win32::System::IO::GetOverlappedResult;

        unsafe {
            CancelIoEx(self.directory.as_raw_handle(), &self.overlapped);
            let mut returned = 0;
            GetOverlappedResult(
                self.directory.as_raw_handle(),
                &self.overlapped,
                &mut returned,
                1,
            );
        }
    }
}

pub(crate) enum WatchRefresh {
    Ready,
    Retry,
    Stop,
}

/// 正常时等待目录通知，刷新出错时退避重试，处理文件解锁未产生新通知的情况。
pub(crate) fn watch_directory(
    directory: &Path,
    should_stop: impl Fn() -> bool,
    mut refresh: impl FnMut() -> WatchRefresh,
) {
    #[cfg(windows)]
    let mut change = ChangeWatch::new(directory).ok();
    let mut delay = Duration::from_secs(1);
    while !should_stop() {
        // 初始化失败后每轮重试建立监听，目录恢复即回到事件驱动，而非永久退化为轮询。
        #[cfg(windows)]
        if change.is_none() {
            change = ChangeWatch::new(directory).ok();
        }
        // 先武装通知再刷新：刷新读盘期间的磁盘变更也被捕获，纯事件驱动不漏事件。
        #[cfg(windows)]
        let armed = match &mut change {
            Some(change) => change.arm(),
            None => false,
        };
        let result = refresh();
        if matches!(result, WatchRefresh::Stop) {
            // 接收端关闭等致刷新拒绝时，已武装的异步通知仍须取消并等待完成，
            // 再销毁监视器，避免缓冲区与 OVERLAPPED 在内核停止写入前被释放。
            #[cfg(windows)]
            if armed && let Some(change) = &mut change {
                change.cancel();
            }
            return;
        }
        let retry = if matches!(result, WatchRefresh::Retry) {
            let retry = delay;
            delay = (delay * 2).min(Duration::from_secs(30));
            Some(retry)
        } else {
            delay = Duration::from_secs(1);
            None
        };
        #[cfg(windows)]
        match &mut change {
            Some(change) if armed => change.wait(&should_stop, retry),
            // 武装失败或通知不可用：1s 退避后重试，降低故障时读盘频率（仍切片轮询停止）。
            _ => sleep_until_stop(retry.unwrap_or(Duration::from_secs(1)), &should_stop),
        }
        #[cfg(not(windows))]
        sleep_until_stop(retry.unwrap_or(Duration::from_secs(1)), &should_stop);
    }
}

const WATCH_WAIT_SLICE: Duration = Duration::from_millis(250);

/// 使用与事件等待一致的切片进行可中断退避。
fn sleep_until_stop(timeout: Duration, should_stop: &impl Fn() -> bool) {
    crate::wait::pause(Instant::now() + timeout, WATCH_WAIT_SLICE, should_stop);
}

impl CatalogWatch {
    /// 沿用已发布的启动快照，通过单个目录监视器增量刷新两个消费方。
    pub(crate) fn run(
        self,
        updates: Sender<Update>,
        observations: tokio::sync::watch::Sender<Observations>,
        revision: Arc<AtomicU64>,
        should_stop: impl Fn() -> bool,
    ) {
        let Self {
            directory,
            settings: mut previous_settings,
            mut profiles,
        } = self;
        let settings_path = directory.join("settings.yaml");
        let mut settings_error = None;
        watch_directory(&directory, should_stop, || {
            let rev = revision.load(Ordering::Relaxed);
            let started = Instant::now();
            let settings = match Settings::reload_at(&settings_path) {
                Ok(settings) => {
                    report_reload_error(&mut settings_error, None, None);
                    settings
                }
                Err(error) => {
                    report_reload_error(
                        &mut settings_error,
                        Some(error_at(&settings_path, error)),
                        None,
                    );
                    return WatchRefresh::Retry;
                }
            };
            if (previous_settings.restore_mapping != settings.restore_mapping
                || previous_settings.controller_state != settings.controller_state)
                && updates.send(Update::Persistence).is_err()
            {
                return WatchRefresh::Stop;
            }
            let global_changed = previous_settings.language != settings.language
                || previous_settings.theme != settings.theme
                || previous_settings.repositories != settings.repositories
                || previous_settings.restore_mapping != settings.restore_mapping
                || previous_settings.debug != settings.debug;
            let mut changed = Vec::new();
            let mut retry = false;
            for profile in &mut profiles {
                let device = profile.device;
                match profile.read(&directory, &settings) {
                    Ok(next) => {
                        report_reload_error(&mut profile.error, None, Some(device.id));
                        if let Some(snapshot) = next {
                            if profile
                                .current
                                .as_ref()
                                .is_none_or(|current| current.profile != snapshot.profile)
                                && updates
                                    .send(Update::Profile(Box::new(DeviceProfile {
                                        device,
                                        profile: snapshot.profile.clone(),
                                    })))
                                    .is_err()
                            {
                                return WatchRefresh::Stop;
                            }
                            let snapshot = Arc::new(snapshot);
                            profile.current = Some(snapshot.clone());
                            changed.push((
                                device.id,
                                Observation {
                                    revision: rev,
                                    started,
                                    snapshot,
                                },
                            ));
                        }
                    }
                    Err(error) => {
                        report_reload_error(&mut profile.error, Some(error), Some(device.id));
                        retry = true;
                    }
                }
            }
            if global_changed || !changed.is_empty() {
                observations.send_modify(|view| {
                    if global_changed {
                        view.settings = Some(Arc::new(settings.clone()));
                    }
                    view.profiles.extend(changed);
                });
            }
            previous_settings = settings;
            if retry {
                WatchRefresh::Retry
            } else {
                WatchRefresh::Ready
            }
        });
    }
}

/// 读错误去重后经 messages 原生弹窗投递（设备级归映射、settings 级归设置）；
/// 恢复（None）只更新去重基线，不弹窗。错误不再经 UI 通道，忙/守门吞不掉。
fn report_reload_error(
    previous: &mut Option<String>,
    error: Option<io::Error>,
    device: Option<&'static str>,
) {
    let error = error.map(|error| error.to_string());
    if *previous != error {
        *previous = error.clone();
        if let Some(error) = error {
            let category = if device.is_some() {
                crate::messages::Category::Mapping
            } else {
                crate::messages::Category::Settings
            };
            crate::messages::error(category, error);
        }
    }
}

#[cfg(test)]
#[path = "../../tests/src/files/catalog_test.rs"]
mod tests;
