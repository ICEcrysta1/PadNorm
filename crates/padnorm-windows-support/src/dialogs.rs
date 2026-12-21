//! Windows 文件选择与系统默认浏览器。

use std::ffi::OsString;
use std::io;
use std::os::windows::ffi::OsStringExt;
use std::path::PathBuf;

use windows_sys::Win32::UI::Controls::Dialogs::CommDlgExtendedError;
use windows_sys::Win32::UI::Controls::Dialogs::GetOpenFileNameW;
use windows_sys::Win32::UI::Controls::Dialogs::GetSaveFileNameW;
use windows_sys::Win32::UI::Controls::Dialogs::OFN_EXPLORER;
use windows_sys::Win32::UI::Controls::Dialogs::OFN_FILEMUSTEXIST;
use windows_sys::Win32::UI::Controls::Dialogs::OFN_NOCHANGEDIR;
use windows_sys::Win32::UI::Controls::Dialogs::OFN_OVERWRITEPROMPT;
use windows_sys::Win32::UI::Controls::Dialogs::OFN_PATHMUSTEXIST;
use windows_sys::Win32::UI::Controls::Dialogs::OPENFILENAMEW;
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

pub fn open_url(url: &str) -> io::Result<()> {
    let url: Vec<_> = url.encode_utf16().chain([0]).collect();
    // SAFETY: URL 是在调用期间有效的零结尾 UTF-16 字符串，可选参数传空以使用系统默认操作。
    let result = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            std::ptr::null(),
            url.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        )
    } as isize;
    if result > 32 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

pub struct Filter<'a> {
    pub label: &'a str,
    pub patterns: &'a [&'a str],
}

/// 打开文件；提供建议文件名和扩展名时改为选择保存位置。取消返回 `None`。
#[expect(
    clippy::disallowed_methods,
    reason = "原生文件选择对话框的唯一平台入口"
)]
pub fn select_file(
    title: &str,
    filter: Filter<'_>,
    suggested: Option<(&str, &str)>,
) -> io::Result<Option<PathBuf>> {
    let mut file = vec![0u16; 32768];
    let mut extension = Vec::new();
    if let Some((name, suffix)) = suggested {
        for (destination, value) in file.iter_mut().zip(name.encode_utf16()) {
            *destination = value;
        }
        extension.extend(suffix.encode_utf16().chain(std::iter::once(0)));
    }
    let filter: Vec<u16> = format!("{}\0{}\0\0", filter.label, filter.patterns.join(";"))
        .encode_utf16()
        .collect();
    let title: Vec<u16> = title.encode_utf16().chain(std::iter::once(0)).collect();
    let save = suggested.is_some();
    let mut dialog = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        lpstrFilter: filter.as_ptr(),
        lpstrFile: file.as_mut_ptr(),
        nMaxFile: file.len() as u32,
        lpstrTitle: title.as_ptr(),
        lpstrDefExt: if save {
            extension.as_ptr()
        } else {
            std::ptr::null()
        },
        Flags: OFN_PATHMUSTEXIST
            | OFN_NOCHANGEDIR
            | OFN_EXPLORER
            | if save {
                OFN_OVERWRITEPROMPT
            } else {
                OFN_FILEMUSTEXIST
            },
        ..unsafe { std::mem::zeroed() }
    };
    let result = unsafe {
        if save {
            GetSaveFileNameW(&mut dialog)
        } else {
            GetOpenFileNameW(&mut dialog)
        }
    };
    if result == 0 {
        let error = unsafe { CommDlgExtendedError() };
        return if error == 0 {
            Ok(None)
        } else {
            Err(io::Error::other(format!("CommDlgExtendedError {error:#x}")))
        };
    }
    let end = file
        .iter()
        .position(|value| *value == 0)
        .unwrap_or(file.len());
    Ok(Some(PathBuf::from(OsString::from_wide(&file[..end]))))
}
