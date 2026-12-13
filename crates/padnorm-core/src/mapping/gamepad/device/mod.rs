//! 设备运行时和隔离设置。

#[cfg(padnorm_desktop)]
mod error;
#[cfg(padnorm_desktop)]
mod hiding;
#[cfg(padnorm_desktop)]
mod runtime;
#[cfg(padnorm_desktop)]
mod session;

#[cfg(padnorm_desktop)]
pub use error::DeviceError;
#[cfg(padnorm_desktop)]
pub(crate) use hiding::IsolationError;
#[cfg(padnorm_desktop)]
pub(crate) use hiding::run_internal_task_if_requested;
#[cfg(padnorm_desktop)]
pub use runtime::Command;
#[cfg(padnorm_desktop)]
pub use runtime::DeviceStatus;
#[cfg(padnorm_desktop)]
pub use runtime::DeviceUpdate;
#[cfg(padnorm_desktop)]
pub use runtime::Metrics;
#[cfg(padnorm_desktop)]
pub use runtime::Phase;
#[cfg(padnorm_desktop)]
pub(crate) use runtime::run;
