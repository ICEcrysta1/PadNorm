//! 设备线程：发现实际连接的型号与实例，按命令接管并应用对应型号的映射。

use std::{
    collections::BTreeMap,
    io,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, RecvTimeoutError, Sender, TryRecvError},
    },
    thread,
    time::{Duration, Instant},
};

use super::{
    gamepad::{self, DeviceBackend, DeviceDefinition, InputReport, Transport},
    keyboard_mouse::{KeyboardOutput, MouseOutput},
};
use crate::mapping::{DeviceProfile, Mapper, Update};
use crate::plugins::{InputAdapter, runtime::Runtime as PluginRuntime};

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

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Phase {
    Released,
    Starting,
    Active,
    Stopping,
    Failed(String),
}

#[derive(Clone, Debug)]
pub(crate) struct DeviceStatus {
    /// HID 或 XUSB 接口路径标识实体实例，同型号的多只手柄也分别列出。
    pub id: String,
    pub arrival: u64,
    pub model: &'static DeviceDefinition,
    pub transport: Transport,
    pub phase: Phase,
    pub metrics: Option<Metrics>,
}

impl PartialEq for DeviceStatus {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
            && self.arrival == other.arrival
            && self.model.id == other.model.id
            && self.transport == other.transport
            && self.phase == other.phase
            && self.metrics == other.metrics
    }
}

impl Eq for DeviceStatus {}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Status {
    pub devices: Vec<DeviceStatus>,
    pub remembered_devices: BTreeMap<String, String>,
    pub discovery_error: Option<String>,
    pub mapping_errors: BTreeMap<Option<&'static str>, String>,
    /// 会话运行诊断；声明诊断归注册表中的插件目录所有。
    pub plugin_diagnostics: Vec<padnorm_plugin_api::Diagnostic>,
    pub plugin_phases: BTreeMap<String, crate::plugins::runtime::PluginPhase>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Metrics {
    pub frequency_hz: u32,
    // 成功报告提交虚拟输入队列的平均处理耗时，不是端到端输入延迟。
    pub conversion_time: Option<Duration>,
}

impl Status {
    fn record_plugin_diagnostics(
        &mut self,
        diagnostics: impl IntoIterator<Item = padnorm_plugin_api::Diagnostic>,
    ) -> bool {
        use padnorm_plugin_api::DiagnosticLevel;

        const WARNING_LIMIT: usize = 64;
        let mut changed = false;
        for diagnostic in diagnostics {
            if self.plugin_diagnostics.contains(&diagnostic) {
                continue;
            }
            if diagnostic.level == DiagnosticLevel::Warning
                && self
                    .plugin_diagnostics
                    .iter()
                    .filter(|item| item.level == DiagnosticLevel::Warning)
                    .count()
                    == WARNING_LIMIT
            {
                // 仅淘汰最旧警告，持续变化的日志不能挤掉错误诊断。
                let oldest = self
                    .plugin_diagnostics
                    .iter()
                    .position(|item| item.level == DiagnosticLevel::Warning)
                    .expect("警告历史已满");
                self.plugin_diagnostics.remove(oldest);
            }
            self.plugin_diagnostics.push(diagnostic);
            changed = true;
        }
        changed
    }

    fn set(&mut self, updates: &Sender<Self>, id: &str, phase: Phase, metrics: Option<Metrics>) {
        if let Some(device) = self.devices.iter_mut().find(|device| device.id == id)
            && (device.phase != phase || device.metrics != metrics)
        {
            device.phase = phase;
            device.metrics = metrics;
            // 窗口可能已关闭；资源仍由设备线程按退出信号释放。
            let _ = updates.send(self.clone());
        }
    }

