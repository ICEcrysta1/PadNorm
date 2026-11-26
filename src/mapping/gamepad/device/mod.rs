//! 手柄型号、设备运行时和 HidHide 隔离。

#[cfg(windows)]
mod hiding;
pub(crate) mod models;
#[cfg(windows)]
mod runtime;
#[cfg(windows)]
mod sdl;
#[cfg(windows)]
mod sdl_hid;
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
pub(crate) use runtime::Phase;
#[cfg(windows)]
pub(crate) use runtime::Status;
#[cfg(windows)]
pub(crate) use runtime::run;

#[cfg(windows)]
use std::ffi::c_void;
#[cfg(windows)]
use std::io;
#[cfg(windows)]
use std::time::Duration;

#[cfg(windows)]
pub(super) type HidOutput = unsafe extern "C" fn(*mut c_void, *const u8, u32) -> i32;
#[cfg(windows)]
pub(super) type HidGetFeature = unsafe extern "C" fn(*mut c_void, u8, *mut u8, u32) -> i32;
#[cfg(windows)]
pub(super) type HidSetFeature = unsafe extern "C" fn(*mut c_void, *const u8, u32) -> i32;

/// 原生端点通过这些回调访问实体 HID 的输出和 Feature 报告。
#[cfg(windows)]
pub(super) struct RawCallbacks {
    pub user: *mut c_void,
    pub output: HidOutput,
    pub get_feature: HidGetFeature,
    pub set_feature: HidSetFeature,
}

/// 仅对尚未就绪的探测重试，探测错误立即返回。
#[cfg(windows)]
pub(super) fn wait_for<T>(
    timeout: Duration,
    interval: Duration,
    mut probe: impl FnMut() -> io::Result<Option<T>>,
) -> io::Result<Option<T>> {
    crate::retry(timeout, interval, || match probe() {
        Ok(None) => Err(()),
        result => Ok(result),
    })
    .unwrap_or(Ok(None))
}

/// 实体连接方式。
#[cfg(windows)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Transport {
    Usb,
    Bluetooth,
}
