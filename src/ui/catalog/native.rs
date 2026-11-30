//! Windows 映射配置导入与导出对话框。

use std::io;
use std::path::PathBuf;

use crate::i18n::message;

/// 选择待导入的 YAML 映射文件。
pub(super) fn import_path() -> io::Result<Option<PathBuf>> {
    profile_path(None)
}

/// 选择导出路径；已有文件由系统对话框确认覆盖。
pub(super) fn export_path(name: &str) -> io::Result<Option<PathBuf>> {
    profile_path(Some(name))
}

fn profile_path(name: Option<&str>) -> io::Result<Option<PathBuf>> {
    use std::os::windows::ffi::OsStringExt;
    use windows_sys::Win32::UI::Controls::Dialogs::*;

    let mut file = vec![0u16; 32768];
    for (destination, value) in file.iter_mut().zip(name.unwrap_or_default().encode_utf16()) {
        *destination = value;
    }
    let filter: Vec<u16> = message::profile_yaml_filter().encode_utf16().collect();
    let title: Vec<u16> = if name.is_some() {
        message::profile_export_title()
    } else {
        message::profile_import_title()
    }
    .encode_utf16()
    .collect();
    let extension: Vec<u16> = "yaml\0".encode_utf16().collect();
    let mut dialog = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        lpstrFilter: filter.as_ptr(),
        lpstrFile: file.as_mut_ptr(),
        nMaxFile: file.len() as u32,
        lpstrTitle: title.as_ptr(),
        lpstrDefExt: if name.is_some() {
            extension.as_ptr()
        } else {
            std::ptr::null()
        },
        Flags: OFN_PATHMUSTEXIST
            | OFN_NOCHANGEDIR
            | OFN_EXPLORER
            | if name.is_some() {
                OFN_OVERWRITEPROMPT
            } else {
                OFN_FILEMUSTEXIST
            },
        ..unsafe { std::mem::zeroed() }
    };
    let result = unsafe {
        if name.is_some() {
            GetSaveFileNameW(&mut dialog)
        } else {
            GetOpenFileNameW(&mut dialog)
        }
    };
    if result == 0 {
        let error = unsafe { CommDlgExtendedError() };
        return if error == 0 {
            Ok(None)
        } else if name.is_some() {
            Err(io::Error::other(message::profile_export_dialog_error(
                &error,
            )))
        } else {
            Err(io::Error::other(message::profile_import_dialog_error(
                &error,
            )))
        };
    }
    let end = file
        .iter()
        .position(|value| *value == 0)
        .unwrap_or(file.len());
    Ok(Some(PathBuf::from(std::ffi::OsString::from_wide(
        &file[..end],
    ))))
}
