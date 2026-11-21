//! 设备线程：应用配置快照、处理会话启停并调度逐帧转发。

mod active;
mod status;

use std::{
    collections::BTreeMap,
    io,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    path::PathBuf,
    ptr::null,
    sync::{
        Arc,
        mpsc::{Receiver, Sender, TryRecvError},
    },
    time::{Duration, Instant},
};
use windows_sys::Win32::System::Threading::{
    CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, CreateWaitableTimerExW, SYNCHRONIZATION_SYNCHRONIZE,
    SetWaitableTimer, TIMER_MODIFY_STATE, WaitForMultipleObjects, WaitForSingleObject,
};

use super::{hiding, sdl::Sdl, sdl_hid::HidBackend, session::Session};
use crate::{
    mapping::gamepad::discovery::DeviceInfo,
    plugins::{Registry, runtime::Wake},
    settings::{
        Settings,
        catalog::{DeviceProfile, Update},
        profile::Profile,
    },
};
use active::Active;
use status::Metrics;
pub(crate) use status::{DeviceStatus, Phase, Status};

const SDL_UPDATE_INTERVAL: Duration = Duration::from_millis(1);

#[derive(Clone, Debug)]
pub(crate) enum Command {
    SetEnabled {
        id: String,
        enabled: bool,
    },
    PluginsChanged {
        complete: Sender<()>,
    },
    StopPlugin {
        directory: std::path::PathBuf,
        complete: Sender<Result<(), String>>,
    },
}

pub(crate) fn run(
    commands: Receiver<Command>,
    updates: Sender<Status>,
    initial_profiles: Vec<DeviceProfile>,
    mapping_updates: Receiver<Update>,
    should_stop: fn() -> bool,
    wake: Wake,
) -> io::Result<()> {
    let settings_path = crate::settings::directory()?.join("settings.yaml");
    let persistent = hiding::sync_persistent(&settings_path, None);
    let library = std::env::current_exe()?.with_file_name("SDL3.dll");
    let sdl = Sdl::open(&library)?;
    let hid = HidBackend::load(&library)?;
    let profiles: BTreeMap<_, _> = initial_profiles
        .into_iter()
        .map(|entry| (entry.device.id, entry.profile))
        .collect();
    // 先读代数再取快照：记录的代数不超前于实际持有的快照，期间的发布不会丢失。
    let registry_version = crate::plugins::registry_version();
    let plugin_registry = crate::plugins::registry()?;
    let mut status = Status::default();
    let settings = match persistent {
        Ok(settings) => settings,
        Err(error) => {
            status.mapping_errors.insert(None, error.to_string());
            let mut settings = crate::settings::Settings::current_at(&settings_path)?;
            // 隐藏未准备好时仍允许打开设置页修复，不能直接自动接管并暴露实体。
            settings.restore_mapping = false;
            settings
        }
    };
    status.remembered_devices = settings.controller_state.remembered_devices();
    let _ = updates.send(status.clone());
    let mut runtime = Runtime {
        profiles,
        plugin_registry,
        registry_version,
        status,
        settings,
        settings_path,
        updates,
        wake,
        active: None,
        sdl,
        hid,
        auto_attempted: BTreeMap::new(),
        metrics_started: Instant::now(),
        report_count: 0,
        submission_time: Duration::ZERO,
        inventory: Inventory::default(),
    };
    let timer = unsafe {
        CreateWaitableTimerExW(
            null(),
            null(),
            CREATE_WAITABLE_TIMER_HIGH_RESOLUTION,
            TIMER_MODIFY_STATE | SYNCHRONIZATION_SYNCHRONIZE,
        )
    };
    let timer = (!timer.is_null()).then(|| unsafe { OwnedHandle::from_raw_handle(timer) });
    let due = -(SDL_UPDATE_INTERVAL.as_nanos() as i64 / 100);
    loop {
        // 清除后再检查停止和命令，避免等待前清掉刚到达的通知。
        runtime.wake.clear();
        if should_stop() {
            break;
        }
        // 只在完整报告之间应用同型号配置，切换界面不会改动另一型号的实际映射。
        for next in mapping_updates.try_iter() {
            runtime.apply_update(next);
        }
        let received = runtime.pump_inputs();
        let command = match commands.try_recv() {
            Ok(command) => Some(command),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => break,
        };
        let command = command.or_else(|| runtime.auto_command());
        if let Err(error) = runtime.sync_registry() {
            return runtime.close_active(Some(error));
        }
        if runtime.apply_command(command) {
            runtime.forward(received);
        }
        unsafe {
            // SDL 只报告变化，用高分辨率等待推进静止输入；命令和插件结果仍可提前唤醒。
            if runtime
                .active
                .as_ref()
                .is_some_and(|active| active.model.is_xbox())
                && let Some(timer) = &timer
                && SetWaitableTimer(timer.as_raw_handle(), &due, 0, None, null(), 0) != 0
            {
                let handles = [runtime.wake.handle(), timer.as_raw_handle()];
                WaitForMultipleObjects(handles.len() as u32, handles.as_ptr(), 0, 12);
            } else {
                let wait = if runtime.active.is_some() { 1 } else { 12 };
                WaitForSingleObject(runtime.wake.handle(), wait);
            }
        }
    }
    runtime.close_active(None)
}

