//! Windows 原生消息对话框。

use windows_sys::Win32::UI::WindowsAndMessaging::MB_ICONERROR;
use windows_sys::Win32::UI::WindowsAndMessaging::MB_ICONINFORMATION;
use windows_sys::Win32::UI::WindowsAndMessaging::MB_ICONWARNING;
use windows_sys::Win32::UI::WindowsAndMessaging::MB_OK;
use windows_sys::Win32::UI::WindowsAndMessaging::MB_SETFOREGROUND;
use windows_sys::Win32::UI::WindowsAndMessaging::MessageBoxW;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    Info,
    Warning,
    Error,
}

/// 同步投递独立于主窗口的消息，直到用户关闭对话框。
#[expect(clippy::disallowed_methods, reason = "原生消息对话框的唯一平台入口")]
pub fn show(text: &str, title: &str, level: Level) {
    let icon = match level {
        Level::Error => MB_ICONERROR,
        Level::Warning => MB_ICONWARNING,
        Level::Info => MB_ICONINFORMATION,
    };
    let message: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    let title: Vec<u16> = title.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            message.as_ptr(),
            title.as_ptr(),
            MB_OK | icon | MB_SETFOREGROUND,
        );
    }
}
