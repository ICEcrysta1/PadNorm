//! 左侧配置列表与共用的配置名称和图标。

use iced::Element;
use iced::Fill;
use iced::widget::Space;
use iced::widget::column;
use iced::widget::row;

use super::super::Catalog;
use super::super::Message;
use super::super::OperationKind;
use super::super::profile_name;
use super::menu;
use crate::assets::action;
use crate::assets::navigation;
use crate::assets::status;
use crate::i18n::message;
use crate::settings::is_default_profile;
use crate::ui::controls;
use crate::ui::controls::caption;
use crate::ui::controls::label;
use crate::ui::theme::Palette;

impl Catalog {
    /// 配置列表保留输入控件，后台目录操作只锁定输入。
    pub(in crate::ui) fn profiles(
        &self,
        palette: Palette,
        device: &str,
        dirty: bool,
    ) -> Element<'_, Message> {
        let Some(snapshot) = self.snapshot(device) else {
            // 无快照（首载在途/失败）不内联报错，错误经 messages 原生弹窗投递。
            return Space::new().into();
        };
        let catalog = &snapshot.settings.devices[snapshot.device.id];
        let device = snapshot.device.id;
        let pinned = usize::from(
            catalog
                .profiles
                .first()
                .is_some_and(|name| is_default_profile(name)),
        );
        let reordering = self.operation.active() == Some(&OperationKind::Reorder);
        let enabled = !dirty && self.profile_edit.is_none();
        let add = menu::add(palette, enabled);
        let mut content = column![
            row![
                caption(palette, message::profile_list_title()),
                Space::new().width(Fill),
                add
            ]
            .align_y(iced::Center),
        ]
        .spacing(14)
        .width(Fill);
        let entries = catalog.profiles.iter().map(|name| {
            let key = (device, name.clone());
            if let Some(edit) = &self.profile_edit
                && edit.original.as_ref() == Some(name)
            {
                return (key, menu::editor(palette, &edit.name, !dirty));
            }
            let active = name == &catalog.active;
            let entry = controls::button(
                palette,
                row![
                    profile_icon(palette, active),
                    label(palette, profile_name(name))
                        .color(if active {
                            palette.text_primary
                        } else {
                            palette.text
                        })
                        .width(Fill),
                ]
                .spacing(8)
                .align_y(iced::Center),
                controls::ButtonTone::Text,
            )
            .width(Fill)
            .on_press_maybe((enabled && !active).then(|| Message::Activate(name.clone())));
            let item = row![
                entry,
                menu::view(palette, name, enabled, catalog.profiles.len() > 1)
            ]
            .spacing(8)
            .align_y(iced::Center);
            (key, item.into())
        });
        let drag = if reordering {
            controls::ReorderDrag::Saving
        } else if enabled && !self.busy() && catalog.profiles.len() > pinned + 1 {
            controls::ReorderDrag::Enabled {
                pinned,
                on_drop: |(device, source): &(&'static str, String), (_, target)| {
                    Message::MoveProfile(device, source.clone(), target.clone())
                },
            }
        } else {
            controls::ReorderDrag::Disabled
        };
        content = content.push(controls::reorder_column(entries, 14.0, drag));
        if let Some(edit) = &self.profile_edit
            && edit.original.is_none()
        {
            content = content.push(menu::editor(palette, &edit.name, !dirty));
        }
        // 有未保存草稿时提示先保存或撤销（迁自原映射页 profiles 的 dirty 提示）。
        if dirty {
            content = content.push(caption(palette, message::profile_actions_hint()));
        }
        controls::lock_input(self.busy(), content)
    }
}

pub(in crate::ui) fn check_icon(size: u32, color: iced::Color) -> controls::Graphic {
    controls::operation_icon(action::CHECK, size, color)
}

pub(in crate::ui) fn profile_icon(palette: Palette, active: bool) -> controls::Graphic {
    let (icon, color) = if active {
        (status::CIRCLE_DOT, palette.curve)
    } else {
        (navigation::FILE, palette.axis)
    };
    controls::operation_icon(icon, 14, color)
}
