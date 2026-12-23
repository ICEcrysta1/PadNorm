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

use padnorm_gamepad::discovery::DeviceInfo;
use padnorm_message::message;
use padnorm_platform::discovery::arrival_timestamp;
use padnorm_platform::discovery::same_path;
use padnorm_platform::gamepad::Changes;
use padnorm_platform::gamepad::Gamepads;
use padnorm_platform::gamepad::find_by_path;
use padnorm_platform::wait::PollTimer;
use padnorm_platform::wait::Wake;

use super::active::Active;
use super::hiding;
use super::session::Session;
use super::status::Metrics;
use super::status::Phase;
use super::status::Status;
use crate::files::catalog::Snapshot;
use crate::files::watch::Update;
use crate::integrations::errors::to_text;
use crate::integrations::output::Category;
use crate::integrations::output::Output;
use crate::mapping::gamepad::DeviceError;
use crate::plugins::Registry;
use crate::settings::Settings;
use crate::settings::profile::Profile;

pub(super) const INPUT_POLL_INTERVAL: Duration = Duration::from_millis(1);
const IDLE_POLL_INTERVAL: Duration = Duration::from_millis(12);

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
    profiles: BTreeMap<&'static str, Arc<Snapshot>>,
    mapping_updates: Receiver<Update>,
    should_stop: impl Fn() -> bool,
    wake: Wake,
) -> io::Result<()> {
    let settings_path = Settings::path()?;
    let persistent = hiding::sync_persistent(&settings_path, None);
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
    let state = &settings.controller_state;
    let pads = Gamepads::open(
        settings.restore_mapping.then_some(&state.mapped),
        &state.hidden_devices,
    )
    .map_err(hiding::device_error)?;
    let mut runtime = Runtime {
        profiles,
        plugin_registry,
        registry_version,
        status,
        settings,
        settings_path,
        wake,
        active: None,
        pads,
        auto_attempted: BTreeMap::new(),

        metrics_started: Instant::now(),
        mapping_count: 0,
        mapping_time: Duration::ZERO,
    };
    let timer = PollTimer::new(INPUT_POLL_INTERVAL);
    loop {
        // 清除后再检查停止和命令，避免等待前清掉刚到达的通知。
        runtime.wake.clear();
        if should_stop() {
            break;
        }
        // 配置切换、实体采样和静止时的定时映射都要在监护有效时执行。
        if let Err(error) = runtime.pads.check_isolation() {
            let _ = runtime.close_active(Some(hiding::device_error(error)));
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
        if let Err(error) = runtime.sync_registry() {
            return runtime.close_active(Some(error));
        }
        let forward = match command {
            Some(command) => runtime.apply_command(command),
            None => runtime.auto_enable(),
        };
        if forward {
            runtime.forward(received);
        }
        // 手柄静止时仍需推进定时映射，命令和插件结果可以提前唤醒设备线程。
        if runtime.active.is_some() {
            timer.wait(&runtime.wake, IDLE_POLL_INTERVAL);
        } else {
            runtime.wake.wait(IDLE_POLL_INTERVAL);
        }
    }
    runtime.close_active(None)
}

struct Runtime {
    profiles: BTreeMap<&'static str, Arc<Snapshot>>,
    plugin_registry: Arc<Registry>,
    registry_version: u64,
    status: Status,
    active: Option<Active>,
    pads: Gamepads,
    settings: Settings,
    settings_path: PathBuf,
    wake: Wake,
    auto_attempted: BTreeMap<String, u64>,

    metrics_started: Instant,
    mapping_count: u32,
    mapping_time: Duration,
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
                        self.auto_attempted.retain(|id, _| {
                            find_by_path(&next.controller_state.mapped, id).is_some()
                        });
                    }
                    // 驱动清理失败也不能重新接管已经取消映射的设备。
                    self.settings = next;
                    if self.active.as_ref().is_some_and(|current| {
                        find_by_path(&self.settings.controller_state.mapped, &current.id).is_none()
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
                self.profiles.insert(next.device.id, next);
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
            current.mapping.replace(profile.for_output(kind));
            return;
        }

        let id = current.id.clone();
        let switched = (|| {
            current.release_inputs()?;
            let (sample, capabilities, failed) =
                current.device.switch_output(kind, &mut self.pads)?;
            if let Some(error) = failed {
                self.status.output.error(Category::Mapping, to_text(&error));
            } else {
                current.mapping.replace(profile.for_output(kind));
            }
            current.mapping.set_input_capabilities(capabilities);
            current.forward(Some(sample)).map(drop)
        })();
        if let Err(error) = switched {
            let error = if error.kind() == io::ErrorKind::NotConnected {
                io::Error::new(error.kind(), DeviceError::Disconnected(current.model.name))
            } else {
                error
            };
            let _ = self.close_active(Some(error));
        }
        // 切换和回退都可能触发重枚举，尝试边界取清理完成的时刻。
        self.record_attempt(id);
    }

    fn record_attempt(&mut self, id: String) {
        self.auto_attempted.retain(|key, _| !same_path(key, &id));
        self.auto_attempted.insert(id, arrival_timestamp());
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

    fn auto_enable(&mut self) -> bool {
        if self.active.is_some() || !self.settings.restore_mapping {
            return true;
        }
        let state = &self.settings.controller_state;
        let candidate = self.pads.candidate(
            &state.mapped,
            &state.hidden_devices,
            &self.auto_attempted,
            |device| self.profiles.contains_key(device.model.id),
        );
        candidate.is_none_or(|device| {
            // 授权后 SDL 可能改用另一个接口，恢复意图仍以原候选为准。
            let remembered_id = device.id.clone();
            self.enable(device, Some(&remembered_id))
        })
    }

    fn sync_registry(&mut self) -> io::Result<()> {
        let version = crate::plugins::registry_version();
        if version == self.registry_version {
            return Ok(());
        }
        let next_registry = crate::plugins::registry()?;
        self.registry_version = version;
        if !std::sync::Arc::ptr_eq(&self.plugin_registry, &next_registry) {
            self.status.retain_plugin_diagnostics(|diagnostic| {
                diagnostic
                    .plugin
                    .as_deref()
                    .is_some_and(|id| next_registry.retains_session(&self.plugin_registry, id))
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

    fn apply_command(&mut self, command: Command) -> bool {
        match command {
            Command::PluginsChanged { complete } => {
                let _ = complete.send(());
            }
            Command::StopPlugin {
                directory,
                complete,
            } => {
                // 目录切换期间手柄可能重连，设备线程在收到下一份快照前不能重启该插件。
                self.plugin_registry.suspend_directory(&directory);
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
            Command::SetEnabled { id, enabled: true } => {
                return self
                    .status
                    .devices
                    .iter()
                    .find(|device| same_path(&device.info.id, &id))
                    .map(|device| device.info.clone())
                    .is_some_and(|device| self.enable(device, None));
            }
            Command::SetEnabled { id, enabled: false } => return self.disable(id),
        }
        true
    }

    fn enable(&mut self, mut expected: DeviceInfo, restore_id: Option<&str>) -> bool {
        let id = &expected.id;
        if let Some(current) = &self.active {
            if !same_path(&current.id, id) {
                self.status.set_session(
                    id,
                    Phase::Failed(message::err_device_release_first()),
                    None,
                );
            }
            return false;
        }
        if !expected.can_takeover {
            self.status.set_session(
                id,
                Phase::Failed(message::err_isolation_invalid_device()),
                None,
            );
            return false;
        }
        self.status.set_session(id, Phase::Starting, None);
        let authorization = match self.pads.authorize(&mut expected) {
            Ok(Some(authorization)) => authorization,
            stopped => {
                let phase = stopped
                    .err()
                    .map_or(Phase::Released, |error| Phase::Failed(to_text(&error)));
                self.record_attempt(expected.id.clone());
                self.status.set_session(&expected.id, phase, None);
                return false;
            }
        };
        let id = &expected.id;
        let Some(snapshot) = self.profiles.get(expected.model.id) else {
            self.status
                .set_session(id, Phase::Failed(message::err_device_no_profile()), None);
            return false;
        };
        let profile = &snapshot.profile;
        let kind = profile.output_kind(expected.model);
        let opened = Session::open(
            &expected,
            authorization,
            &mut self.pads,
            &self.status.output,
            kind,
        );
        let opened = opened.and_then(|(session, device, sample)| {
            let mut active = Active::new(
                &device,
                session,
                profile.for_output(kind),
                self.plugin_registry.clone(),
                self.wake.clone(),
            );
            let started = (|| {
                // 授权和挂接可能耗时很久，已取消的恢复不应发送首帧。
                if let Some(original) = restore_id
                    && !hiding::can_restore(&Settings::current_at(&self.settings_path)?, original)
                {
                    return Ok(None);
                }
                active.forward(Some(sample))?;
                hiding::remember_mapping(&self.settings_path, &device, restore_id)
            })();
            match started {
                Ok(Some(state)) => {
                    self.status
                        .set_remembered_devices(state.remembered_devices());
                    self.settings.controller_state = state;
                    Ok(Some(active))
                }
                stopped => crate::with_cleanup(
                    stopped.map(|_| None),
                    active.close(&mut self.pads),
                    crate::Cleanup::Device,
                ),
            }
        });
        // 接管期间可能重新枚举，发布最新设备信息后再设置会话状态。
        self.record_attempt(id.clone());
        let changes = self.pads.changes();
        self.refresh_inventory(changes);
        match opened {
            Ok(Some(active)) => {
                self.status.retain_plugin_diagnostics(|_| false);
                self.status.set_session(id, Phase::Active, None);
                self.active = Some(active);
                self.metrics_started = Instant::now();
                self.mapping_count = 0;
                self.mapping_time = Duration::ZERO;
            }
            Ok(None) => self.status.set_session(id, Phase::Released, None),
            Err(error) => self
                .status
                .set_session(id, Phase::Failed(to_text(&error)), None),
        }
        true
    }

    fn disable(&mut self, id: String) -> bool {
        match Settings::save_controller_state_at(&self.settings_path, |state| {
            state.set_mapping(&id, None);
        }) {
            Ok(state) => {
                self.settings.controller_state = state;
            }
            Err(error) => {
                self.status
                    .set_session(&id, Phase::Failed(to_text(&error)), None);
                return false;
            }
        }
        if self
            .active
            .as_ref()
            .is_some_and(|current| same_path(&current.id, &id))
        {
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
        let changes = self.pads.dispatch(|capabilities, sample| {
            if let Some(current) = self.active.as_mut()
                && failure.is_none()
            {
                current.mapping.set_input_capabilities(capabilities);
                match current.forward(Some(sample)) {
                    Ok(mapping_time) => {
                        received = true;
                        self.mapping_count += 1;
                        self.mapping_time += mapping_time;
                    }
                    Err(error) => failure = Some(error),
                }
            }
        });
        if let Some(Err(error)) = &changes.devices
            && self.active.is_some()
        {
            failure.get_or_insert_with(|| io::Error::other(to_text(error)));
        }
        let disconnected = changes.disconnected;
        self.refresh_inventory(changes);
        if let Some(error) = failure {
            let _ = self.close_active(Some(error));
        } else if disconnected && let Some(current) = &self.active {
            self.auto_attempted
                .retain(|id, _| !same_path(id, &current.id));
            let _ = self.close_active(None);
        }
        received
    }

    fn refresh_inventory(&mut self, changes: Changes) {
        if let Some(devices) = changes.devices {
            self.status.refresh(
                devices,
                self.active.as_ref().map(|current| current.id.as_str()),
                &mut self.auto_attempted,
            );
        }
        for (id, battery) in changes.batteries {
            self.status.set_battery(&id, battery);
        }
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
                    current.device.feedback(&mut self.pads);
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
                        let frequency_hz = self.pads.frequency(elapsed);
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
            current.close(&mut self.pads),
            crate::Cleanup::Device,
        );
        let phase = match &result {
            Ok(()) => Phase::Released,
            Err(error) => {
                // 恢复权限引起的重枚举不能触发同一设备再次自动接管。
                self.record_attempt(id.clone());
                Phase::Failed(to_text(error))
            }
        };
        self.status.set_session(&id, phase, None);
        result
    }
}
