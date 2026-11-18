//! DualSense 家族共用输入状态、控件及连接入口。

pub mod buttons;
mod connect;
pub mod left_stick;
mod report;
pub mod right_stick;
pub mod touchpad;

#[cfg(windows)]
pub use crate::devices::gamepad::hiding::run_guardian_if_requested;
pub(crate) use connect::DualSenseUsb;
#[cfg(windows)]
pub use connect::Passthrough;
#[cfg(windows)]
pub(crate) use connect::discover;
pub use report::InputReport;
#[cfg(test)]
pub(crate) use report::{decode_stick, encode_position};
