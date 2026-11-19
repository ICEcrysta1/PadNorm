//! 实例状态、发现快照及有界诊断。

use std::{collections::BTreeMap, sync::mpsc::Sender, time::Duration};

use super::super::{Transport, models::DeviceDefinition};
use crate::mapping::gamepad::discovery;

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

impl From<discovery::DeviceInstance> for DeviceStatus {
    fn from(device: discovery::DeviceInstance) -> Self {
        Self {
            id: device.id,
            arrival: device.arrival,
            model: device.model,
            transport: device.transport,
            phase: Phase::Released,
            metrics: None,
        }
    }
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
    pub(super) fn record_plugin_diagnostics(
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

    pub(super) fn set(
        &mut self,
        updates: &Sender<Self>,
        id: &str,
        phase: Phase,
        metrics: Option<Metrics>,
    ) {
        if let Some(device) = self.devices.iter_mut().find(|device| device.id == id)
            && (device.phase != phase || device.metrics != metrics)
        {
            device.phase = phase;
            device.metrics = metrics;
            // 窗口可能已关闭；资源仍由设备线程按退出信号释放。
            let _ = updates.send(self.clone());
        }
    }

    pub(super) fn refresh(
        &mut self,
        devices: discovery::Snapshot,
        active_id: Option<&str>,
        auto_attempted: &mut BTreeMap<String, u64>,
    ) -> bool {
        let mut devices = match devices {
            Ok(devices) => devices
                .into_iter()
                .map(DeviceStatus::from)
                .collect::<Vec<_>>(),
            Err(error) => {
                let error = error.to_string();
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

#[cfg(test)]
#[path = "../../../../../tests/src/mapping/gamepad/device/runtime/status_test.rs"]
mod tests;
