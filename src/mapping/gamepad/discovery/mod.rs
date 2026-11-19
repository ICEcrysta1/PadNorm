//! 设备发现结果和 Windows 实例工具。

use std::io;

use super::device::{Transport, models::DeviceDefinition};

pub(super) mod windows;

pub(crate) struct DeviceInstance {
    pub id: String,
    pub arrival: u64,
    pub model: &'static DeviceDefinition,
    pub transport: Transport,
}

pub(crate) type Snapshot = io::Result<Vec<DeviceInstance>>;