struct Runtime {
    profiles: BTreeMap<&'static str, Profile>,
    plugin_registry: Arc<Registry>,
    registry_version: u64,
    status: Status,
    active: Option<Active>,
    hid: HidBackend,
    sdl: Sdl,
    settings: Settings,
    settings_path: PathBuf,
    updates: Sender<Status>,
    wake: Wake,
    auto_attempted: BTreeMap<String, u64>,
    metrics_started: Instant,
    report_count: u32,
    submission_time: Duration,
    inventory: Inventory,
}

/// 设备清单缓存：代数只标记实际完成重建的清单，错误期间到达的拓扑变化留到恢复后重建。
#[derive(Default)]
struct Inventory {
    devices: Vec<DeviceInfo>,
    revisions: (u64, u64),
    refreshed_active: Option<String>,
}

impl Inventory {
    /// 错误态一律刷新，由状态层按错误文本去重；本轮成功但状态层仍持有发现错误时
    /// 也必须刷新，让恢复轮清除错误。稳态只在拓扑或会话边界变化时刷新。
    fn needs_refresh(
        &self,
        revisions: (u64, u64),
        error: bool,
        active_id: Option<&str>,
        pending_error: bool,
    ) -> bool {
        revisions != self.revisions
            || error
            || pending_error
            || active_id != self.refreshed_active.as_deref()
    }

    /// 重建清单并推进代数；只在成功取得清单时调用，错误分支不得推进代数。
    fn rebuild(&mut self, revisions: (u64, u64), devices: Vec<DeviceInfo>) {
        self.devices = devices;
        self.revisions = revisions;
    }
}

impl Runtime {
    fn apply_update(&mut self, next: Update) {
        match next {
            Update::Persistence => {
                let refreshed = (|| {
                    let next = Settings::current_at(&self.settings_path)?;
                    if !self.settings.restore_mapping && next.restore_mapping {
                        self.auto_attempted.clear();
                    } else {
                        self.auto_attempted
                            .retain(|id, _| next.controller_state.mapped.contains_key(id));
                    }
                    // 驱动清理失败也不能重新接管已经取消映射的设备。
                    self.settings = next;
                    self.status.remembered_devices =
                        self.settings.controller_state.remembered_devices();
                    if self.active.as_ref().is_some_and(|current| {
                        !self
                            .settings
                            .controller_state
                            .mapped
                            .contains_key(&current.id)
                    }) {
                        let _ = self.close_active(None);
                    }
                    self.sync_persistence()
                })();
                if let Err(error) = refreshed {
                    self.status.mapping_errors.insert(None, error.to_string());
                }
                let _ = self.updates.send(self.status.clone());
            }
            Update::Profile(next) => {
                if self
                    .status
                    .mapping_errors
                    .remove(&Some(next.device.id))
                    .is_some()
                {
                    let _ = self.updates.send(self.status.clone());
                }
                if let Some(current) = self.active.as_mut()
                    && current.model.id == next.device.id
                {
                    current.mapping.replace(next.profile.clone());
                }
                self.profiles.insert(next.device.id, next.profile);
            }
            Update::Error { device, error } => {
                if let Some(error) = error {
                    self.status.mapping_errors.insert(device, error);
                } else {
                    self.status.mapping_errors.remove(&device);
                }
                let _ = self.updates.send(self.status.clone());
            }
        }
    }

