//! 映射工作区共用的工具栏、配置栏及图形和属性栏入口。

use iced_controls::Element;
use iced_controls::button;
use iced_controls::graphics;
use iced_controls::interaction::lock_input;
use iced_controls::layout as control_layout;
use iced_controls::layout::Center;
use iced_controls::layout::Container;
use iced_controls::layout::Fill;
use iced_controls::layout::column;
use iced_controls::layout::container;
use iced_controls::layout::responsive;
use iced_controls::layout::row;
use iced_controls::layout::space;
use iced_controls::segmented;
use iced_controls::style::Border;
use iced_controls::text as control_text;
use iced_controls::text::caption;
use iced_controls::text::label;
use iced_controls::text::text;
use padnorm_core::files::catalog::Snapshot;
use padnorm_core::mapping::SystemButton;
use padnorm_core::plugins::Registry;
use padnorm_i18n::message;

use super::super::Message;
use super::super::Page;
use super::super::workspace::Message as WorkspaceMessage;
use super::super::workspace::Workspace;
use super::properties;
use crate::assets::action;
use crate::assets::logo;
use crate::ui::pages::catalog::Catalog;
use crate::ui::pages::catalog::check_icon;
use crate::ui::pages::catalog::profile_icon;
use crate::ui::pages::catalog::profile_name;
use crate::ui::pages::main::page_title;
use crate::ui::pages::main::panel_header;
use crate::ui::pages::plugin::ButtonIcons;
use crate::ui::theme::Palette;

impl Page {
    pub(in crate::ui) fn view<'a>(
        &'a self,
        palette: Palette,
        baseline: &'a Snapshot,
        catalog: &Catalog,
        icons: &'a ButtonIcons,
        previous: Option<&'a Page>,
    ) -> Element<'a, WorkspaceMessage> {
        let id = self.device.id;
        let device = crate::ui::pages::input_name(self.device);
        let profile = profile_name(&baseline.settings.devices[id].active);
        let header = header(
            palette,
            message::mapping_breadcrumb(&device, &profile),
            message::mapping_title(),
            Some(self),
            catalog,
        );
        let bar = profile_bar(palette, profile, Some((id, self.layer)));
        let visible = previous.unwrap_or(self);
        let content = visible.diagram.view(
            palette,
            visible.selected,
            visible.draft.touchpad_split,
            &visible.draft.layers[visible.layer],
            visible.layer_changes(),
            visible.capabilities,
            visible.draft.output_kind(visible.device),
            icons,
        );
        let diagram = self
            .diagram
            .observe(
                palette,
                self.selected,
                self.draft.touchpad_split,
                lock_input(previous.is_some(), content),
            )
            .map(move |message| WorkspaceMessage::ButtonMapping(id, message));
        let body = column![header, bar, diagram]
            .spacing(20)
            .width(Fill)
            .height(Fill);
        lock_input(
            catalog.mapping_busy(),
            control_layout::panel(palette, body, palette.background).padding(20),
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
            return iced_controls::layout::space().into();
        }
        properties::view(self.into(), palette, busy, registry, icons)
    }
}

