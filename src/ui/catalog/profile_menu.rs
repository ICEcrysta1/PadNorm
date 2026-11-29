//! 左侧配置菜单；面板四周与按钮左右共用10px内边距。

use crate::i18n::message;
use iced::Element;
use iced::Fill;
use iced::widget::Button;
use iced::widget::column;
use iced::widget::row;
use std::io;
use std::path::PathBuf;

use crate::assets::action;
use crate::assets::navigation;
use crate::settings::is_default_profile;
use crate::ui::controls;
use crate::ui::theme::Palette;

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
    palette: Palette,
    title: &'static str,
    data: &'static [u8],
    message: Option<Message>,
    danger: bool,
) -> Button<'static, Message> {
    let color = if danger {
        palette.danger
    } else {
        palette.text_primary
    }
    .scale_alpha(if message.is_some() { 1.0 } else { 0.5 });
    controls::button(
        palette,
        row![
            controls::operation_icon(data, 16, color),
            controls::label(palette, title).color(color),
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

pub(super) fn add(palette: Palette, enabled: bool) -> Element<'static, Message> {
    let trigger = controls::button(
        palette,
        controls::operation_icon(action::PLUS, 16, palette.text),
        controls::ButtonTone::Text,
    )
    .padding(6)
    .on_press_maybe(enabled.then_some(()));
    controls::popup_panel(
        palette,
        trigger,
        column![
            item(
                palette,
                message::profile_add(),
                action::PLUS,
                Some(Message::NewProfile),
                false
            ),
            item(
                palette,
                message::profile_import(),
                action::DOWNLOAD,
                Some(Message::ImportProfile),
                false
            ),
        ]
        .spacing(4)
        .width(164),
    )
}

pub(super) fn view(
    palette: Palette,
    name: &str,
    enabled: bool,
    can_delete: bool,
) -> Element<'static, Message> {
    let trigger = controls::button(
        palette,
        controls::operation_icon(navigation::ELLIPSIS, 16, palette.axis).opacity(if enabled {
            1.0_f32
        } else {
            0.4_f32
        }),
        controls::ButtonTone::Text,
    )
    .padding(6)
    .on_press_maybe(enabled.then_some(()));
    let protected = is_default_profile(name);
    let action_item = |title, data, action, allowed: bool, danger| {
        item(
            palette,
            title,
            data,
            allowed.then(|| Message::ProfileAction(name.to_owned(), action)),
            danger,
        )
    };
    controls::popup_panel(
        palette,
        trigger,
        column![
            action_item(
                message::profile_rename(),
                action::PENCIL,
                Action::Rename,
                enabled && !protected,
                false
            ),
            action_item(
                message::profile_copy(),
                action::COPY,
                Action::Copy,
                enabled,
                false
            ),
            action_item(
                message::profile_export(),
                action::EXPORT,
                Action::Export,
                enabled,
                false
            ),
            controls::divider(palette),
            action_item(
                message::profile_reset(),
                action::ROTATE_CCW,
                Action::Reset,
                enabled,
                false
            ),
            action_item(
                message::profile_delete(),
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

pub(super) fn editor<'a>(
    palette: Palette,
    name: &'a str,
    enabled: bool,
    busy: bool,
) -> Element<'a, Message> {
    let can_submit = enabled && !name.trim().is_empty();
    let input = controls::input(palette, message::profile_name(), name)
        .id("profile-name-editor")
        .on_input_maybe((!busy).then_some(Message::ProfileName))
        .on_submit_maybe(can_submit.then_some(Message::SubmitProfileName));
    let confirm = controls::button(
        palette,
        super::check_icon(16, palette.success_text).opacity(if can_submit {
            1.0_f32
        } else {
            0.4_f32
        }),
        controls::ButtonTone::Text,
    )
    .padding(6)
    .on_press_maybe(can_submit.then_some(Message::SubmitProfileName));
    let cancel = controls::button(
        palette,
        controls::operation_icon(action::X, 16, palette.danger).opacity(if busy {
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
#[path = "../../../tests/src/ui/catalog/profile_menu_test.rs"]
mod tests;
