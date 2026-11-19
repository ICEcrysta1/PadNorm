//! SDL 设备信息及供界面读取的抽象输入快照。

use std::collections::BTreeMap;

use super::super::models::DeviceDefinition;
use crate::mapping::gamepad::Input;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Connection {
    Wired,
    Wireless,
    Unknown,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct DeviceStatus {
    /// SDL 连接 ID 由设备线程持有，用于区分同时连接的同型号手柄。
    pub id: u32,
    pub name: String,
    pub model: Option<&'static DeviceDefinition>,
    pub connection: Connection,
    pub input: Input,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Status {
    pub devices: Vec<DeviceStatus>,
    pub remembered_devices: BTreeMap<String, String>,
    pub discovery_error: Option<String>,
    pub mapping_errors: BTreeMap<Option<&'static str>, String>,
    pub plugin_diagnostics: Vec<padnorm_plugin_api::Diagnostic>,
    pub plugin_phases: BTreeMap<String, crate::plugins::runtime::PluginPhase>,
}
