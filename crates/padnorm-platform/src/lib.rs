//! 按编译目标选择 PadNorm 的原生服务。
//!
//! 调用方通过操作接口使用设备隔离、虚拟输出就绪、本地通信等服务。

/// 在具备桌面支持的目标编译桌面实现，其他目标编译可选的回退入口。
#[cfg(windows)]
#[macro_export]
macro_rules! desktop {
    ({ $($available:item)* } $(else { $($unavailable:item)* })?) => {
        $($available)*
    };
}

/// 在具备桌面支持的目标编译桌面实现，其他目标编译可选的回退入口。
#[cfg(not(windows))]
#[macro_export]
macro_rules! desktop {
    ({ $($available:item)* } $(else { $($unavailable:item)* })?) => {
        $($($unavailable)*)?
    };
}

pub mod notification;
#[cfg(not(windows))]
mod portable;

#[cfg(windows)]
pub use padnorm_windows_support::dialogs;
#[cfg(windows)]
pub use padnorm_windows_support::directory_watch;
#[cfg(windows)]
pub use padnorm_windows_support::discovery;
#[cfg(windows)]
pub use padnorm_windows_support::filesystem;
#[cfg(windows)]
pub use padnorm_windows_support::hiding;
#[cfg(windows)]
pub use padnorm_windows_support::input;
#[cfg(windows)]
pub use padnorm_windows_support::locale;
#[cfg(windows)]
pub use padnorm_windows_support::process;
#[cfg(windows)]
pub use padnorm_windows_support::virtual_usb;
#[cfg(windows)]
pub use padnorm_windows_support::wait;
#[cfg(windows)]
pub use padnorm_windows_support::window;
#[cfg(not(windows))]
pub use portable::directory_watch;
#[cfg(not(windows))]
pub use portable::filesystem;
#[cfg(not(windows))]
pub use portable::locale;
