//! 左侧配置列表与拖动排序。

use iced_controls::Element;
use iced_controls::button;
use iced_controls::graphics;
use iced_controls::layout::Fill;
use iced_controls::layout::collapsible;
use iced_controls::layout::column;
use iced_controls::layout::space;
use iced_controls::text::caption;
use padnorm_core::settings::is_default_profile;
use padnorm_i18n::message;

use super::Catalog;
use super::Message;
use super::menu;
use super::profile_name;
use crate::assets::navigation;
use crate::assets::status;
use crate::ui::app::theme::ICON_SIZE;
use crate::ui::app::theme::ITEM_SPACING;
use crate::ui::app::theme::Palette;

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
        let reordering = self.reordering();
        let enabled = !dirty && self.profile_edit.is_none();
        let sortable = enabled && !self.busy() && catalog.profiles.len() > pinned + 1;
        let content = collapsible(
            palette,
            message::profile_list_title(),
            &self.profile_section,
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
                    let icon = if active {
                        status::CIRCLE_DOT
                    } else {
                        navigation::FILE
                    };
                    let menu = menu::view(palette, name, enabled, catalog.profiles.len() > 1);
                    let entry = button::navigation(
                        palette,
                        active,
                        graphics::operation_icon(icon, ICON_SIZE, None),
                        profile_name(name),
                        Some(menu),
                    );
                    let entry = if sortable {
                        entry.on_release(Message::Activate(name.clone()))
                    } else {
                        entry.on_press_maybe(
                            (enabled && !active).then(|| Message::Activate(name.clone())),
                        )
                    };
                    (key, entry.into())
                });
                let drag = if reordering {
                    iced_controls::reorder::ReorderDrag::Saving
                } else if sortable {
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
                    palette,
                    entries,
                    ITEM_SPACING,
                    drag
                )]
                .spacing(ITEM_SPACING)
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
