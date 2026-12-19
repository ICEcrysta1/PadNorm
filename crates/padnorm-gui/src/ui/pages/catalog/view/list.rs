//! 左侧配置列表与共用的配置名称和图标。

use iced_controls::Element;
use iced_controls::button;
use iced_controls::graphics;
use iced_controls::layout::Fill;
use iced_controls::layout::Padding;
use iced_controls::layout::collapsible;
use iced_controls::layout::column;
use iced_controls::layout::container;
use iced_controls::layout::row;
use iced_controls::layout::space;
use iced_controls::text::caption;
use iced_controls::text::label;
use padnorm_core::settings::is_default_profile;
use padnorm_i18n::message;

use super::super::Catalog;
use super::super::Message;
use super::super::OperationKind;
use super::super::profile_name;
use super::menu;
use crate::assets::action;
use crate::assets::navigation;
use crate::assets::status;
use crate::ui::pages::left::SIDEBAR_NAV_PADDING;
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
            return space().into();
        };
        let catalog = &snapshot.settings.devices[snapshot.device.id];
        let device = snapshot.device.id;
        let pinned = usize::from(
            catalog
                .profiles
                .first()
                .is_some_and(|name| is_default_profile(name)),
        );
        let row_height = iced_controls::style::Style::from(palette)
            .dimensions
            .control_height;
        let reordering = self.operation.active() == Some(&OperationKind::Reorder);
        let enabled = !dirty && self.profile_edit.is_none();
        let content = collapsible(
            palette,
            message::profile_list_title(),
            !self.profiles_collapsed,
            Message::ToggleProfiles,
            Some(menu::add(palette, enabled)),
            || {
                let entries = catalog.profiles.iter().map(|name| {
                    let key = (device, name.clone());
                    if let Some(edit) = &self.profile_edit
                        && edit.original.as_ref() == Some(name)
                    {
                        return (key, menu::editor(palette, &edit.name, !dirty));
                    }
                    let active = name == &catalog.active;
                    let entry = button::view(
                        palette,
                        row![
                            profile_icon(palette, active),
                            label(palette, profile_name(name))
                                .color(if active {
                                    palette.text_bright
                                } else {
                                    palette.text
                                })
                                .wrapping(iced_controls::text::text::Wrapping::None)
                                .width(Fill),
                        ]
                        .spacing(8)
                        .align_y(iced_controls::layout::Center),
                        button::Tone::Text,
                    )
                    .width(Fill)
                    .height(row_height)
                    .padding(Padding::new(SIDEBAR_NAV_PADDING).right(0))
                    .on_press_maybe((enabled && !active).then(|| Message::Activate(name.clone())));
                    let item = row![
                        entry,
                        menu::view(palette, name, enabled, catalog.profiles.len() > 1)
                    ]
                    .spacing(8)
                    .align_y(iced_controls::layout::Center);
                    let item = container(item).style(move |_| container::Style {
                        background: active.then(|| palette.control_hover.into()),
                        border: iced_controls::style::Border::default()
                            .rounded(palette.radii.control),
                        ..Default::default()
                    });
                    (key, item.into())
                });
                let drag = if reordering {
                    iced_controls::reorder::ReorderDrag::Saving
                } else if enabled && !self.busy() && catalog.profiles.len() > pinned + 1 {
                    iced_controls::reorder::ReorderDrag::Enabled {
                        pinned,
                        on_drop: |(device, source): &(&'static str, String), (_, target)| {
                            Message::MoveProfile(device, source.clone(), target.clone())
                        },
                    }
                } else {
                    iced_controls::reorder::ReorderDrag::Disabled
                };
                let mut content = column![iced_controls::reorder::reorder_column(
                    palette, entries, 14.0, drag
                )]
                .spacing(14)
                .width(Fill);
                if let Some(edit) = &self.profile_edit
                    && edit.original.is_none()
                {
                    content = content.push(menu::editor(palette, &edit.name, !dirty));
                }
                // 有未保存草稿时提示先保存或撤销（迁自原映射页 profiles 的 dirty 提示）。
                if dirty {
                    content = content.push(caption(palette, message::profile_actions_hint()));
                }
                content.into()
            },
        );
        iced_controls::interaction::lock_input(self.busy(), content)
    }
}

pub(in crate::ui) fn check_icon(
    size: u32,
    color: iced_controls::style::Color,
) -> graphics::Graphic {
    graphics::operation_icon(action::CHECK, size, color)
}

pub(in crate::ui) fn profile_icon(palette: Palette, active: bool) -> graphics::Graphic {
    let (icon, color) = if active {
        (status::CIRCLE_DOT, palette.text_bright)
    } else {
        (navigation::FILE, palette.text)
    };
    graphics::operation_icon(icon, 16, color)
}
