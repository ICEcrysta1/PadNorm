//! 实例状态、发现快照及有界诊断。

use std::collections::BTreeMap;
use std::time::Duration;

use padnorm_plugin_api::Diagnostic;
use tokio::sync::mpsc::UnboundedSender;

use crate::mapping::gamepad::discovery::DeviceInfo;
use crate::plugins::runtime::PluginPhase;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Battery {
    Percent(u8),
    /// SDL 将设备的离散电量档位换算成百分比，仅用于填充图标。
    Estimated(u8),
    UnknownLevel,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Phase {
    Released,
    Starting,
    Active,
    Stopping,
    Failed(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct DeviceStatus {
    pub info: DeviceInfo,
    pub battery: Option<Battery>,
    pub phase: Phase,
    pub metrics: Option<Metrics>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum StatusUpdate {
    Device(DeviceUpdate),
    RememberedDevices(BTreeMap<String, String>),
    PluginPhases(BTreeMap<String, PluginPhase>),
    PluginDiagnostics(Vec<Diagnostic>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum DeviceUpdate {
    Inventory(Vec<DeviceStatus>),
    Battery {
        id: String,
        battery: Option<Battery>,
    },
    Session {
        id: String,
        phase: Phase,
        metrics: Option<Metrics>,
    },
}

pub(super) struct Status {
    updates: UnboundedSender<StatusUpdate>,
    pub(super) devices: Vec<DeviceStatus>,
    /// 发现错误驱动恢复轮刷新；错误文本经 messages 弹窗投递。
    pub(super) discovery_error: Option<String>,
    remembered_devices: BTreeMap<String, String>,
    plugin_diagnostics: Vec<Diagnostic>,
    plugin_phases: BTreeMap<String, PluginPhase>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Metrics {
    /// SDL 后端提供可逐份计数的实体报告时才显示频率。
    pub frequency_hz: Option<u32>,
    // 映射事件在原生提交前的平均处理耗时。
    pub mapping_time: Option<Duration>,
}

impl Status {
    pub(super) fn new(updates: UnboundedSender<StatusUpdate>) -> Self {
        Self {
            updates,
            devices: Vec::new(),
            discovery_error: None,
            remembered_devices: BTreeMap::new(),
            plugin_diagnostics: Vec::new(),
            plugin_phases: BTreeMap::new(),
        }
    }

    #[expect(clippy::disallowed_methods, reason = "设备状态唯一发送入口")]
    fn publish(&self, update: StatusUpdate) {
        // 窗口可能已关闭；设备线程仍按退出信号负责释放会话。
        let _ = self.updates.send(update);
    }

    pub(super) fn set_remembered_devices(&mut self, devices: BTreeMap<String, String>) {
        if self.remembered_devices != devices {
            self.remembered_devices = devices.clone();
            self.publish(StatusUpdate::RememberedDevices(devices));
        }
    }

    pub(super) fn set_plugin_phases(&mut self, phases: &BTreeMap<String, PluginPhase>) {
        if &self.plugin_phases != phases {
            self.plugin_phases.clone_from(phases);
            self.publish(StatusUpdate::PluginPhases(phases.clone()));
        }
    }

    pub(super) fn retain_plugin_diagnostics(&mut self, keep: impl FnMut(&Diagnostic) -> bool) {
        let previous_len = self.plugin_diagnostics.len();
        self.plugin_diagnostics.retain(keep);
        if self.plugin_diagnostics.len() != previous_len {
            self.publish(StatusUpdate::PluginDiagnostics(
                self.plugin_diagnostics.clone(),
            ));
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
        if changed {
            self.publish(StatusUpdate::PluginDiagnostics(
                self.plugin_diagnostics.clone(),
            ));
        }
    }

    pub(super) fn set_session(&mut self, id: &str, phase: Phase, metrics: Option<Metrics>) {
        if let Some(device) = self.devices.iter_mut().find(|device| device.info.id == id) {
            let changed = device.phase != phase || device.metrics != metrics;
            // 启停结果需要确认界面上的过渡状态，每秒采样只发送变化的数值。
            if !changed && metrics.is_some() {
                return;
            }
            // 会话失败属报错，经 messages 原生弹窗；卡片仅保留失败状态不内联错误文本。
            if changed && let Phase::Failed(error) = &phase {
                crate::messages::error(crate::messages::Category::Device, error.clone());
            }
            device.phase = phase.clone();
            device.metrics = metrics;
            self.publish(StatusUpdate::Device(DeviceUpdate::Session {
                id: id.to_owned(),
                phase,
                metrics,
            }));
        }
    }

    pub(super) fn set_battery(&mut self, id: &str, battery: Option<Battery>) {
        if let Some(device) = self.devices.iter_mut().find(|device| device.info.id == id)
            && device.battery != battery
        {
            device.battery = battery;
            self.publish(StatusUpdate::Device(DeviceUpdate::Battery {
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
        battery: impl Fn(&str) -> Option<Battery>,
    ) {
        let devices = match devices {
            Ok(devices) => devices,
            Err(error) => {
                let error = error.to_string();
                if self.discovery_error.as_ref() == Some(&error) {
                    return;
                }
                crate::messages::error(crate::messages::Category::Device, error.clone());
                self.discovery_error = Some(error);
                return;
            }
        };
        self.discovery_error = None;
        // LastArrivalDate 与尝试结束时间均为 FILETIME；内部重枚举和排队中的旧快照不能重新授权尝试。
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
                if device.info.arrival == previous.info.arrival
                    || active_id == Some(previous.info.id.as_str())
                    || auto_attempted.contains_key(&device.info.id)
                {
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
            self.publish(StatusUpdate::Device(DeviceUpdate::Inventory(devices)));
        }
    }
}

#[cfg(test)]
#[path = "../../../../../tests/src/mapping/gamepad/device/runtime/status_test.rs"]
mod tests;
