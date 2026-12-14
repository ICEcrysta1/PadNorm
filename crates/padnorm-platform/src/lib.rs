//! 按编译目标选择 PadNorm 的原生服务。
//!
//! 调用方通过操作接口使用设备隔离、虚拟输出就绪、本地通信等服务。

/// 在具备桌面支持的目标编译桌面实现，其他目标编译可选的回退入口。
#[cfg(padnorm_desktop)]
#[macro_export]
macro_rules! desktop {
    ({ $($available:item)* } $(else { $($unavailable:item)* })?) => {
        $($available)*
    };
}

/// 在具备桌面支持的目标编译桌面实现，其他目标编译可选的回退入口。
#[cfg(not(padnorm_desktop))]
#[macro_export]
macro_rules! desktop {
    ({ $($available:item)* } $(else { $($unavailable:item)* })?) => {
        $($($unavailable)*)?
    };
}

pub mod directory_watch;
#[cfg(padnorm_desktop)]
pub mod gamepad;
pub mod notification;
#[cfg(not(target_os = "windows"))]
mod portable;
#[cfg(padnorm_desktop)]
pub use backend::dialogs;
#[cfg(padnorm_desktop)]
pub use backend::virtual_usb::attach as attach_usbip;
#[cfg(padnorm_desktop)]
pub use backend::virtual_usb::cancel_reconnect;
#[cfg(padnorm_desktop)]
pub mod discovery {
    pub use crate::backend::discovery::Error;
    pub use crate::backend::discovery::arrival_timestamp;
    pub use crate::backend::discovery::same_path;
}
#[cfg(target_os = "windows")]
pub use backend::filesystem;
#[cfg(padnorm_desktop)]
pub mod hiding {
    pub use crate::backend::hiding::Error;
    pub use crate::backend::hiding::isolation_targets;
    pub use crate::backend::hiding::run_internal_task_if_requested;
    pub use crate::backend::hiding::sync_persistent;
}
#[cfg(padnorm_desktop)]
pub use backend::input;
#[cfg(padnorm_desktop)]
pub use backend::locale;
#[cfg(padnorm_desktop)]
pub use backend::process;
#[cfg(padnorm_desktop)]
pub use backend::wait;
#[cfg(padnorm_desktop)]
pub use backend::window;
#[cfg(target_os = "linux")]
use padnorm_linux_support as backend;
#[cfg(target_os = "windows")]
use padnorm_windows_support as backend;
#[cfg(not(target_os = "windows"))]
pub use portable::filesystem;
#[cfg(not(padnorm_desktop))]
pub use portable::locale;
