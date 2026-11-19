//! 实体型号、接管会话、运行时和 HidHide 隔离。

#[cfg(windows)]
mod hiding;
pub(crate) mod models;
#[cfg(windows)]
mod runtime;
#[cfg(windows)]
mod session;

#[cfg(windows)]
pub use hiding::run_guardian_if_requested;
#[cfg(windows)]
pub(crate) use runtime::{Command, DeviceStatus, Phase, Status, run};
#[cfg(windows)]
pub use session::DualSensePassthrough;

/// 实体连接方式。
#[cfg(windows)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Transport {
    Usb,
    Bluetooth,
}