pub(super) fn header(
    palette: Palette,
    breadcrumb: String,
    title: &'static str,
    page: Option<&Page>,
    catalog: &Catalog,
) -> Element<'static, WorkspaceMessage> {
    let (discard, save) = page.map_or((None, None), |page| {
        let id = page.device.id;
        let dirty = page.dirty();
        (
            (dirty || page.conflict)
                .then_some(WorkspaceMessage::ButtonMapping(id, Message::Discard)),
            dirty.then_some(WorkspaceMessage::ButtonMapping(id, Message::Save)),
        )
    });
    let saving_locked = !catalog.mapping_busy() && catalog.busy();
    responsive(move |size| {
        let breadcrumb =
            container(caption(palette, breadcrumb.clone()).wrapping(text::Wrapping::None))
                .clip(true);
        let title = page_title(palette, title);
        let discard = button::view(
            palette,
            row![
                graphics::operation_icon(action::ROTATE_CCW, 14, palette.text_primary)
                    .opacity(if discard.is_some() { 1.0_f32 } else { 0.5_f32 }),
                label(palette, message::ui_reload())
                    .color_maybe(None::<iced_controls::style::Color>),
            ]
            .spacing(7)
            .align_y(iced_controls::layout::Center),
            button::Tone::Standard,
        )
        .on_press_maybe(discard.clone());
        let save = button::view(
            palette,
            row![
                check_icon(14, palette.success_foreground).opacity(if save.is_some() {
                    1.0_f32
                } else {
                    0.5_f32
                }),
                label(palette, message::ui_save_apply())
                    .color_maybe(None::<iced_controls::style::Color>),
            ]
            .spacing(7)
            .align_y(iced_controls::layout::Center),
            button::Tone::Success,
        )
        .on_press_maybe(save.clone());
        let save = lock_input(saving_locked, save);
        let actions: Element<'_, WorkspaceMessage> = if size.width < 300.0 {
            column![discard, save].spacing(8).into()
        } else {
            row![discard, save].spacing(8).into()
        };
        // 窄窗口让操作换行，避免压缩标题或遮挡图形。
        if size.width < 640.0 {
            column![panel_header(breadcrumb, title), actions]
                .spacing(10)
                .into()
        } else {
            panel_header(breadcrumb, row![title, actions].spacing(10).align_y(Center)).into()
        }
    })
    .height(iced_controls::layout::Shrink)
    .into()
}

pub(super) fn profile_bar<'a>(
    palette: Palette,
    profile: &'a str,
    layer: Option<(&'static str, usize)>,
) -> Container<'a, WorkspaceMessage> {
    let current = row![
        profile_icon(palette, true),
        label(palette, profile).color(palette.text_bright),
    ]
    .spacing(9)
    .align_y(iced_controls::layout::Center);
    let mut bar = row![current]
        .spacing(12)
        .align_y(iced_controls::layout::Center);
    if let Some((id, current_layer)) = layer {
        let layers: [usize; SystemButton::ALL.len()] = std::array::from_fn(|index| index);
        bar = bar
            .push(label(palette, message::mapping_layer()).color(palette.text_bright))
            .push(segmented::view(
                palette,
                &layers,
                |layer| layer == current_layer,
                |layer| Some(WorkspaceMessage::ButtonMapping(id, Message::Layer(layer))),
                segmented::Appearance::Inset,
            ));
    }
    container(bar)
        .padding(12)
        .width(Fill)
        .style(move |_| container::Style {
            background: Some(palette.control.into()),
            border: Border {
                radius: palette.radii.card.into(),
                ..Border::default()
            },
            ..Default::default()
        })
}

impl Workspace {
    pub(in crate::ui) fn view<'a>(
        &'a self,
        palette: Palette,
        catalog: &'a Catalog,
        icons: &'a ButtonIcons,
    ) -> Element<'a, WorkspaceMessage> {
        let previous = self.previous.and_then(|id| self.pages.get(id));
        if let Some(id) = self.selected {
            if let Some(page) = self.pages.get(id)
                && let Some(baseline) = catalog.snapshot(id)
            {
                let fallback = previous.filter(|_| !page.diagram.has_frame());
                return page.view(palette, baseline, catalog, icons, fallback);
            }
            // 首次加载配置期间保留原布局，旧设备的操作不能再生效。
            if let Some(page) = previous
                && let Some(baseline) = catalog.snapshot(page.device.id)
            {
                return lock_input(true, page.view(palette, baseline, catalog, icons, None));
            }
        }
        // 选中但无快照时显示加载中；加载失败经 messages 原生弹窗，不再内联报错。
        let text = if self.selected.is_some() {
            message::mapping_loading()
        } else {
            message::device_connect_hint()
        };
        let hint = control_text::label(palette, text).color(palette.text);
        let mut content = column![].align_x(Center).spacing(16);
        if self.selected.is_none() {
            content = content.push(graphics::Graphic::square(
                logo::recessed::handle(palette.background),
                256,
            ));
        }
        control_layout::panel(
            palette,
            container(content.push(hint)).center(Fill),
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
        space().into()
    }
}
