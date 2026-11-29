//! 手柄型号、设备运行时和 HidHide 隔离。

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
pub(crate) use hiding::HidHideError;
#[cfg(windows)]
pub use hiding::run_guardian_if_requested;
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

#[cfg(windows)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Battery {
    Percent(u8),
    /// SDL 将设备的离散电量档位换算成百分比，仅用于填充图标。
    Estimated(u8),
    UnknownLevel,
}
