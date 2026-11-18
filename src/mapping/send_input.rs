//! 键盘和鼠标共用的 Win32 事件发送及错误处理。

use std::{io, mem::size_of};
use windows_sys::Win32::{
    Foundation::SetLastError,
    UI::Input::KeyboardAndMouse::{INPUT, SendInput},
};

/// 便于诊断进程仅识别 PadNorm 注入的键鼠事件。
pub(crate) const INPUT_TAG: usize = 0x504e_4b42;

pub(super) fn send_input(input: &INPUT, context: impl FnOnce() -> String) -> io::Result<()> {
    let sent = unsafe {
        SetLastError(0);
        SendInput(1, input, size_of::<INPUT>() as i32)
    };
    if sent == 1 {
        return Ok(());
    }
    let error = io::Error::last_os_error();
    let context = context();
    Err(if error.raw_os_error().is_some_and(|code| code != 0) {
        io::Error::new(
            error.kind(),
            i18n!(err_input_send_failed, context = context, error = error),
        )
    } else {
        io::Error::other(i18n!(err_input_rejected, context = context, sent = sent))
    })
}
