//! 设备线程：应用配置快照、处理会话启停并调度逐帧转发。

mod active;
mod status;

use std::{
    collections::BTreeMap,
    io,
    path::PathBuf,
    sync::{
        Arc,
        mpsc::{Receiver, RecvTimeoutError, Sender, TryRecvError},
    },
    time::{Duration, Instant},
};

use super::{hiding, session::Session};
use crate::{
    mapping::gamepad::discovery,
    plugins::{
        Registry,
        runtime::{Runtime as PluginRuntime, Wake},
    },
    settings::{
        Settings,
        catalog::{DeviceProfile, Update},
        profile::Profile,
    },
};
use active::Active;
use status::Metrics;
pub(crate) use status::{DeviceStatus, Phase, Status};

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
    wake: crate::plugins::runtime::Wake,
) -> io::Result<()> {
    // 在设备发现线程启动前补齐上次隐藏，离线设备也可按已保存实例提前登记。
    let persistent =
        hiding::sync_persistent(&crate::settings::directory()?.join("settings.yaml"), None);
    discovery::watch(should_stop, |discovered| {
        run_input(
            commands,
            updates,
            (initial_profiles, persistent),
            mapping_updates,
            discovered,
            should_stop,
            wake,
        )
    })
}

fn run_input(
    commands: Receiver<Command>,
    updates: Sender<Status>,
    initial: (Vec<DeviceProfile>, io::Result<crate::settings::Settings>),
    mapping_updates: Receiver<Update>,
    discovered: Receiver<discovery::Snapshot>,
    should_stop: fn() -> bool,
    wake: crate::plugins::runtime::Wake,
) -> io::Result<()> {
    let (initial_profiles, persistent) = initial;
    let profiles: BTreeMap<_, _> = initial_profiles
        .into_iter()
        .map(|entry| (entry.device.id, entry.profile))
        .collect();
    let plugin_registry = crate::plugins::registry()?;
    let mut status = Status::default();
    let settings_path = crate::settings::directory()?.join("settings.yaml");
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
        status,
        settings,
        settings_path,
        updates,
        wake,
        active: None,
        auto_attempted: BTreeMap::new(),
        metrics_started: Instant::now(),
        report_count: 0,
        submission_time: Duration::ZERO,
    };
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
        if let Some(devices) = discovered.try_iter().last()
            && runtime.status.refresh(
                devices,
                runtime.active.as_ref().map(|current| current.id.as_str()),
                &mut runtime.auto_attempted,
            )
        {
            let _ = runtime.updates.send(runtime.status.clone());
        }
        // 直通时只非阻塞检查命令；设备枚举在独立线程，不占用输入报告的处理时间。
        let command = if runtime.active.is_some() {
            match commands.try_recv() {
                Ok(command) => Some(command),
                Err(TryRecvError::Empty) => None,
                Err(TryRecvError::Disconnected) => break,
            }
        } else {
            match commands.recv_timeout(Duration::from_millis(100)) {
                Ok(command) => Some(command),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => break,
            }
        };
        let command = command.or_else(|| runtime.auto_command());
        runtime.sync_registry()?;
        if runtime.apply_command(command) {
            runtime.forward();
        }
    }
    runtime.close_active(None)
}

struct Runtime {
    profiles: BTreeMap<&'static str, Profile>,
    plugin_registry: Arc<Registry>,
    status: Status,
    active: Option<Active>,
    settings: Settings,
    settings_path: PathBuf,
    updates: Sender<Status>,
    wake: Wake,
    auto_attempted: BTreeMap<String, u64>,
    metrics_started: Instant,
    report_count: u32,
    submission_time: Duration,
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
                .contains_key(&device.id)
                && !self.auto_attempted.contains_key(&device.id)
                && self.profiles.contains_key(device.model.id)
        })?;
        Some(Command::SetEnabled {
            id: device.id.clone(),
            enabled: true,
        })
    }

    fn sync_registry(&mut self) -> io::Result<()> {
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
        let Some(model) = self
            .status
            .devices
            .iter()
            .find(|device| device.id == id)
            .map(|device| device.model)
        else {
            // 设备可能已拔出；下一个发现快照会移除对应卡片。
            return false;
        };
        let error = if !model.passthrough_supported {
            Some(i18n!(err_device_takeover_unsupported).to_owned())
        } else if self.active.is_some() {
            Some(i18n!(err_device_release_first).to_owned())
        } else if !self.profiles.contains_key(model.id) {
            Some(i18n!(err_device_no_profile).to_owned())
        } else {
            None
        };
        if let Some(error) = error {
            self.status
                .set(&self.updates, &id, Phase::Failed(error), None);
            return false;
        }
        let previously_enabled = self.settings.controller_state.mapped.contains_key(&id);
        self.status.set(&self.updates, &id, Phase::Starting, None);
        let plugins = PluginRuntime::new(&self.plugin_registry, self.wake.clone());
        let opened = hiding::remember_mapping(&self.settings_path, &id, Some(model.name))
            .and_then(|_| hiding::sync_persistent(&self.settings_path, None))
            .and_then(|next| {
                self.settings = next;
                self.status.remembered_devices =
                    self.settings.controller_state.remembered_devices();
                Session::open(model, &id)
            });
        match opened {
            Ok(device) => {
                self.status.plugin_diagnostics.clear();
                self.status.set(&self.updates, &id, Phase::Active, None);
                self.active = Some(Active::new(
                    id.clone(),
                    model,
                    device,
                    self.profiles[model.id].clone(),
                    plugins,
                ));
                self.metrics_started = Instant::now();
                self.report_count = 0;
                self.submission_time = Duration::ZERO;
            }
            Err(error) => {
                let restored = if previously_enabled {
                    Ok(self.settings.controller_state.clone())
                } else {
                    hiding::remember_mapping(&self.settings_path, &id, None)
                }
                .and_then(|state| {
                    self.settings.controller_state = state;
                    self.status.remembered_devices =
                        self.settings.controller_state.remembered_devices();
                    hiding::sync_persistent(&self.settings_path, None)
                });
                let error = match restored {
                    Ok(next) => {
                        self.settings = next;
                        self.status.remembered_devices =
                            self.settings.controller_state.remembered_devices();
                        error
                    }
                    Err(release_error) => io::Error::other(i18n!(
                        err_device_restore_after_error,
                        error = error,
                        release_error = release_error
                    )),
                };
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

    fn forward(&mut self) {
        if self.active.is_none() && !self.status.plugin_phases.is_empty() {
            self.status.plugin_phases.clear();
            let _ = self.updates.send(self.status.clone());
        }
        if let Some(current) = self.active.as_mut() {
            match current.forward() {
                Ok(received) => {
                    let phases = current.plugins.phases();
                    let phases_changed = self.status.plugin_phases != phases;
                    self.status.plugin_phases = phases;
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
                    if received {
                        self.report_count += 1;
                        self.submission_time += current.last_submission_time;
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
            return Ok(());
        };
        let id = current.id.clone();
        self.status.set(&self.updates, &id, Phase::Stopping, None);
        let result = match (failure, current.close()) {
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