    fn sync_persistence(&mut self) -> io::Result<()> {
        self.settings = hiding::sync_persistent(
            &self.settings_path,
            self.active.as_ref().map(|current| current.id.as_str()),
        )?;
        self.status.remembered_devices = self.settings.controller_state.remembered_devices();
        self.status.mapping_errors.remove(&None);
        Ok(())
    }

    fn auto_command(&self) -> Option<Command> {
        if self.active.is_some() || !self.settings.restore_mapping {
            return None;
        }
        let device = self.status.devices.iter().find(|device| {
            self.settings
                .controller_state
                .mapped
                .contains_key(&device.info.id)
                && !self.auto_attempted.contains_key(&device.info.id)
                && device.info.can_takeover
                && device
                    .info
                    .model
                    .is_some_and(|model| self.profiles.contains_key(model.id))
        })?;
        Some(Command::SetEnabled {
            id: device.info.id.clone(),
            enabled: true,
        })
    }

    fn sync_registry(&mut self) -> io::Result<()> {
        let version = crate::plugins::registry_version();
        if version == self.registry_version {
            return Ok(());
        }
        self.registry_version = version;
        let next_registry = crate::plugins::registry()?;
        if !std::sync::Arc::ptr_eq(&self.plugin_registry, &next_registry) {
            self.status.plugin_diagnostics.retain(|diagnostic| {
                diagnostic
                    .plugin
                    .as_ref()
                    .is_none_or(|id| self.plugin_registry.enabled(id) == next_registry.enabled(id))
            });
            self.plugin_registry = next_registry;
            if let Some(current) = self.active.as_mut() {
                current.plugins.configure(&self.plugin_registry);
                current
                    .mapping
                    .set_plugin_registry(self.plugin_registry.clone());
            }
            self.status.plugin_diagnostics.retain(|item| {
                item.plugin.as_ref().is_some_and(|id| {
                    self.plugin_registry
                        .manifests()
                        .iter()
                        .any(|manifest| &manifest.guid == id)
                })
            });
            let _ = self.updates.send(self.status.clone());
        }
        Ok(())
    }

    fn apply_command(&mut self, command: Option<Command>) -> bool {
        match command {
            Some(Command::PluginsChanged { complete }) => {
                let _ = complete.send(());
            }
            Some(Command::StopPlugin {
                directory,
                complete,
            }) => {
                let workers = self
                    .active
                    .as_mut()
                    .map(|current| current.plugins.stop_directory(&directory))
                    .unwrap_or_default();
                // 等待和文件删除留在后台，设备线程先撤销贡献并继续处理报告。
                std::thread::spawn(move || {
                    let result = workers.into_iter().try_for_each(|worker| {
                        worker
                            .join()
                            .map_err(|_| i18n!(err_plugin_reaper_panicked).to_owned())
                    });
                    let _ = complete.send(result);
                });
            }
            Some(Command::SetEnabled { id, enabled: true }) => return self.enable(id),
            Some(Command::SetEnabled { id, enabled: false }) => return self.disable(id),
            None => {}
        }
        true
    }

