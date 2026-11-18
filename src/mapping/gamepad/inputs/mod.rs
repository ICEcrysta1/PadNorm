//! 实体发现、输入读取和原生报告解码。

#[cfg(windows)]
use crate::devices::gamepad::DeviceInstance;

pub(crate) mod dualsense;
pub(crate) mod xbox;

#[cfg(windows)]
pub(crate) fn discover() -> std::io::Result<Vec<DeviceInstance>> {
    let mut devices = dualsense::discover()?;
    devices.extend(xbox::discover()?);
    Ok(devices)
}
