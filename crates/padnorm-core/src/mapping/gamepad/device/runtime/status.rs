//! 实例状态、发现快照及有界诊断。

use std::collections::BTreeMap;
use std::time::Duration;

use padnorm_message::Text;

use crate::integrations::output::Category;
use crate::integrations::output::Event;
use crate::integrations::output::Output;
use crate::mapping::gamepad::discovery::DeviceInfo;
use crate::plugins::Diagnostic;
use crate::plugins::runtime::PluginPhase;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Battery {
    Unknown,
    NoBattery,
    Percent(u8),
    Estimated(u8),
    UnknownLevel,
}

impl Battery {
    fn with_previous(self, previous: Self) -> Self {
        match self {
            Self::Unknown => previous,
            reading => reading,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Phase {
    Released,
    Starting,
    Active,
    Stopping,
    Failed(Text),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeviceStatus {
    pub info: DeviceInfo,
    pub battery: Battery,
    pub phase: Phase,
    pub metrics: Option<Metrics>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DeviceUpdate {
    Inventory(Vec<DeviceStatus>),
    Battery {
        id: String,
        battery: Battery,
    },
    Session {
        id: String,
        phase: Phase,
        metrics: Option<Metrics>,
    },
}

pub(super) struct Status {
    pub(super) output: Output,
    pub(super) devices: Vec<DeviceStatus>,
    /// 发现错误驱动恢复轮刷新；显示出口按当前语言翻译错误。
    pub(super) discovery_error: Option<Text>,
    remembered_devices: BTreeMap<String, String>,
    plugin_diagnostics: Vec<Diagnostic>,
    plugin_phases: BTreeMap<String, PluginPhase>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Metrics {
    /// SDL 可提供连续传感器报告时的观测频率；按键和轴变化不能代表实体回报率。
    pub frequency_hz: Option<u32>,
    /// 输入事件和静止期间定时映射在原生提交前的平均处理耗时。
    pub mapping_time: Option<Duration>,
}

impl Status {
    pub(super) fn new(output: Output) -> Self {
        Self {
            output,
            devices: Vec::new(),
            discovery_error: None,
            remembered_devices: BTreeMap::new(),
            plugin_diagnostics: Vec::new(),
            plugin_phases: BTreeMap::new(),
        }
    }

    pub(super) fn set_remembered_devices(&mut self, devices: BTreeMap<String, String>) {
        if self.remembered_devices != devices {
            self.remembered_devices = devices.clone();
            self.output.emit(Event::RememberedDevices(devices));
        }
    }

    pub(super) fn set_plugin_phases(&mut self, phases: &BTreeMap<String, PluginPhase>) {
        if &self.plugin_phases != phases {
            self.plugin_phases.clone_from(phases);
            self.output.emit(Event::PluginPhases(phases.clone()));
        }
    }

    pub(super) fn retain_plugin_diagnostics(&mut self, keep: impl FnMut(&Diagnostic) -> bool) {
        let previous_len = self.plugin_diagnostics.len();
        self.plugin_diagnostics.retain(keep);
        if self.plugin_diagnostics.len() != previous_len {
            self.output
                .emit(Event::PluginDiagnostics(self.plugin_diagnostics.clone()));
        }
    }

    pub(super) fn record_plugin_diagnostics(
        &mut self,
        diagnostics: impl IntoIterator<Item = Diagnostic>,
    ) {
        use padnorm_plugin_api::DiagnosticLevel;

        const WARNING_LIMIT: usize = 64;
        let mut changed = false;
        for diagnostic in diagnostics {
            if self.plugin_diagnostics.contains(&diagnostic) {
                continue;
            }
            if diagnostic.level == DiagnosticLevel::Warning {
                // 仅淘汰最旧警告，持续变化的日志不能挤掉错误诊断。
                let mut warnings = self
                    .plugin_diagnostics
                    .iter()
                    .enumerate()
                    .filter(|(_, item)| item.level == DiagnosticLevel::Warning);
                if let Some((oldest, _)) = warnings.next()
                    && warnings.count() == WARNING_LIMIT - 1
                {
                    self.plugin_diagnostics.remove(oldest);
                }
            }
            self.plugin_diagnostics.push(diagnostic);
            changed = true;
        }
        if changed {
            self.output
                .emit(Event::PluginDiagnostics(self.plugin_diagnostics.clone()));
        }
    }

    pub(super) fn set_session(&mut self, id: &str, phase: Phase, metrics: Option<Metrics>) {
        if let Some(device) = self.devices.iter_mut().find(|device| device.info.id == id) {
            let changed = device.phase != phase || device.metrics != metrics;
            // 启停结果需要确认界面上的过渡状态，每秒采样只发送变化的数值。
            if !changed && metrics.is_some() {
                return;
            }
            // 同时上报结构化错误和会话失败状态，前端可以分别呈现。
            if changed && let Phase::Failed(error) = &phase {
                self.output.error(Category::Device, error.clone());
            }
            device.phase = phase.clone();
            device.metrics = metrics;
            self.output.emit(Event::Device(DeviceUpdate::Session {
                id: id.to_owned(),
                phase,
                metrics,
            }));
        }
    }

    pub(super) fn set_battery(&mut self, id: &str, battery: Battery) {
        if let Some(device) = self.devices.iter_mut().find(|device| device.info.id == id) {
            let battery = battery.with_previous(device.battery);
            if device.battery == battery {
                return;
            }
            device.battery = battery;
            self.output.emit(Event::Device(DeviceUpdate::Battery {
                id: id.to_owned(),
                battery,
            }));
        }
    }

    pub(super) fn refresh(
        &mut self,
        devices: std::io::Result<&[DeviceInfo]>,
        active_id: Option<&str>,
        auto_attempted: &mut BTreeMap<String, u64>,
        battery: impl Fn(&str) -> Battery,
    ) {
        let devices = match devices {
            Ok(devices) => devices,
            Err(error) => {
                let error = crate::integrations::errors::to_text(&error);
                if self.discovery_error.as_ref() == Some(&error) {
                    return;
                }
                self.output.error(Category::Device, error.clone());
                self.discovery_error = Some(error);
                return;
            }
        };
        self.discovery_error = None;
        // 使用平台提供的同一时基比较到达记录与尝试结束时间，内部重枚举和排队中的旧快照不能重新触发尝试。
        auto_attempted.retain(|id, completed| {
            devices
                .iter()
                .find(|device| &device.id == id)
                .is_none_or(|device| device.arrival <= *completed)
        });
        let mut devices: Vec<_> = devices
            .iter()
            .cloned()
            .map(|info| DeviceStatus {
                battery: battery(&info.id),
                info,
                phase: Phase::Released,
                metrics: None,
            })
            .collect();
        for previous in &self.devices {
            if let Some(device) = devices
                .iter_mut()
                .find(|device| device.info.id == previous.info.id)
            {
                let same_connection = device.info.arrival == previous.info.arrival
                    || auto_attempted.contains_key(&device.info.id);
                if same_connection {
                    device.battery = device.battery.with_previous(previous.battery);
                }
                if same_connection || active_id == Some(previous.info.id.as_str()) {
                    device.phase = previous.phase.clone();
                    device.metrics = previous.metrics;
                }
            } else if active_id == Some(previous.info.id.as_str()) {
                // 独占与 HID 重启期间枚举可能暂时不可见；由设备线程判断会话是否已断开。
                devices.push(previous.clone());
            }
        }
        devices.sort_by(|left, right| left.info.id.cmp(&right.info.id));
        if self.devices != devices {
            self.devices.clone_from(&devices);
            self.output
                .emit(Event::Device(DeviceUpdate::Inventory(devices)));
        }
    }
}

#[cfg(test)]
#[path = "../../../../../tests/src/mapping/gamepad/device/runtime/status_test.rs"]
mod tests;