    fn refresh(
        &mut self,
        devices: Result<Vec<DeviceStatus>, String>,
        active_id: Option<&str>,
        auto_attempted: &mut BTreeMap<String, u64>,
    ) -> bool {
        let mut devices = match devices {
            Ok(devices) => devices,
            Err(error) => {
                if self.discovery_error.as_ref() == Some(&error) {
                    return false;
                }
                self.discovery_error = Some(error);
                return true;
            }
        };
        let recovered = self.discovery_error.take().is_some();
        // LastArrivalDate 与尝试结束时间均为 FILETIME；内部重枚举和排队中的旧快照不能重新授权尝试。
        auto_attempted.retain(|id, completed| {
            devices
                .iter()
                .find(|device| &device.id == id)
                .is_none_or(|device| device.arrival <= *completed)
        });
        for previous in &self.devices {
            if let Some(device) = devices.iter_mut().find(|device| device.id == previous.id) {
                if device.arrival == previous.arrival
                    || active_id == Some(previous.id.as_str())
                    || auto_attempted.contains_key(&device.id)
                {
                    device.phase = previous.phase.clone();
                    device.metrics = previous.metrics;
                }
            } else if active_id == Some(previous.id.as_str()) {
                // 独占与 HID 重启期间枚举可能暂时不可见；存活由实际输入句柄判断。
                devices.push(previous.clone());
            }
        }
        devices.sort_by(|left, right| left.id.cmp(&right.id));
        if self.devices == devices {
            recovered
        } else {
            self.devices = devices;
            true
        }
    }
}

/// 将设备层发现结果转换为运行状态，不参与具体传输的枚举。
fn discover() -> io::Result<Vec<DeviceStatus>> {
    gamepad::discover()?
        .into_iter()
        .map(|device| {
            Ok(DeviceStatus {
                arrival: gamepad::hiding::device_arrival(&device.id)?,
                id: device.id,
                model: device.model,
                transport: device.transport,
                phase: Phase::Released,
                metrics: None,
            })
        })
        .collect()
}

struct Active {
    id: String,
    model: &'static DeviceDefinition,
    // 声明顺序确保异常退出时先释放键鼠输出，再释放手柄资源。
    keyboard: KeyboardOutput,
    mouse: MouseOutput,
    device: DeviceBackend,
    mapping: Mapper,
    plugins: PluginRuntime,
    last_report: Option<InputReport>,
    last_submission_time: Duration,
}

impl Active {
    fn forward(&mut self) -> io::Result<Option<InputReport>> {
        // 配置替换后的释放不依赖下一份实体报告，也不能等待 HID 读取超时。
        self.keyboard.sync(self.mapping.keyboard_state())?;
        self.mouse.sync(self.mapping.mouse_state())?;
        let changed = self.plugins.poll();
        // 结果更新也先取已就绪的实体输入，避免频繁插件更新饿死真实按下/释放。
        let next = self.device.read(self.plugins.wake.handle())?;
        if let Some(report) = next {
            self.last_report = Some(report);
        }
        if next.is_none() && !changed && !self.mapping.needs_plugin_reset() {
            return Ok(None);
        }
        let Some(report) = self.last_report else {
            return Ok(None);
        };
        // 包含映射、手柄提交和键鼠输出，不包含等待实体报告或系统消费队列的时间。
        let started = Instant::now();
        self.mapping.set_plugin_outputs(self.plugins.outputs());
        let mut mapped = if next.is_some() || self.mapping.needs_plugin_reset() {
            self.mapping.apply(&report)
        } else {
            self.mapping.remix()
        };
        let reset = self.mapping.take_plugin_reset();
        if reset {
            self.plugins.reset();
        }
        if next.is_some() || reset || self.plugins.needs_input() {
            let raw = match &report {
                InputReport::DualSense(report) => report.plugin_input(self.model.id)?,
                InputReport::Xbox(report) => report.plugin_input(self.model.id)?,
            };
            let frames = self
                .mapping
                .plugin_inputs(raw, self.mapping.plugin_registry());
            if self.plugins.input(frames) || reset {
                self.mapping.set_plugin_outputs(self.plugins.outputs());
                mapped = self.mapping.remix();
            }
        }
        self.device.submit(&mapped)?;
        self.keyboard.sync(self.mapping.keyboard_state())?;
        self.mouse.sync(self.mapping.mouse_state())?;
        self.last_submission_time = started.elapsed();
        Ok(next)
    }

