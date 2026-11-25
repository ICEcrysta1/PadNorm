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
pub use hiding::run_guardian_if_requested;
#[cfg(windows)]
pub(crate) use runtime::{Command, DeviceStatus, Phase, Status, run};

#[cfg(windows)]
use std::{
    ffi::c_void,
    io, thread,
    time::{Duration, Instant},
};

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

/// 只在原操作和清理均失败时合并错误，单独的错误保留原始类型。
#[cfg(windows)]
fn with_cleanup<T>(result: io::Result<T>, cleanup: io::Result<()>, context: &str) -> io::Result<T> {
    match (result, cleanup) {
        (Err(previous), Err(error)) => Err(io::Error::other(i18n!(
            err_device_cleanup,
            previous = previous,
            context = context,
            error = error
        ))),
        (result, cleanup) => cleanup.and(result),
    }
}

/// 至少尝试一次，等待不超过剩余时间，到期时返回最后一次尝试的结果。
#[cfg(windows)]
fn retry<T, E>(
    timeout: Duration,
    interval: Duration,
    mut attempt: impl FnMut() -> Result<T, E>,
) -> Result<T, E> {
    let deadline = Instant::now() + timeout;
    loop {
        let result = attempt();
        let remaining = deadline.saturating_duration_since(Instant::now());
        if result.is_ok() || remaining.is_zero() {
            return result;
        }
        thread::sleep(remaining.min(interval));
    }
}

/// 仅对尚未就绪的探测重试，探测错误立即返回。
#[cfg(windows)]
pub(super) fn wait_for<T>(
    timeout: Duration,
    interval: Duration,
    mut probe: impl FnMut() -> io::Result<Option<T>>,
) -> io::Result<Option<T>> {
    retry(timeout, interval, || match probe() {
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
