//! Windows 映射配置与插件清单的文件选择对话框。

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

use crate::i18n::message;

/// 选择待导入的 YAML 映射文件。
pub(crate) fn import_profile() -> io::Result<Option<PathBuf>> {
    select_file(
        message::profile_import_title(),
        message::profile_yaml_filter(),
        None,
    )
    .map_err(|error| io::Error::other(message::profile_import_dialog_error(&error)))
}

/// 选择导出路径；已有文件由系统对话框确认覆盖。
pub(crate) fn export_profile(name: &str) -> io::Result<Option<PathBuf>> {
    select_file(
        message::profile_export_title(),
        message::profile_yaml_filter(),
        Some(name),
    )
    .map_err(|error| io::Error::other(message::profile_export_dialog_error(&error)))
}

/// 选择本地插件的能力声明文件。
pub(crate) fn choose_manifest() -> io::Result<Option<PathBuf>> {
    select_file(
        message::err_plugin_manifest_title(),
        message::err_plugin_manifest_filter(),
        None,
    )
    .map_err(|error| io::Error::other(message::err_plugin_open_file(&error)))
}

#[expect(
    clippy::disallowed_methods,
    reason = "统一处理 Win32 文件选择的打开、保存和取消"
)]
fn select_file(title: &str, filter: &str, name: Option<&str>) -> Result<Option<PathBuf>, u32> {
    let mut file = vec![0u16; 32768];
    for (destination, value) in file.iter_mut().zip(name.unwrap_or_default().encode_utf16()) {
        *destination = value;
    }
    let filter: Vec<u16> = filter.encode_utf16().collect();
    let title: Vec<u16> = title.encode_utf16().collect();
    let extension = name.map(|_| "yaml\0".encode_utf16().collect::<Vec<u16>>());
    let save = name.is_some();
    let mut dialog = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        lpstrFilter: filter.as_ptr(),
        lpstrFile: file.as_mut_ptr(),
        nMaxFile: file.len() as u32,
        lpstrTitle: title.as_ptr(),
        lpstrDefExt: extension.as_ref().map_or(std::ptr::null(), Vec::as_ptr),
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
        return if error == 0 { Ok(None) } else { Err(error) };
    }
    let end = file
        .iter()
        .position(|value| *value == 0)
        .unwrap_or(file.len());
    Ok(Some(PathBuf::from(OsString::from_wide(&file[..end]))))
}