    fn enable(&mut self, id: String) -> bool {
        if self.active.as_ref().is_some_and(|current| current.id == id) {
            return false;
        }
        let Some(device) = self
            .status
            .devices
            .iter()
            .find(|device| device.info.id == id)
            .map(|device| device.info.clone())
        else {
            // 设备可能已拔出；下一个发现快照会移除对应卡片。
            return false;
        };
        let model = device.model;
        let error = if !device.can_takeover || model.is_none() {
            Some(i18n!(err_device_takeover_unsupported).to_owned())
        } else if self.active.is_some() {
            Some(i18n!(err_device_release_first).to_owned())
        } else if !model.is_some_and(|model| self.profiles.contains_key(model.id)) {
            Some(i18n!(err_device_no_profile).to_owned())
        } else {
            None
        };
        if let Some(error) = error {
            self.status
                .set(&self.updates, &id, Phase::Failed(error), None);
            return false;
        }
        let model = model.expect("已确认会话型号");
        self.status.set(&self.updates, &id, Phase::Starting, None);
        let opened =
            Session::open(&device, model, &mut self.sdl, &self.hid).and_then(|(device, input)| {
                let mut active = Active::new(
                    id.clone(),
                    model,
                    device,
                    self.profiles[model.id].clone(),
                    self.plugin_registry.clone(),
                    self.wake.clone(),
                );
                // 首帧提交前只用监护租约隔离，启动失败或中途退出不会留下新的持久接管记录。
                let started = active.forward(Some(input)).and_then(|()| {
                    hiding::remember_mapping(&self.settings_path, &id, Some(model.name))
                });
                let state = match started {
                    Ok(state) => state,
                    Err(error) => {
                        return Err(match active.close(&self.sdl) {
                            Ok(()) => error,
                            Err(release_error) => io::Error::other(i18n!(
                                err_device_restore_after_error,
                                error = error,
                                release_error = release_error
                            )),
                        });
                    }
                };
                self.status.remembered_devices = state.remembered_devices();
                self.settings.controller_state = state;
                Ok(active)
            });
        match opened {
            Ok(active) => {
                self.status.plugin_diagnostics.clear();
                self.status.set(&self.updates, &id, Phase::Active, None);
                self.active = Some(active);
                self.metrics_started = Instant::now();
                self.report_count = 0;
                self.submission_time = Duration::ZERO;
            }
            Err(error) => {
                self.status
                    .set(&self.updates, &id, Phase::Failed(error.to_string()), None);
            }
        }
        // 以接管及其错误清理完成后的时间为边界，涵盖本次操作造成的全部重枚举。
        let mut completed = windows_sys::Win32::Foundation::FILETIME::default();
        unsafe {
            windows_sys::Win32::System::SystemInformation::GetSystemTimeAsFileTime(&mut completed);
        }
        self.auto_attempted.insert(
            id,
            (u64::from(completed.dwHighDateTime) << 32) | u64::from(completed.dwLowDateTime),
        );
        true
    }

    fn disable(&mut self, id: String) -> bool {
        match hiding::remember_mapping(&self.settings_path, &id, None) {
            Ok(state) => {
                self.settings.controller_state = state;
                self.status.remembered_devices =
                    self.settings.controller_state.remembered_devices();
            }
            Err(error) => {
                self.status
                    .set(&self.updates, &id, Phase::Failed(error.to_string()), None);
                self.status.mapping_errors.insert(None, error.to_string());
                let _ = self.updates.send(self.status.clone());
                return false;
            }
        }
        if self.active.as_ref().is_some_and(|current| current.id == id) {
            let _ = self.close_active(None);
        } else {
            self.status.set(&self.updates, &id, Phase::Released, None);
        }
        if let Err(error) = self.sync_persistence() {
            self.status.mapping_errors.insert(None, error.to_string());
        }
        let _ = self.updates.send(self.status.clone());
        true
    }

    fn pump_inputs(&mut self) -> bool {
        let mut failure = None;
        let mut received = false;
        let result = self.sdl.poll(|device, input| {
            if let Some(current) = self.active.as_mut()
                && device.id == current.id
                && failure.is_none()
            {
                match current.forward(Some(*input)) {
                    Ok(_) => {
                        received = true;
                        self.report_count += 1;
                        self.submission_time += current.last_submission_time;
                    }
                    Err(error) => failure = Some(error),
                }
            }
        });
        if let Err(error) = &result
            && self
                .active
                .as_ref()
                .is_some_and(|current| current.model.is_xbox())
        {
            failure.get_or_insert_with(|| io::Error::other(error.to_string()));
        }
        let (dualsense, hid_revision) = self.hid.devices();
        let revisions = (self.sdl.revision(), hid_revision);
        let inventory = result.and_then(|()| {
            if let Some(error) = self.sdl.discovery_error()
                && self.sdl.devices().next().is_none()
                && dualsense.is_empty()
            {
                return Err(io::Error::other(error.to_owned()));
            }
            Ok(())
        });
        let active_id = self.active.as_ref().map(|current| current.id.as_str());
        if self.inventory.needs_refresh(
            revisions,
            inventory.is_err(),
            active_id,
            self.status.discovery_error.is_some(),
        ) {
            self.inventory.refreshed_active = active_id.map(str::to_owned);
            let devices = match inventory {
                Err(error) => Err(error),
                Ok(()) => {
                    if revisions != self.inventory.revisions {
                        let devices = self
                            .sdl
                            .devices()
                            .chain(dualsense.iter())
                            .cloned()
                            .collect();
                        self.inventory.rebuild(revisions, devices);
                    }
                    Ok(self.inventory.devices.as_slice())
                }
            };
            if self
                .status
                .refresh(devices, active_id, &mut self.auto_attempted)
            {
                let _ = self.updates.send(self.status.clone());
            }
        }
        if let Some(current) = self.active.as_ref()
            && current.model.is_xbox()
            && self.sdl.input(&current.id).is_none()
        {
            let _ = failure.get_or_insert_with(|| {
                io::Error::other(i18n!(err_device_disconnected, current.model.name))
            });
        }
        if let Some(error) = failure {
            let _ = self.close_active(Some(error));
        }
        received
    }

