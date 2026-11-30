//! 手柄型号、设备运行时和设备隔离。

#[cfg(padnorm_desktop)]
mod error;
#[cfg(padnorm_desktop)]
mod hiding;
pub(crate) mod models;
#[cfg(padnorm_desktop)]
mod runtime;
#[cfg(padnorm_desktop)]
mod sdl;
#[cfg(padnorm_desktop)]
mod session;

#[cfg(padnorm_desktop)]
pub(crate) use error::DeviceError;
#[cfg(padnorm_desktop)]
pub(crate) use hiding::IsolationError;
#[cfg(padnorm_desktop)]
pub use hiding::run_internal_task_if_requested;
#[cfg(padnorm_desktop)]
pub(crate) use runtime::Battery;
#[cfg(padnorm_desktop)]
pub(crate) use runtime::Command;
#[cfg(padnorm_desktop)]
pub(crate) use runtime::DeviceStatus;
#[cfg(padnorm_desktop)]
pub(crate) use runtime::DeviceUpdate;
#[cfg(padnorm_desktop)]
pub(crate) use runtime::Phase;
#[cfg(padnorm_desktop)]
pub(crate) use runtime::StatusUpdate;
#[cfg(padnorm_desktop)]
pub(crate) use runtime::run;