    fn close(self) -> io::Result<()> {
        let Self {
            mut keyboard,
            mut mouse,
            device,
            mut plugins,
            ..
        } = self;
        let keyboard_result = keyboard.release();
        let mouse_result = mouse.release();
        drop(keyboard);
        drop(mouse);
        let stopped = plugins.stop();
        let device_result = device.close();
        for worker in stopped {
            let _ = worker.join();
        }
        let mut failure = None;
        for (context, result) in [
            (i18n!(err_device_release_keyboard), keyboard_result),
            (i18n!(err_device_release_mouse), mouse_result),
            (i18n!(err_device_restore), device_result),
        ] {
            if let Err(error) = result {
                failure = Some(match failure {
                    Some(previous) => io::Error::other(i18n!(
                        err_device_cleanup,
                        previous = previous,
                        context = context,
                        error = error
                    )),
                    None => error,
                });
            }
        }
        failure.map_or(Ok(()), Err)
    }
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
    let persistent = gamepad::hiding::sync_persistent(
        &crate::settings::directory()?.join("settings.yaml"),
        None,
    );
    let discovery_stop = AtomicBool::new(false);
    thread::scope(|scope| {
        let (sender, discovered) = mpsc::sync_channel(1);
        let discovery_stop = &discovery_stop;
        scope.spawn(move || {
            while !discovery_stop.load(Ordering::Relaxed) && !should_stop() {
                // 发现失败也上报；保留最后的设备列表，恢复后清除错误。
                let _ = sender.try_send(discover().map_err(|error| error.to_string()));
                for _ in 0..10 {
                    if discovery_stop.load(Ordering::Relaxed) || should_stop() {
                        break;
                    }
                    thread::sleep(Duration::from_millis(100));
                }
            }
        });
        struct StopDiscovery<'a>(&'a AtomicBool);
        impl Drop for StopDiscovery<'_> {
            fn drop(&mut self) {
                self.0.store(true, Ordering::Relaxed);
            }
        }
        let _stop_discovery = StopDiscovery(discovery_stop);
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
    discovered: Receiver<Result<Vec<DeviceStatus>, String>>,
    should_stop: fn() -> bool,
    wake: crate::plugins::runtime::Wake,
) -> io::Result<()> {
    let (initial_profiles, persistent) = initial;
    let mut profiles: BTreeMap<_, _> = initial_profiles
        .into_iter()
        .map(|entry| (entry.device.id, entry.profile))
        .collect();
    let mut plugin_registry = crate::plugins::registry()?;
    let mut status = Status::default();
    let mut active: Option<Active> = None;
    let mut metrics_started = Instant::now();
    let mut report_count = 0u32;
    let mut submission_time = Duration::ZERO;
    let settings_path = crate::settings::directory()?.join("settings.yaml");
    let mut settings = match persistent {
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
    let mut auto_attempted = BTreeMap::new();
    loop {
        // 清除后再检查停止和命令，避免等待前清掉刚到达的通知。
        wake.clear();
        if should_stop() {
            break;
        }
        // 只在完整报告之间应用同型号配置，切换界面不会改动另一型号的实际映射。
        for next in mapping_updates.try_iter() {
            match next {
                Update::Persistence => {
                    let refreshed = (|| {
                        let next = crate::settings::Settings::current_at(&settings_path)?;
                        if !settings.restore_mapping && next.restore_mapping {
                            auto_attempted.clear();
                        } else {
                            auto_attempted
                                .retain(|id, _| next.controller_state.mapped.contains_key(id));
                        }
                        // 映射意图已保存就立即采用；驱动清理失败也不能重新接管已取消的设备。
                        settings = next;
                        status.remembered_devices = settings.controller_state.remembered_devices();
                        if active.as_ref().is_some_and(|current| {
                            !settings.controller_state.mapped.contains_key(&current.id)
                        }) {
                            let current = active.take().expect("已取得待取消的映射设备");
                            let id = current.id.clone();
                            status.set(&updates, &id, Phase::Stopping, None);
                            let phase = match current.close() {
                                Ok(()) => Phase::Released,
                                Err(error) => Phase::Failed(error.to_string()),
                            };
                            status.set(&updates, &id, phase, None);
                        }
                        gamepad::hiding::sync_persistent(
                            &settings_path,
                            active.as_ref().map(|current| current.id.as_str()),
                        )
                    })();
                    match refreshed {
                        Ok(next) => {
                            settings = next;
                            status.remembered_devices =
                                settings.controller_state.remembered_devices();
                            status.mapping_errors.remove(&None);
                        }
                        Err(error) => {
                            status.mapping_errors.insert(None, error.to_string());
                        }
                    }
                    let _ = updates.send(status.clone());
                }
                Update::Profile(next) => {
                    if status
                        .mapping_errors
                        .remove(&Some(next.device.id))
                        .is_some()
                    {
                        let _ = updates.send(status.clone());
                    }
                    if let Some(current) = active.as_mut()
                        && current.model.id == next.device.id
                    {
                        current.mapping.replace(next.profile.clone());
                    }
                    profiles.insert(next.device.id, next.profile);
                }
                Update::Error { device, error } => {
                    if let Some(error) = error {
                        status.mapping_errors.insert(device, error);
                    } else {
                        status.mapping_errors.remove(&device);
                    }
                    let _ = updates.send(status.clone());
                }
            }
        }
        if let Some(devices) = discovered.try_iter().last()
            && status.refresh(
                devices,
                active.as_ref().map(|current| current.id.as_str()),
                &mut auto_attempted,
            )
        {
            let _ = updates.send(status.clone());
        }
        // 直通时只非阻塞检查命令；设备枚举在独立线程，不占用输入报告的处理时间。
        let command = if active.is_some() {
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
        let command = command.or_else(|| {
            if active.is_some() || !settings.restore_mapping {
                return None;
            }
            let device = status.devices.iter().find(|device| {
                settings.controller_state.mapped.contains_key(&device.id)
                    && !auto_attempted.contains_key(&device.id)
                    && profiles.contains_key(device.model.id)
            })?;
            Some(Command::SetEnabled {
                id: device.id.clone(),
                enabled: true,
            })
        });
        let next_registry = crate::plugins::registry()?;
        if !std::sync::Arc::ptr_eq(&plugin_registry, &next_registry) {
            status.plugin_diagnostics.retain(|diagnostic| {
                diagnostic
                    .plugin
                    .as_ref()
                    .is_none_or(|id| plugin_registry.enabled(id) == next_registry.enabled(id))
            });
            plugin_registry = next_registry;
            if let Some(current) = active.as_mut() {
                current.plugins.configure(&plugin_registry);
                current.mapping.set_plugin_registry(plugin_registry.clone());
            }
            status.plugin_diagnostics.retain(|item| {
                item.plugin.as_ref().is_some_and(|id| {
                    plugin_registry
                        .manifests()
                        .iter()
                        .any(|manifest| &manifest.guid == id)
                })
            });
            let _ = updates.send(status.clone());
        }
        match command {
            Some(Command::PluginsChanged { complete }) => {
                let _ = complete.send(());
            }
            Some(Command::StopPlugin {
                directory,
                complete,
            }) => {
                let workers = active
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
            Some(Command::SetEnabled { id, enabled: true }) => {
                if active.as_ref().is_some_and(|current| current.id == id) {
                    continue;
                }
                let Some(model) = status
                    .devices
                    .iter()
                    .find(|device| device.id == id)
                    .map(|device| device.model)
                else {
                    // 设备可能已拔出；下一个发现快照会移除对应卡片。
                    continue;
                };
                let error = if !model.passthrough_supported {
                    Some(i18n!(err_device_takeover_unsupported).to_owned())
                } else if active.is_some() {
                    Some(i18n!(err_device_release_first).to_owned())
                } else if !profiles.contains_key(model.id) {
                    Some(i18n!(err_device_no_profile).to_owned())
                } else {
                    None
                };
                if let Some(error) = error {
                    status.set(&updates, &id, Phase::Failed(error), None);
                    continue;
                }
                let previously_enabled = settings.controller_state.mapped.contains_key(&id);
                status.set(&updates, &id, Phase::Starting, None);
                let plugins = PluginRuntime::new(&plugin_registry, wake.clone());
                let opened =
                    gamepad::hiding::remember_mapping(&settings_path, &id, Some(model.name))
                        .and_then(|_| gamepad::hiding::sync_persistent(&settings_path, None))
                        .and_then(|next| {
                            settings = next;
                            status.remembered_devices =
                                settings.controller_state.remembered_devices();
                            DeviceBackend::open(model, &id)
                        });
                match opened {
                    Ok(device) => {
                        status.plugin_diagnostics.clear();
                        status.set(&updates, &id, Phase::Active, None);
                        active = Some(Active {
                            id: id.clone(),
                            model,
                            keyboard: KeyboardOutput::default(),
                            mouse: MouseOutput::default(),
                            device,
                            mapping: Mapper::new(profiles[model.id].clone()),
                            plugins,
                            last_report: None,
                            last_submission_time: Duration::ZERO,
                        });
                        metrics_started = Instant::now();
                        report_count = 0;
                        submission_time = Duration::ZERO;
                    }
                    Err(error) => {
                        let restored = if previously_enabled {
                            Ok(settings.controller_state.clone())
                        } else {
                            gamepad::hiding::remember_mapping(&settings_path, &id, None)
                        }
                        .and_then(|state| {
                            settings.controller_state = state;
                            status.remembered_devices =
                                settings.controller_state.remembered_devices();
                            gamepad::hiding::sync_persistent(&settings_path, None)
                        });
                        let error = match restored {
                            Ok(next) => {
                                settings = next;
                                status.remembered_devices =
                                    settings.controller_state.remembered_devices();
                                error
                            }
                            Err(release_error) => io::Error::other(i18n!(
                                err_device_restore_after_error,
                                error = error,
                                release_error = release_error
                            )),
                        };
                        status.set(&updates, &id, Phase::Failed(error.to_string()), None);
                    }
                }
                // 以接管及其错误清理完成后的时间为边界，涵盖本次操作造成的全部重枚举。
                let mut completed = windows_sys::Win32::Foundation::FILETIME::default();
                unsafe {
                    windows_sys::Win32::System::SystemInformation::GetSystemTimeAsFileTime(
                        &mut completed,
                    );
                }
                auto_attempted.insert(
                    id,
                    (u64::from(completed.dwHighDateTime) << 32)
                        | u64::from(completed.dwLowDateTime),
                );
            }
            Some(Command::SetEnabled { id, enabled: false }) => {
                match gamepad::hiding::remember_mapping(&settings_path, &id, None) {
                    Ok(state) => {
                        settings.controller_state = state;
                        status.remembered_devices = settings.controller_state.remembered_devices();
                    }
                    Err(error) => {
                        status.set(&updates, &id, Phase::Failed(error.to_string()), None);
                        status.mapping_errors.insert(None, error.to_string());
                        let _ = updates.send(status.clone());
                        continue;
                    }
                }
                if active.as_ref().is_some_and(|current| current.id == id) {
                    let current = active.take().expect("已取得直通设备");
                    status.set(&updates, &id, Phase::Stopping, None);
                    let phase = match current.close() {
                        Ok(()) => Phase::Released,
                        Err(error) => Phase::Failed(error.to_string()),
                    };
                    status.set(&updates, &id, phase, None);
                } else {
                    status.set(&updates, &id, Phase::Released, None);
                }
                match gamepad::hiding::sync_persistent(
                    &settings_path,
                    active.as_ref().map(|current| current.id.as_str()),
                ) {
                    Ok(next) => {
                        settings = next;
                        status.remembered_devices = settings.controller_state.remembered_devices();
                        status.mapping_errors.remove(&None);
                    }
                    Err(error) => {
                        status.mapping_errors.insert(None, error.to_string());
                    }
                }
                let _ = updates.send(status.clone());
            }
            None => {}
        }
        if active.is_none() && !status.plugin_phases.is_empty() {
            status.plugin_phases.clear();
            let _ = updates.send(status.clone());
        }
        if let Some(current) = active.as_mut() {
            match current.forward() {
                Ok(report) => {
                    let phases = current.plugins.phases();
                    let phases_changed = status.plugin_phases != phases;
                    status.plugin_phases = phases;
                    let started = current.plugins.take_started();
                    if !started.is_empty() {
                        let wake = wake.clone();
                        std::thread::spawn(move || {
                            crate::plugins::manager::record_usage(started, wake)
                        });
                    }
                    if status.record_plugin_diagnostics(current.plugins.diagnostics.drain(..))
                        || phases_changed
                    {
                        let _ = updates.send(status.clone());
                    }
                    if report.is_some() {
                        report_count += 1;
                        submission_time += current.last_submission_time;
                    }
                    let now = Instant::now();
                    let elapsed = now.duration_since(metrics_started);
                    if elapsed >= Duration::from_secs(1) {
                        status.set(
                            &updates,
                            &current.id,
                            Phase::Active,
                            Some(Metrics {
                                frequency_hz: (f64::from(report_count) / elapsed.as_secs_f64())
                                    .round() as u32,
                                conversion_time: submission_time.checked_div(report_count),
                            }),
                        );
                        metrics_started = now;
                        report_count = 0;
                        submission_time = Duration::ZERO;
                    }
                }
                Err(error) => {
                    let current = active.take().expect("已取得直通设备");
                    let id = current.id.clone();
                    status.set(&updates, &id, Phase::Stopping, None);
                    let error = match current.close() {
                        Ok(()) => error,
                        Err(release_error) => io::Error::other(i18n!(
                            err_device_restore_after_error,
                            error = error,
                            release_error = release_error
                        )),
                    };
                    status.set(&updates, &id, Phase::Failed(error.to_string()), None);
                }
            }
        }
    }
    if let Some(current) = active {
        let id = current.id.clone();
        status.set(&updates, &id, Phase::Stopping, None);
        match current.close() {
            Ok(()) => status.set(&updates, &id, Phase::Released, None),
            Err(error) => {
                status.set(&updates, &id, Phase::Failed(error.to_string()), None);
                return Err(error);
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::devices::gamepad::DEVICES;

    #[test]
    fn plugin_warning_history_stays_bounded_without_evicting_errors() {
        use padnorm_plugin_api::{Diagnostic, DiagnosticLevel};

        let mut status = Status::default();
        let error = Diagnostic {
            plugin: Some("first".into()),
            level: DiagnosticLevel::Error,
            message: "插件初始化失败".into(),
        };
        assert!(status.record_plugin_diagnostics([error.clone()]));
        for batch in 0..100 {
            let warnings = (batch * 100..(batch + 1) * 100).map(|index| Diagnostic {
                plugin: Some("first".into()),
                level: DiagnosticLevel::Warning,
                message: format!("警告计数 {index}"),
            });
            assert!(status.record_plugin_diagnostics(warnings));
            assert_eq!(status.plugin_diagnostics.len(), 65);
            assert_eq!(status.plugin_diagnostics[0], error);
        }
        assert_eq!(status.plugin_diagnostics[1].message, "警告计数 9936");
        assert_eq!(
            status.plugin_diagnostics.last().unwrap().message,
            "警告计数 9999"
        );
        // 当前历史中的重复消息不触发整份状态克隆和 UI 更新。
        assert!(!status.record_plugin_diagnostics(status.plugin_diagnostics.clone()));
        assert!(!status.record_plugin_diagnostics([]));
        let later_error = Diagnostic {
            plugin: Some("second".into()),
            level: DiagnosticLevel::Error,
            message: "另一个插件运行失败".into(),
        };
        assert!(status.record_plugin_diagnostics([
            later_error.clone(),
            Diagnostic {
                plugin: Some("first".into()),
                level: DiagnosticLevel::Warning,
                message: "新的警告".into(),
            }
        ]));
        assert_eq!(status.plugin_diagnostics.len(), 66);
        assert!(status.plugin_diagnostics.contains(&error));
        assert!(status.plugin_diagnostics.contains(&later_error));
        assert_eq!(status.plugin_diagnostics[1].message, "警告计数 9937");
        let warning = status.plugin_diagnostics.last().unwrap().clone();
        let other_source = Diagnostic {
            plugin: Some("second".into()),
            ..warning.clone()
        };
        assert!(status.record_plugin_diagnostics([other_source.clone()]));
        assert!(status.plugin_diagnostics.contains(&warning));
        assert!(status.plugin_diagnostics.contains(&other_source));
        assert_eq!(status.plugin_diagnostics.len(), 66);
    }

    #[test]
    fn inventory_tracks_instances_and_keeps_only_the_active_hidden_device() {
        let first = DeviceStatus {
            id: "physical-one".into(),
            arrival: 1,
            model: DEVICES[0],
            transport: Transport::Bluetooth,
            phase: Phase::Active,
            metrics: None,
        };
        let second = DeviceStatus {
            id: "physical-two".into(),
            transport: Transport::Usb,
            phase: Phase::Released,
            ..first.clone()
        };
        let mut status = Status {
            devices: vec![first.clone(), second],
            ..Status::default()
        };
        let mut attempts = BTreeMap::new();
        assert!(status.refresh(Err("枚举失败".into()), Some(&first.id), &mut attempts));
        assert_eq!(status.devices.len(), 2);
        assert!(!status.refresh(Err("枚举失败".into()), Some(&first.id), &mut attempts));
        assert!(status.refresh(Ok(Vec::new()), Some(&first.id), &mut attempts));
        assert!(status.discovery_error.is_none());
        assert_eq!(status.devices, vec![first]);
        assert!(status.refresh(Ok(Vec::new()), None, &mut attempts));
        assert!(status.devices.is_empty());
    }

    #[test]
    fn takeover_reenumeration_keeps_attempt_until_a_later_physical_connection() {
        let failed = DeviceStatus {
            id: "usb-controller".into(),
            arrival: 10,
            model: DEVICES[0],
            transport: Transport::Usb,
            phase: Phase::Failed("虚拟设备初始化失败".into()),
            metrics: None,
        };
        let mut status = Status {
            devices: vec![failed.clone()],
            ..Status::default()
        };
        // 接管在时间30结束，内部USB重枚举在时间20到达；旧快照可能更晚才进入设备线程。
        let mut attempts = BTreeMap::from([(failed.id.clone(), 30)]);
        for arrival in [20, 10, 30] {
            let next = DeviceStatus {
                arrival,
                phase: Phase::Released,
                ..failed.clone()
            };
            status.refresh(Ok(vec![next]), None, &mut attempts);
            assert!(attempts.contains_key(&failed.id));
            assert_eq!(status.devices[0].phase, failed.phase);
        }
        status.refresh(Ok(Vec::new()), None, &mut attempts);
        assert!(attempts.contains_key(&failed.id));
        assert!(status.devices.is_empty());
        status.refresh(Err("枚举失败".into()), None, &mut attempts);
        assert!(attempts.contains_key(&failed.id));
        let reconnected = DeviceStatus {
            arrival: 40,
            phase: Phase::Released,
            ..failed.clone()
        };
        status.refresh(Ok(vec![reconnected]), None, &mut attempts);
        assert!(!attempts.contains_key(&failed.id));
        assert_eq!(status.devices[0].phase, Phase::Released);
    }
}
