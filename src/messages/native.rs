//! Windows 原生窗口投递及进程诊断。

use super::queue::Level;
use super::queue::Notification;
use crate::i18n::message;

/// 子进程和尽力而为的清理保留 stderr 诊断，避免在退出或重试期间触发通知。
#[expect(clippy::disallowed_macros, reason = "运行时内部诊断的统一 stderr 入口")]
pub(crate) fn diagnostic(message: impl std::fmt::Display) {
    eprintln!("{message}");
}

/// 应用启动或退出失败时，通知消费线程已结束，原生对话框同步投递最后一条错误。
pub(crate) fn show_app_error(error: &std::io::Error) {
    show_native(
        &message::app_error(error),
        message::app_error_title(),
        Level::Error,
    );
}

/// 聚合一批通知为一条弹窗，按最高级别选图标，避免逐条弹窗刷屏。
#[cfg(not(test))]
pub(super) fn display(batch: &[Notification]) {
    let level = batch
        .iter()
        .map(|item| item.level)
        .max()
        .unwrap_or(Level::Info);
    let mut text = String::new();
    for item in batch {
        text.push_str(&crate::i18n::display::notification_line(item));
    }
    show_native(text.trim_end(), message::message_title(), level);
}

/// 独立原生窗口投递（不依赖界面线程，忙/守门状态不会吞掉错误）。
#[expect(
    clippy::disallowed_methods,
    reason = "统一通知的 Windows 消费端及应用生命周期末端共用"
)]
fn show_native(text: &str, title: &str, level: Level) {
    use windows_sys::Win32::UI::WindowsAndMessaging::MB_ICONERROR;
    use windows_sys::Win32::UI::WindowsAndMessaging::MB_ICONINFORMATION;
    use windows_sys::Win32::UI::WindowsAndMessaging::MB_ICONWARNING;
    use windows_sys::Win32::UI::WindowsAndMessaging::MB_OK;
    use windows_sys::Win32::UI::WindowsAndMessaging::MB_SETFOREGROUND;
    use windows_sys::Win32::UI::WindowsAndMessaging::MessageBoxW;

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

#[cfg(test)]
pub(super) fn display(_batch: &[Notification]) {}
