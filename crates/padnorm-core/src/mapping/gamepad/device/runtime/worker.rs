//! 设备线程：应用配置快照、处理会话启停并调度逐帧转发。

use std::collections::BTreeMap;
use std::io;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::Receiver;
use std::sync::mpsc::Sender;
use std::sync::mpsc::TryRecvError;
use std::time::Duration;
use std::time::Instant;

use padnorm_message::message;
use padnorm_platform::discovery::arrival_timestamp;
use padnorm_platform::discovery::bluetooth_disconnected;
use padnorm_platform::discovery::same_path;
use padnorm_platform::discovery::sdl_library;
use padnorm_platform::hiding::Preparation;
use padnorm_platform::wait::PollTimer;
use padnorm_platform::wait::Wake;

use super::super::hiding;
use super::super::sdl::Sdl;
use super::super::session::Session;
use super::active::Active;
use super::status::Metrics;
use super::status::Phase;
use super::status::Status;
use crate::files::catalog::watch::DeviceProfile;
use crate::files::catalog::watch::Update;
use crate::integrations::errors::to_text;
use crate::integrations::output::Category;
use crate::integrations::output::Output;
use crate::mapping::gamepad::DeviceError;
use crate::mapping::gamepad::discovery::Connection;
use crate::mapping::gamepad::discovery::DeviceInfo;
use crate::plugins::Registry;
use crate::settings::Settings;
use crate::settings::profile::Profile;

pub(super) const INPUT_POLL_INTERVAL: Duration = Duration::from_millis(1);
const IDLE_POLL_INTERVAL: Duration = Duration::from_millis(12);
const MISSING_INPUT_INTERVAL: Duration = Duration::from_millis(500);

#[derive(Clone, Debug)]
pub enum Command {
    SetEnabled {
        id: String,
        enabled: bool,
    },
    PluginsChanged {
        complete: Sender<()>,
    },
    StopPlugin {
        directory: std::path::PathBuf,
        complete: Sender<Result<(), DeviceError>>,
    },
}

