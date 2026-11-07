//! 设备模块入口，导出具体设备与命令控制的直通运行状态。

pub mod gamepad;
pub mod keyboard_mouse;

#[cfg(windows)]
pub(crate) use gamepad::hiding::run_guardian_if_requested;
#[cfg(windows)]
mod runtime;
#[cfg(windows)]
pub(crate) use runtime::{Command, DeviceStatus, Phase, Status, run};