    fn forward(&mut self, mut received: bool) {
        if self.active.is_none() && !self.status.plugin_phases.is_empty() {
            self.status.plugin_phases.clear();
            let _ = self.updates.send(self.status.clone());
        }
        if let Some(current) = self.active.as_mut() {
            let result = (|| -> io::Result<()> {
                for _ in 0..32 {
                    let Some(input) = current.device.read_input()? else {
                        break;
                    };
                    current.forward(Some(input))?;
                    received = true;
                    self.report_count += 1;
                    self.submission_time += current.last_submission_time;
                }
                if !received {
                    current.forward(None)?;
                }
                current.device.feedback(&self.sdl, &current.id);
                Ok(())
            })();
            match result {
                Ok(()) => {
                    let phases = current.plugins.phases();
                    let phases_changed = self.status.plugin_phases != *phases;
                    if phases_changed {
                        self.status.plugin_phases = phases.clone();
                    }
                    let started = current.plugins.take_started();
                    if !started.is_empty() {
                        let worker_wake = self.wake.clone();
                        std::thread::spawn(move || {
                            crate::plugins::manager::record_usage(started, worker_wake)
                        });
                    }
                    if self
                        .status
                        .record_plugin_diagnostics(current.plugins.diagnostics.drain(..))
                        || phases_changed
                    {
                        let _ = self.updates.send(self.status.clone());
                    }
                    let now = Instant::now();
                    let elapsed = now.duration_since(self.metrics_started);
                    if elapsed >= Duration::from_secs(1) {
                        self.status.set(
                            &self.updates,
                            &current.id,
                            Phase::Active,
                            Some(Metrics {
                                frequency_hz: (f64::from(self.report_count) / elapsed.as_secs_f64())
                                    .round() as u32,
                                conversion_time: self
                                    .submission_time
                                    .checked_div(self.report_count),
                            }),
                        );
                        self.metrics_started = now;
                        self.report_count = 0;
                        self.submission_time = Duration::ZERO;
                    }
                }
                Err(error) => {
                    let _ = self.close_active(Some(error));
                }
            }
        }
    }

    fn close_active(&mut self, failure: Option<io::Error>) -> io::Result<()> {
        let Some(current) = self.active.take() else {
            return failure.map_or(Ok(()), Err);
        };
        let id = current.id.clone();
        self.status.set(&self.updates, &id, Phase::Stopping, None);
        let result = match (failure, current.close(&self.sdl)) {
            (None, result) => result,
            (Some(error), Ok(())) => Err(error),
            (Some(error), Err(release_error)) => Err(io::Error::other(i18n!(
                err_device_restore_after_error,
                error = error,
                release_error = release_error
            ))),
        };
        let phase = match &result {
            Ok(()) => Phase::Released,
            Err(error) => Phase::Failed(error.to_string()),
        };
        self.status.set(&self.updates, &id, phase, None);
        result
    }
}

#[cfg(test)]
#[path = "../../../../../tests/src/mapping/gamepad/device/runtime/mod_test.rs"]
mod tests;