pub(crate) fn run(
    commands: Receiver<Command>,
    output: Output,
    initial_profiles: Vec<DeviceProfile>,
    mapping_updates: Receiver<Update>,
    should_stop: impl Fn() -> bool,
    wake: Wake,
) -> io::Result<()> {
    let settings_path = crate::files::directory()?.join("settings.yaml");
    let persistent = hiding::sync_persistent(&settings_path, None);
    let library = sdl_library()?;
    let sdl = Sdl::open(&library)?;
    padnorm_platform::input::prepare();
    let profiles: BTreeMap<_, _> = initial_profiles
        .into_iter()
        .map(|entry| (entry.device.id, entry.profile))
        .collect();
    // 先读代数再取快照：记录的代数不超前于实际持有的快照，期间的发布不会丢失。
    let registry_version = crate::plugins::registry_version();
    let plugin_registry = crate::plugins::registry()?;
    let mut status = Status::new(output);
    let settings = match persistent {
        Ok(settings) => settings,
        Err(error) => {
            status.output.error(Category::Isolation, to_text(&error));
            let mut settings = crate::settings::Settings::current_at(&settings_path)?;
            // 隐藏未准备好时仍允许打开设置页修复，不能直接自动接管并暴露实体。
            settings.restore_mapping = false;
            settings
        }
    };
    status.set_remembered_devices(settings.controller_state.remembered_devices());
    let mut runtime = Runtime {
        profiles,
        plugin_registry,
        registry_version,
        status,
        settings,
        settings_path,
        wake,
        active: None,
        sdl,
        auto_attempted: BTreeMap::new(),
        next_missing_input_check: Instant::now(),
        metrics_started: Instant::now(),
        mapping_count: 0,
        mapping_time: Duration::ZERO,
        inventory: Inventory::default(),
    };
    let timer = PollTimer::new(INPUT_POLL_INTERVAL);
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
        if command.is_none() {
            runtime.restore_missing_input();
        }
        if runtime.apply_command(command) {
            runtime.forward(received);
        }
        // SDL 静止时仍需推进定时映射，命令和插件结果可以提前唤醒设备线程。
        if runtime.active.is_some() {
            timer.wait(&runtime.wake, IDLE_POLL_INTERVAL);
        } else {
            runtime.wake.wait(IDLE_POLL_INTERVAL);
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
    sdl: Sdl,
    settings: Settings,
    settings_path: PathBuf,
    wake: Wake,
    auto_attempted: BTreeMap<String, u64>,
    next_missing_input_check: Instant,
    metrics_started: Instant,
    mapping_count: u32,
    mapping_time: Duration,
    inventory: Inventory,
}

/// 设备清单缓存：代数只标记实际完成重建的清单，错误期间到达的拓扑变化留到恢复后重建。
#[derive(Default)]
struct Inventory {
    devices: Vec<DeviceInfo>,
    revision: u64,
    refreshed_active: Option<String>,
}

impl Inventory {
    /// 错误态一律刷新，由状态层按错误文本去重；本轮成功但状态层仍持有发现错误时
    /// 也必须刷新，让恢复轮清除错误。稳态只在拓扑或会话边界变化时刷新。
    fn needs_refresh(
        &self,
        revision: u64,
        error: bool,
        active_id: Option<&str>,
        pending_error: bool,
    ) -> bool {
        revision != self.revision
            || error
            || pending_error
            || active_id != self.refreshed_active.as_deref()
    }

    /// 重建清单并推进代数；只在成功取得清单时调用，错误分支不得推进代数。
    fn rebuild(&mut self, revision: u64, devices: Vec<DeviceInfo>) {
        self.devices = devices;
        self.revision = revision;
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
                    self.status
                        .output
                        .error(Category::Isolation, to_text(&error));
                }
            }
            Update::Profile(next) => {
                self.apply_profile(next.device.id, &next.profile);
                self.profiles.insert(next.device.id, next.profile);
            }
        }
    }

    fn apply_profile(&mut self, model_id: &str, profile: &Profile) {
        let Some(current) = self
            .active
            .as_mut()
            .filter(|current| current.model.id == model_id)
        else {
            return;
        };
        let kind = profile.output_kind(current.model);
        let previous = current.device.output_kind();
        if previous == Some(kind) {
            current.mapping.replace_if_changed(profile.clone());
            return;
        }

        let (switched, reopened) = match current.release_injected_inputs() {
            Ok(()) => current
                .device
                .switch_output(kind, &current.id, current.model, &mut self.sdl),
            Err(error) => (Err(error), false),
        };
        let reenumerated = reopened.then(|| current.id.clone());
        let failure = if current.device.output_kind().is_some() {
            let resumed = (|| {
                // 切换或回退后取当前实体样本，不能把暂停前的输出再次发送。
                self.sdl.poll(|_, _| {})?;
                let sample = self.sdl.sample(&current.id).copied().ok_or_else(|| {
                    io::Error::new(
                        io::ErrorKind::NotConnected,
                        DeviceError::Disconnected(current.model.name),
                    )
                })?;
                if switched.is_ok() {
                    current.mapping.replace_if_changed(profile.clone());
                }
                if let Some(device) = self.sdl.devices().find(|device| device.id == current.id) {
                    current.mapping.set_input_capabilities(device.capabilities);
                }
                current.forward(Some(sample)).map(drop)
            })();
            match resumed {
                Ok(()) => {
                    if let Err(error) = switched {
                        self.status.output.error(Category::Mapping, to_text(&error));
                    }
                    None
                }
                Err(error) => {
                    crate::with_cleanup(switched, Err(error), crate::Cleanup::Device).err()
                }
            }
        } else {
            switched.err()
        };
        if let Some(error) = failure {
            let _ = self.close_active(Some(error));
        }
        if let Some(id) = reenumerated {
            // 也涵盖切换失败后的清理，避免本次重枚举触发自动接管。
            self.auto_attempted.insert(id, arrival_timestamp());
        }
    }

    fn sync_persistence(&mut self) -> io::Result<()> {
        let result = hiding::sync_persistent(
            &self.settings_path,
            self.active.as_ref().map(|current| current.id.as_str()),
        )
        .map(|settings| self.settings = settings);
        self.status
            .set_remembered_devices(self.settings.controller_state.remembered_devices());
        result
    }

    fn auto_command(&self) -> Option<Command> {
        if self.active.is_some()
            || !self.settings.restore_mapping
            || self.status.discovery_error.is_some()
        {
            return None;
        }
        let device = self
            .inventory
            .devices
            .iter()
            .filter(|device| {
                self.settings
                    .controller_state
                    .mapped
                    .contains_key(&device.id)
                    && !self.auto_attempted.contains_key(&device.id)
                    && device.can_takeover
                    && self.profiles.contains_key(device.model.id)
            })
            .min_by_key(|device| &device.id)?;
        Some(Command::SetEnabled {
            id: device.id.clone(),
            enabled: true,
        })
    }

    /// 设备树先到达时补回被持久隔离挡住的输入，再让 SDL 提供型号和能力。
    fn restore_missing_input(&mut self) {
        let now = Instant::now();
        if self.active.is_some()
            || !self.settings.restore_mapping
            || self.status.discovery_error.is_some()
            || now < self.next_missing_input_check
        {
            return;
        }
        self.next_missing_input_check = now + MISSING_INPUT_INTERVAL;
        let state = &self.settings.controller_state;
        let candidate = state.mapped.keys().find_map(|id| {
            if self.sdl.devices().any(|device| same_path(&device.id, id)) {
                return None;
            }
            let attempted = self.auto_attempted.get(id).copied().unwrap_or_default();
            Preparation::for_missing_input(id, attempted, &state.hidden_devices)
                .map(|preparation| (id.clone(), preparation))
        });
        let Some((id, preparation)) = candidate else {
            return;
        };
        match Session::recover_input(preparation, &id, &mut self.sdl, &self.status.output) {
            Ok(lease) => {
                self.pump_inputs();
                if self.enable(id.clone(), Some(lease)) {
                    return;
                }
            }
            Err(error) => self.status.output.error(Category::Device, to_text(&error)),
        }
        // 失败也记录结束时间，避免程序自己的重枚举再次触发恢复。
        self.auto_attempted.insert(id, arrival_timestamp());
    }

    fn sync_registry(&mut self) -> io::Result<()> {
        let version = crate::plugins::registry_version();
        if version == self.registry_version {
            return Ok(());
        }
        self.registry_version = version;
        let next_registry = crate::plugins::registry()?;
        if !std::sync::Arc::ptr_eq(&self.plugin_registry, &next_registry) {
            self.status.retain_plugin_diagnostics(|diagnostic| {
                diagnostic.plugin.as_ref().is_some_and(|id| {
                    self.plugin_registry.enabled(id) == next_registry.enabled(id)
                        && next_registry
                            .manifests()
                            .iter()
                            .any(|manifest| &manifest.guid == id)
                })
            });
            self.plugin_registry = next_registry;
            if let Some(current) = self.active.as_mut() {
                current.plugins.configure(&self.plugin_registry);
                current
                    .mapping
                    .set_plugin_registry(self.plugin_registry.clone());
            }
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
                        worker.join().map_err(|_| DeviceError::PluginReaperPanicked)
                    });
                    let _ = complete.send(result);
                });
            }
            Some(Command::SetEnabled { id, enabled: true }) => return self.enable(id, None),
            Some(Command::SetEnabled { id, enabled: false }) => return self.disable(id),
            None => {}
        }
        true
    }

    fn enable(&mut self, id: String, recovered: Option<hiding::HidingLease>) -> bool {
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
        if !device.can_takeover {
            self.status.set_session(
                &id,
                Phase::Failed(message::err_isolation_invalid_device()),
                None,
            );
            return false;
        }
        let model = device.model;
        let error = if self.active.is_some() {
            Some(message::err_device_release_first())
        } else if !self.profiles.contains_key(model.id) {
            Some(message::err_device_no_profile())
        } else {
            None
        };
        if let Some(error) = error {
            self.status.set_session(&id, Phase::Failed(error), None);
            return false;
        }
        if device.connection == Connection::Wireless && bluetooth_disconnected(&id) {
            // 点击到达时清单可能尚未刷新，接管前核实蓝牙链路。
            return false;
        }
        self.status.set_session(&id, Phase::Starting, None);
        let capabilities = device.capabilities;
        let profile = self.profiles[model.id].clone();
        let output = profile.output_kind(model);
        let opened = Session::open(
            &device,
            model,
            output,
            &mut self.sdl,
            &self.status.output,
            recovered,
        );
        let name = &device.name;
        let opened = opened.and_then(|(device, sample)| {
            let mut active = Active::new(
                id.clone(),
                model,
                device,
                profile,
                capabilities,
                self.plugin_registry.clone(),
                self.wake.clone(),
            );
            // 首次映射成功后才记住接管。
            let started = active
                .forward(Some(sample))
                .and_then(|_| hiding::remember_mapping(&self.settings_path, &id, Some(name)));
            let state = match started {
                Ok(state) => state,
                Err(error) => {
                    return crate::with_cleanup(
                        Err(error),
                        active.close(&self.sdl),
                        crate::Cleanup::Device,
                    );
                }
            };
            self.status
                .set_remembered_devices(state.remembered_devices());
            self.settings.controller_state = state;
            Ok(active)
        });
        match opened {
            Ok(active) => {
                self.status.retain_plugin_diagnostics(|_| false);
                self.status.set_session(&id, Phase::Active, None);
                self.active = Some(active);
                let _ = self.sdl.take_update_count(&id);
                self.metrics_started = Instant::now();
                self.mapping_count = 0;
                self.mapping_time = Duration::ZERO;
            }
            Err(error) => {
                self.status
                    .set_session(&id, Phase::Failed(to_text(&error)), None);
            }
        }
        // 以接管及其错误清理完成后的时间为边界，涵盖本次操作造成的全部重枚举。
        self.auto_attempted.insert(id, arrival_timestamp());
        true
    }

    fn disable(&mut self, id: String) -> bool {
        match hiding::remember_mapping(&self.settings_path, &id, None) {
            Ok(state) => {
                self.settings.controller_state = state;
            }
            Err(error) => {
                self.status
                    .set_session(&id, Phase::Failed(to_text(&error)), None);
                return false;
            }
        }
        if self.active.as_ref().is_some_and(|current| current.id == id) {
            let _ = self.close_active(None);
        } else {
            self.status.set_session(&id, Phase::Released, None);
        }
        if let Err(error) = self.sync_persistence() {
            self.status
                .output
                .error(Category::Isolation, to_text(&error));
        }
        true
    }

    fn pump_inputs(&mut self) -> bool {
        let mut failure = None;
        let mut received = false;
        let result = self.sdl.poll(|device, sample| {
            if let Some(current) = self.active.as_mut()
                && device.id == current.id
                && failure.is_none()
            {
                current.mapping.set_input_capabilities(device.capabilities);
                match current.forward(Some(*sample)) {
                    Ok(mapping_time) => {
                        received = true;
                        self.mapping_count += 1;
                        self.mapping_time += mapping_time;
                    }
                    Err(error) => failure = Some(error),
                }
            }
        });
        if let Err(error) = &result
            && self.active.is_some()
        {
            failure.get_or_insert_with(|| io::Error::other(to_text(error)));
        }
        let revision = self.sdl.revision();
        let inventory = result.and_then(|()| {
            if let Some(error) = self.sdl.discovery_error()
                && self.sdl.devices().next().is_none()
            {
                return Err(io::Error::other(error.to_owned()));
            }
            Ok(())
        });
        let active_id = self.active.as_ref().map(|current| current.id.as_str());
        if self.inventory.needs_refresh(
            revision,
            inventory.is_err(),
            active_id,
            self.status.discovery_error.is_some(),
        ) {
            self.inventory.refreshed_active = active_id.map(str::to_owned);
            let devices = match inventory {
                Err(error) => Err(error),
                Ok(()) => {
                    if revision != self.inventory.revision {
                        self.inventory
                            .rebuild(revision, self.sdl.devices().cloned().collect());
                    }
                    Ok(self.inventory.devices.as_slice())
                }
            };
            self.status
                .refresh(devices, active_id, &mut self.auto_attempted, |id| {
                    self.sdl.battery(id)
                });
        }
        for (id, battery) in self.sdl.take_battery_changes() {
            self.status.set_battery(id, battery);
        }
        if let Some(error) = failure {
            let _ = self.close_active(Some(error));
        } else if let Some(current) = self.active.as_ref()
            && self.sdl.sample(&current.id).is_none()
        {
            // 蓝牙重连可能复用同一个设备标识。
            self.auto_attempted.remove(&current.id);
            let _ = self.close_active(None);
        }
        received
    }

    fn forward(&mut self, received: bool) {
        if self.active.is_none() {
            self.status.set_plugin_phases(&BTreeMap::new());
        }
        if let Some(current) = self.active.as_mut() {
            let result = if received {
                Ok(())
            } else {
                current.forward(None).map(|mapping_time| {
                    self.mapping_count += 1;
                    self.mapping_time += mapping_time;
                })
            };
            match result {
                Ok(()) => {
                    current.device.feedback(&self.sdl, &current.id);
                    self.status.set_plugin_phases(current.plugins.phases());
                    let started = current.plugins.take_started();
                    if !started.is_empty() {
                        let worker_wake = self.wake.clone();
                        let output = self.status.output.clone();
                        let pending = crate::files::background::PendingSave::start();
                        std::thread::spawn(move || {
                            let _pending = pending;
                            crate::plugins::manager::record_usage(started, worker_wake, &output)
                        });
                    }
                    self.status
                        .record_plugin_diagnostics(current.plugins.diagnostics.drain(..));
                    let now = Instant::now();
                    let elapsed = now.duration_since(self.metrics_started);
                    if elapsed >= Duration::from_secs(1) {
                        let frequency_hz = self.sdl.take_update_count(&current.id).map(|count| {
                            (f64::from(count.get()) / elapsed.as_secs_f64()).round() as u32
                        });
                        self.status.set_session(
                            &current.id,
                            Phase::Active,
                            Some(Metrics {
                                frequency_hz,
                                mapping_time: self.mapping_time.checked_div(self.mapping_count),
                            }),
                        );
                        self.metrics_started = now;
                        self.mapping_count = 0;
                        self.mapping_time = Duration::ZERO;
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
        self.status.set_session(&id, Phase::Stopping, None);
        let result = crate::with_cleanup(
            failure.map_or(Ok(()), Err),
            current.close(&self.sdl),
            crate::Cleanup::Device,
        );
        let phase = match &result {
            Ok(()) => Phase::Released,
            Err(error) => Phase::Failed(to_text(error)),
        };
        self.status.set_session(&id, phase, None);
        result
    }
}

#[cfg(test)]
#[path = "../../../../../tests/src/mapping/gamepad/device/runtime/worker_test.rs"]
mod tests;
