//! 已应用设置与映射文件快照、映射文件冲突检查及后台热加载。

use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::mpsc::Sender,
    thread,
    time::{Duration, Instant},
};

use super::{
    DeviceProfiles, Settings,
    file::{WriteMode, create_if_missing, save_file},
    profile::Profile,
};
use crate::mapping::gamepad::device::models::DeviceDefinition;

/// 启动加载结果携带原文与路径，热加载监视器据此种子化，首轮不再重解析。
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
    if settings.devices[device.id].active == "default.yaml" {
        create_if_missing(&path, &Profile::for_device(device).to_yaml()?)?;
    }
    let (text, profile) = read_at(&path, device)?;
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
            device: self.device,
            settings: current.settings,
            path: current.path,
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

    pub(crate) fn create(&self, directory: &Path, name: &str) -> io::Result<Self> {
        self.check_current(directory)?.create_profile(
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
            return Self::read(directory, self.device);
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
        current.settings.validate()?;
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

    /// 冲突检查只比较设置索引与激活文件原文，不解析映射内容；
    /// 操作别的文件时不再全量重解析激活配置。
    pub(super) fn check_current(&self, directory: &Path) -> io::Result<Baseline> {
        let settings = Settings::current_at(&directory.join("settings.yaml"))?;
        let path = settings.active_profile_path(directory, self.device.id)?;
        let profile_text = read_text(&path)?;
        if settings.devices.get(self.device.id) != self.settings.devices.get(self.device.id)
            || path != self.path
            || profile_text != self.profile_text
        {
            return Err(io::Error::other(i18n!(err_mapping_external_change)));
        }
        Ok(Baseline {
            device: self.device,
            settings,
            path,
            profile_text,
        })
    }

    /// 供 watch 比对内存基线是否变化；经此方法暴露比较所需，不直接公开私有原文字段。
    pub(crate) fn fingerprint(&self) -> (PathBuf, String, DeviceProfiles) {
        (
            self.path.clone(),
            self.profile_text.clone(),
            self.settings.devices[self.device.id].clone(),
        )
    }
}

/// 目录操作的已检查基线；提交激活项时才解析目标文件。
#[derive(Clone)]
pub(super) struct Baseline {
    device: &'static DeviceDefinition,
    settings: Settings,
    path: PathBuf,
    profile_text: String,
}

impl Baseline {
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
        mut self,
        directory: &Path,
        name: &str,
        content: &str,
        activate: bool,
    ) -> io::Result<Snapshot> {
        let name = profile_filename(name)?;
        let expected = self.settings.devices[self.device.id].clone();
        self.settings
            .devices
            .get_mut(self.device.id)
            .unwrap()
            .profiles
            .push(name.clone());
        // 复用目录索引的路径和重名校验，验证通过后才允许创建文件。
        self.settings.validate()?;
        let path = directory.join(self.device.id).join(&name);
        save_file(&path, content, WriteMode::CreateNew)?;
        let active = if activate {
            name
        } else {
            self.settings.devices[self.device.id].active.clone()
        };
        let result = self.set_active(directory, &active, &expected);
        if result.is_err() {
            // 仅回收本次新建的文件，索引发布失败时不遗留半成品。
            let _ = fs::remove_file(&path);
        }
        result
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

    pub(super) fn set_active(
        self,
        directory: &Path,
        name: &str,
        expected: &DeviceProfiles,
    ) -> io::Result<Snapshot> {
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
        Ok(Snapshot {
            device: self.device,
            settings,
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

/// 配置目录的系统变更通知；事件等待带超时兜底，通知不可用时退回纯轮询。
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
        use std::os::windows::{
            ffi::OsStrExt,
            io::{AsRawHandle, FromRawHandle},
        };
        use windows_sys::Win32::{
            Foundation::INVALID_HANDLE_VALUE,
            Storage::FileSystem::{
                CreateFileW, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OVERLAPPED, FILE_LIST_DIRECTORY,
                FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
            },
            System::Threading::CreateEventW,
        };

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

    /// 武装一次通知并等待变更或超时；返回前完成或取消本次 I/O，可立即重新武装。
    /// 等待按短周期切片并轮询停止标志，兜底拉长后仍能及时退出；通知到达仍即时唤醒。
    fn wait(&mut self, timeout: Duration, should_stop: &impl Fn() -> bool) {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::{
            Foundation::{WAIT_OBJECT_0, WAIT_TIMEOUT},
            Storage::FileSystem::{
                FILE_NOTIFY_CHANGE_DIR_NAME, FILE_NOTIFY_CHANGE_FILE_NAME,
                FILE_NOTIFY_CHANGE_LAST_WRITE, FILE_NOTIFY_CHANGE_SIZE, ReadDirectoryChangesW,
            },
            System::IO::{CancelIoEx, GetOverlappedResult},
            System::Threading::{ResetEvent, WaitForSingleObject},
        };

        unsafe {
            ResetEvent(self.event.as_raw_handle());
            let armed = ReadDirectoryChangesW(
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
            );
            if armed == 0 {
                // 武装失败时退回超时轮询语义。
                sleep_until_stop(timeout, should_stop);
                return;
            }
            let deadline = Instant::now() + timeout;
            let wait = loop {
                let remaining = deadline.saturating_duration_since(Instant::now());
                if remaining.is_zero() {
                    break WAIT_TIMEOUT;
                }
                let slice = remaining.min(Duration::from_millis(250));
                let result = WaitForSingleObject(
                    self.event.as_raw_handle(),
                    slice.as_millis().min(u32::MAX as u128) as u32,
                );
                if result != WAIT_TIMEOUT || should_stop() {
                    break result;
                }
            };
            let mut returned = 0;
            if wait == WAIT_OBJECT_0 {
                // 缓冲溢出等错误同样视为有变更；内容无需解读，刷新以磁盘原文为准。
                GetOverlappedResult(
                    self.directory.as_raw_handle(),
                    &self.overlapped,
                    &mut returned,
                    0,
                );
            } else {
                // 仅正常超时才睡满兜底间隔；等待失败短睡即重试，避免空转又不至于延迟恢复。
                if wait != WAIT_TIMEOUT {
                    sleep_until_stop(Duration::from_millis(250), should_stop);
                }
                CancelIoEx(self.directory.as_raw_handle(), &self.overlapped);
                GetOverlappedResult(
                    self.directory.as_raw_handle(),
                    &self.overlapped,
                    &mut returned,
                    1,
                );
            }
        }
    }
}

/// 目录监视循环：通知即时唤醒，兜底间隔仅覆盖通知间隙；refresh 返回 false 或停止标志置位时退出。
/// 映射管线与界面 Catalog 共用此通知机制。
pub(crate) fn watch_directory(
    directory: &Path,
    fallback: Duration,
    should_stop: impl Fn() -> bool,
    mut refresh: impl FnMut() -> bool,
) {
    #[cfg(windows)]
    let mut change = ChangeWatch::new(directory).ok();
    while !should_stop() {
        if !refresh() {
            return;
        }
        // 系统通知即时唤醒；超时兜底覆盖通知间隙与内存设置先于磁盘可见的竞态。
        #[cfg(windows)]
        match &mut change {
            Some(change) => change.wait(fallback, &should_stop),
            None => sleep_until_stop(fallback, &should_stop),
        }
        #[cfg(not(windows))]
        sleep_until_stop(fallback, &should_stop);
    }
}

/// 兜底等待按短周期切片并轮询停止标志，避免拉长的兜底间隔延迟监视线程退出。
fn sleep_until_stop(timeout: Duration, should_stop: &impl Fn() -> bool) {
    let deadline = Instant::now() + timeout;
    while !should_stop() {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return;
        }
        thread::sleep(remaining.min(Duration::from_millis(250)));
    }
}

/// 文件 I/O 和 YAML 解析只在本线程执行；各型号独立保留上次有效配置。
pub(crate) fn watch(
    directory: PathBuf,
    initial: Vec<LoadedProfile>,
    updates: Sender<Update>,
    should_stop: fn() -> bool,
) {
    let settings_path = directory.join("settings.yaml");
    let mut previous_settings: Option<Settings> = None;
    let mut settings_error = None;
    let mut profiles: Vec<_> = crate::mapping::gamepad::device::models::DEVICES
        .iter()
        .map(|&device| {
            let loaded = initial
                .iter()
                .find(|profile| profile.device.id == device.id);
            ProfileWatch {
                device,
                current: loaded.map(|profile| profile.profile.clone()),
                // 启动已解析的原文直接作为比较基线，首轮不再重解析。
                previous: loaded.map(|profile| (profile.path.clone(), profile.text.clone())),
                error: None,
            }
        })
        .collect();
    watch_directory(&directory, Duration::from_secs(30), should_stop, || {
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
                                return false;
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
        true
    });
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
