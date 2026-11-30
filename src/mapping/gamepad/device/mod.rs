//! 手柄型号、设备运行时和 HidHide 隔离。

#[cfg(windows)]
mod error;
#[cfg(windows)]
mod hiding;
pub(crate) mod models;
#[cfg(windows)]
mod runtime;
#[cfg(windows)]
mod sdl;
#[cfg(windows)]
mod session;

#[cfg(windows)]
pub(crate) use error::DeviceError;
#[cfg(windows)]
pub(crate) use hiding::HidHideError;
#[cfg(windows)]
pub use hiding::run_guardian_if_requested;
#[cfg(windows)]
pub(crate) use runtime::Battery;
#[cfg(windows)]
pub(crate) use runtime::Command;
#[cfg(windows)]
pub(crate) use runtime::DeviceStatus;
#[cfg(windows)]
pub(crate) use runtime::DeviceUpdate;
#[cfg(windows)]
pub(crate) use runtime::Phase;
#[cfg(windows)]
pub(crate) use runtime::StatusUpdate;
#[cfg(windows)]
pub(crate) use runtime::run;
