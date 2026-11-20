//! 左侧配置菜单；面板四周与按钮左右共用10px内边距。

use iced::widget::{Button, column, row};
use iced::{Element, Fill};
use std::{io, path::PathBuf};

use crate::assets::{action, navigation};
use crate::ui::{controls, theme};

use super::Message;

#[derive(Debug, Clone, Copy)]
pub(in crate::ui) enum Action {
    Rename,
    Copy,
    Export,
    Reset,
    Delete,
}

fn item(
    title: &'static str,
    data: &'static [u8],
    message: Option<Message>,
    danger: bool,
) -> Button<'static, Message> {
    let color = if danger {
        theme::danger()
    } else {
        theme::text_primary()
    }
    .scale_alpha(if message.is_some() { 1.0 } else { 0.5 });
    controls::button(
        row![
            controls::operation_icon(data, 16, color),
            controls::label(title).color(color),
        ]
        .spacing(10)
        .align_y(iced::Center),
        controls::ButtonTone::Menu,
    )
    .width(Fill)
    .padding([8.0, controls::POPUP_PADDING])
    .on_press_maybe(message)
}

/// 选择待导入的 YAML 映射文件。
pub(super) fn import_path() -> io::Result<Option<PathBuf>> {
    use std::os::windows::ffi::OsStringExt;
    use windows_sys::Win32::UI::Controls::Dialogs::*;

    let mut file = vec![0u16; 32768];
    let filter: Vec<u16> = i18n!(profile_yaml_filter).encode_utf16().collect();
    let title: Vec<u16> = i18n!(profile_import_title).encode_utf16().collect();
    let mut dialog = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        lpstrFilter: filter.as_ptr(),
        lpstrFile: file.as_mut_ptr(),
        nMaxFile: file.len() as u32,
        lpstrTitle: title.as_ptr(),
        Flags: OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR | OFN_EXPLORER,
        ..unsafe { std::mem::zeroed() }
    };
    if unsafe { GetOpenFileNameW(&mut dialog) } == 0 {
        let error = unsafe { CommDlgExtendedError() };
        return if error == 0 {
            Ok(None)
        } else {
            Err(io::Error::other(i18n!(
                profile_import_dialog_error,
                error = error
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

/// 选择导出路径；已有文件由系统对话框确认覆盖。
pub(super) fn export_path(name: &str) -> io::Result<Option<PathBuf>> {
    use std::os::windows::ffi::OsStringExt;
    use windows_sys::Win32::UI::Controls::Dialogs::*;

    let mut file = vec![0u16; 32768];
    for (destination, value) in file.iter_mut().zip(name.encode_utf16()) {
        *destination = value;
    }
    let filter: Vec<u16> = i18n!(profile_yaml_filter).encode_utf16().collect();
    let title: Vec<u16> = i18n!(profile_export_title).encode_utf16().collect();
    let extension: Vec<u16> = "yaml\0".encode_utf16().collect();
    let mut dialog = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        lpstrFilter: filter.as_ptr(),
        lpstrFile: file.as_mut_ptr(),
        nMaxFile: file.len() as u32,
        lpstrTitle: title.as_ptr(),
        lpstrDefExt: extension.as_ptr(),
        Flags: OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR | OFN_EXPLORER | OFN_OVERWRITEPROMPT,
        ..unsafe { std::mem::zeroed() }
    };
    if unsafe { GetSaveFileNameW(&mut dialog) } == 0 {
        let error = unsafe { CommDlgExtendedError() };
        return if error == 0 {
            Ok(None)
        } else {
            Err(io::Error::other(i18n!(
                profile_export_dialog_error,
                error = error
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

pub(super) fn add(enabled: bool) -> Element<'static, Message> {
    let trigger = controls::button(
        controls::operation_icon(action::PLUS, 16, theme::text()),
        controls::ButtonTone::Text,
    )
    .padding(6)
    .on_press_maybe(enabled.then_some(()));
    controls::popup_panel(
        trigger,
        column![
            item(
                i18n!(profile_add),
                action::PLUS,
                Some(Message::NewProfile),
                false
            ),
            item(
                i18n!(profile_import),
                action::DOWNLOAD,
                Some(Message::ImportProfile),
                false
            ),
        ]
        .spacing(4)
        .width(164),
    )
}

pub(super) fn view(name: &str, enabled: bool, can_delete: bool) -> Element<'static, Message> {
    let trigger = controls::button(
        controls::operation_icon(navigation::ELLIPSIS, 16, theme::axis()).opacity(if enabled {
            1.0_f32
        } else {
            0.4_f32
        }),
        controls::ButtonTone::Text,
    )
    .padding(6)
    .on_press_maybe(enabled.then_some(()));
    let protected = name.eq_ignore_ascii_case("default.yaml");
    let action_item = |title, data, action, allowed: bool, danger| {
        item(
            title,
            data,
            allowed.then(|| Message::ProfileAction(name.to_owned(), action)),
            danger,
        )
    };
    controls::popup_panel(
        trigger,
        column![
            action_item(
                i18n!(profile_rename),
                action::PENCIL,
                Action::Rename,
                enabled && !protected,
                false
            ),
            action_item(
                i18n!(profile_copy),
                action::COPY,
                Action::Copy,
                enabled,
                false
            ),
            action_item(
                i18n!(profile_export),
                action::EXPORT,
                Action::Export,
                enabled,
                false
            ),
            controls::divider(),
            action_item(
                i18n!(profile_reset),
                action::ROTATE_CCW,
                Action::Reset,
                enabled,
                false
            ),
            action_item(
                i18n!(profile_delete),
                action::TRASH,
                Action::Delete,
                enabled && !protected && can_delete,
                true
            ),
        ]
        .spacing(4)
        .width(164),
    )
}

pub(super) fn editor<'a>(name: &'a str, enabled: bool, busy: bool) -> Element<'a, Message> {
    let can_submit = enabled && !name.trim().is_empty();
    let input = controls::input(i18n!(profile_name), name)
        .id("profile-name-editor")
        .on_input_maybe((!busy).then_some(Message::ProfileName))
        .on_submit_maybe(can_submit.then_some(Message::SubmitProfileName));
    let confirm = controls::button(
        super::check_icon(16, theme::success_text()).opacity(if can_submit {
            1.0_f32
        } else {
            0.4_f32
        }),
        controls::ButtonTone::Text,
    )
    .padding(6)
    .on_press_maybe(can_submit.then_some(Message::SubmitProfileName));
    let cancel = controls::button(
        controls::operation_icon(action::X, 16, theme::danger()).opacity(if busy {
            0.4_f32
        } else {
            1.0_f32
        }),
        controls::ButtonTone::Text,
    )
    .padding(6)
    .on_press_maybe((!busy).then_some(Message::CancelProfile));
    row![input, confirm, cancel]
        .spacing(6)
        .align_y(iced::Center)
        .into()
}

#[cfg(test)]
#[path = "../../../../tests/src/ui/pages/button_mapping/profile_menu_test.rs"]
mod tests;
