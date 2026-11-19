//! 实体枚举与型号识别，向运行时提供已定位的设备。

use super::device::{Transport, models::DeviceDefinition};

pub(super) mod dualsense;
pub(super) mod windows;
pub(super) mod xbox;

pub(super) struct DeviceInstance {
    pub id: String,
    pub model: &'static DeviceDefinition,
    pub transport: Transport,
}

pub(super) fn discover() -> std::io::Result<Vec<DeviceInstance>> {
    let mut devices = dualsense::discover()?;
    devices.extend(xbox::discover()?);
    Ok(devices)
}
