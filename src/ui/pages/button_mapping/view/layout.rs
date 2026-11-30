//! 映射工作区的页面布局、工具栏和图形及属性栏入口。

use iced::Border;
use iced::Element;
use iced::Fill;
use iced::Font;
use iced::Pixels;
use iced::font;
use iced::widget::Space;
use iced::widget::column;
use iced::widget::container;
use iced::widget::responsive;
use iced::widget::row;
use iced::widget::text;

use super::super::Message;
use super::super::Page;
use super::super::workspace::Message as WorkspaceMessage;
use super::super::workspace::Workspace;
use super::properties;
use crate::assets::action;
use crate::files::catalog::Snapshot;
use crate::i18n::message;
use crate::plugins::Registry;
use crate::ui::controls;
use crate::ui::controls::caption;
use crate::ui::controls::label;
use crate::ui::pages::catalog::Catalog;
use crate::ui::pages::catalog::check_icon;
use crate::ui::pages::catalog::profile_icon;
use crate::ui::pages::catalog::profile_name;
use crate::ui::pages::plugin::ButtonIcons;
use crate::ui::theme;
use crate::ui::theme::Palette;

impl Page {
    pub(in crate::ui) fn view<'a>(
        &'a self,
        palette: Palette,
        baseline: &'a Snapshot,
        catalog: &Catalog,
        icons: &'a ButtonIcons,
    ) -> Element<'a, Message> {
        let locked = catalog.mapping_busy();
        let saving_locked = !locked && catalog.busy();
        let dirty = self.dirty();
        let can_discard = dirty || self.conflict;
        let header = responsive(move |size| {
            let breadcrumb = || caption(palette, message::mapping_breadcrumb(&self.device.name));
            let title = || {
                text(message::mapping_title())
                    .font(Font {
                        weight: font::Weight::Semibold,
                        ..theme::FONT
                    })
                    .size(24)
                    .line_height(Pixels(35.0))
                    .color(palette.text_bright)
            };
            let discard = controls::button(
                palette,
                row![
                    controls::operation_icon(action::ROTATE_CCW, 14, palette.text_primary)
                        .opacity(if can_discard { 1.0_f32 } else { 0.5_f32 }),
                    label(palette, message::ui_reload()).color_maybe(None::<iced::Color>),
                ]
                .spacing(7)
                .align_y(iced::Center),
                controls::ButtonTone::Standard,
            )
            .on_press_maybe(can_discard.then_some(Message::Discard));
            let save = controls::button(
                palette,
                row![
                    check_icon(14, palette.success_foreground).opacity(if dirty {
                        1.0_f32
                    } else {
                        0.5_f32
                    }),
                    label(palette, message::ui_save_apply()).color_maybe(None::<iced::Color>),
                ]
                .spacing(7)
                .align_y(iced::Center),
                controls::ButtonTone::Success,
            )
            .on_press_maybe(dirty.then_some(Message::Save));
            let save = controls::lock_input(saving_locked, save);
            let actions: Element<'_, Message> = if size.width < 300.0 {
                column![discard, save].spacing(8).into()
            } else {
                row![discard, save].spacing(8).into()
            };
            // 窄窗口让操作换行，避免压缩标题或遮挡图形。
            if size.width < 640.0 {
                column![column![breadcrumb(), title()].spacing(5), actions]
                    .spacing(10)
                    .into()
            } else {
                // 操作按钮与大字标题同一行居中对齐，面包屑独立在上方。
                column![
                    breadcrumb(),
                    row![title().width(Fill), actions]
                        .spacing(10)
                        .align_y(iced::alignment::Vertical::Center)
                ]
                .spacing(5)
                .into()
            }
        })
        .height(iced::Shrink);
        let catalog = &baseline.settings.devices[self.device.id];
        let current = row![
            profile_icon(palette, true),
            label(palette, profile_name(&catalog.active)).color(palette.text_bright),
        ]
        .spacing(9)
        .align_y(iced::Center);
        let bar = container(
            row![
                current,
                label(palette, message::mapping_layer()).color(palette.text_bright),
                controls::segmented(
                    palette,
                    &[0, 1, 2, 3],
                    |layer| layer == self.layer,
                    |layer| Some(Message::Layer(layer)),
                    controls::SegmentedAppearance::Inset,
                ),
            ]
            .spacing(12)
            .align_y(iced::Center),
        )
        .padding(12)
        .width(Fill)
        .style(move |_| container::Style {
            background: Some(palette.control.into()),
            border: Border {
                radius: 6.0.into(),
                ..Border::default()
            },
            ..Default::default()
        });
        let mut body = column![header, bar].spacing(20).width(Fill).height(Fill);
        body = body.push(self.diagram.view(
            palette,
            self.selected,
            &self.draft.layers[self.layer],
            self.layer_changes(),
            self.capabilities,
            icons,
        ));
        controls::lock_input(
            locked,
            controls::panel(palette, body, palette.background).padding(20),
        )
    }

    pub(in crate::ui) fn properties<'a>(
        &'a self,
        palette: Palette,
        busy: bool,
        registry: &'a Registry,
        icons: &'a ButtonIcons,
    ) -> Element<'a, Message> {
        if !self.selected.is_supported(self.capabilities) {
            return iced::widget::Space::new().into();
        }
        properties::view(
            palette,
            (self.device, self.capabilities),
            self.selected,
            &self.draft.layers[self.layer],
            self.layer,
            self.layer_changes().contains(&self.selected),
            busy,
            registry,
            icons,
        )
    }
}

impl Workspace {
    pub(in crate::ui) fn view<'a>(
        &'a self,
        palette: Palette,
        catalog: &'a Catalog,
        icons: &'a ButtonIcons,
    ) -> Element<'a, WorkspaceMessage> {
        if let Some((id, page)) = self
            .selected
            .and_then(|id| self.pages.get(id).map(|page| (id, page)))
            && let Some(baseline) = catalog.snapshot(id)
        {
            return page
                .view(palette, baseline, catalog, icons)
                .map(move |message| WorkspaceMessage::ButtonMapping(id, message));
        }
        // 选中但无快照时显示加载中；加载失败经 messages 原生弹窗，不再内联报错。
        let text = if self.selected.is_some() {
            message::mapping_loading()
        } else if self.unconfigured {
            message::device_sdl_unconfigured()
        } else {
            message::device_connect_hint()
        };
        controls::panel(
            palette,
            container(controls::label(palette, text).color(palette.text)).center(Fill),
            palette.background,
        )
        .into()
    }

    pub(in crate::ui) fn properties<'a>(
        &'a self,
        palette: Palette,
        catalog: &'a Catalog,
        registry: &'a Registry,
        icons: &'a ButtonIcons,
    ) -> Element<'a, WorkspaceMessage> {
        if let Some((id, page)) = self
            .selected
            .and_then(|id| self.pages.get(id).map(|page| (id, page)))
        {
            return page
                .properties(palette, catalog.mapping_busy(), registry, icons)
                .map(move |message| WorkspaceMessage::ButtonMapping(id, message));
        }
        Space::new().into()
    }
}
