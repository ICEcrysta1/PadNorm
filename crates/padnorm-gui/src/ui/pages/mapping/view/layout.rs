//! 映射页面组合配置标题、手柄图与当前控件属性。

use iced_controls::Element;
use iced_controls::graphics;
use iced_controls::interaction::lock_input;
use iced_controls::layout::Center;
use iced_controls::layout::Fill;
use iced_controls::layout::column;
use iced_controls::layout::container;
use iced_controls::layout::space;
use iced_controls::segmented;
use iced_controls::style::Style;
use iced_controls::text::label;
use padnorm_core::mapping::SystemButton;
use padnorm_core::plugins::Registry;
use padnorm_i18n::message;

use super::super::Message;
use super::super::Page;
use super::super::workspace::Message as WorkspaceMessage;
use super::super::workspace::Workspace;
use super::properties;
use crate::assets::logo;
use crate::ui::app::theme::Palette;
use crate::ui::pages::catalog::Catalog;
use crate::ui::pages::catalog::profile_name;
use crate::ui::workspace;
use crate::ui::workspace::View;
use crate::ui::workspace::plugin_form::ButtonIcons;

impl Page {
    fn body<'a>(
        &'a self,
        palette: Palette,
        icons: &'a ButtonIcons,
        previous: Option<&'a Page>,
    ) -> Element<'a, Message> {
        let layers: [usize; SystemButton::ALL.len()] = std::array::from_fn(|index| index);
        let dimensions = Style::from(palette).dimensions;
        // 每个层按钮为正方形，分段栏随可用层数和控件样式伸缩。
        let side = dimensions.control_height - 2.0 * dimensions.segmented_padding;
        let width = side * layers.len() as f32
            + dimensions.segmented_spacing * (layers.len() - 1) as f32
            + dimensions.segmented_padding * 2.0;
        let bar = container(
            segmented::view(
                palette,
                &layers,
                |layer| layer == self.layer,
                |layer| Some(Message::Layer(layer)),
                segmented::Appearance::Inset,
            )
            .width(width),
        )
        .padding(8);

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
        let diagram = self.diagram.observe(
            palette,
            self.selected,
            self.draft.touchpad_split,
            lock_input(previous.is_some(), content),
        );
        column![bar, diagram].width(Fill).height(Fill).into()
    }

    pub(in crate::ui) fn properties<'a>(
        &'a self,
        palette: Palette,
        busy: bool,
        registry: &'a Registry,
        icons: &'a ButtonIcons,
    ) -> Element<'a, Message> {
        if !self.selected.is_supported(self.capabilities) {
            return space().into();
        }
        properties::view(self.into(), palette, busy, registry, icons)
    }
}

pub(super) fn header<'a>(
    palette: Palette,
    selected: Option<(&Page, &'a str)>,
    catalog: &Catalog,
) -> Element<'a, WorkspaceMessage> {
    let title = selected
        .map(|(_, name)| name)
        .unwrap_or(message::other_configuration_title());
    let (undo, redo, reload, save) = selected.map_or((None, None, None, None), |(page, _)| {
        let id = page.device.id;
        let action = |message| WorkspaceMessage::ButtonMapping(id, message);
        let dirty = page.dirty();
        // 写入时整页已锁定，保留保存按钮原来的外观。
        let can_save = dirty && (!catalog.busy() || catalog.mapping_busy());
        (
            page.history.can_undo().then_some(action(Message::Undo)),
            page.history.can_redo().then_some(action(Message::Redo)),
            (dirty || page.conflict).then_some(action(Message::Discard)),
            can_save.then_some(WorkspaceMessage::Save(id)),
        )
    });
    workspace::header(
        palette,
        title,
        workspace::save_actions(palette, undo, redo, reload, save),
    )
}

impl Workspace {
    pub(super) fn current<'a>(&'a self, catalog: &'a Catalog) -> Option<(&'a Page, &'a str)> {
        let id = self.selected?;
        let profile = &catalog.snapshot(id)?.settings.devices[id].active;
        Some((self.pages.get(id)?, profile_name(profile)))
    }

    pub(in crate::ui) fn view<'a>(
        &'a self,
        palette: Palette,
        catalog: &'a Catalog,
        registry: &'a Registry,
        icons: &'a ButtonIcons,
    ) -> View<'a, WorkspaceMessage> {
        let current = self.current(catalog);
        let previous = self.previous.and_then(|id| self.pages.get(id));
        // 等待新型号的配置时保留原布局并锁定旧设备的输入；配置到达后只保留旧图。
        let visible = current.or_else(|| {
            let old = previous?;
            let id = old.device.id;
            Some((
                old,
                profile_name(&catalog.snapshot(id)?.settings.devices[id].active),
            ))
        });
        if let Some((page, _)) = visible {
            let locked = current.is_none() || catalog.mapping_busy();
            let fallback = previous.filter(|_| !page.diagram.has_frame());
            let route = move |message| WorkspaceMessage::ButtonMapping(page.device.id, message);
            return View::new(move |palette| {
                lock_input(locked, page.body(palette, icons, fallback)).map(route)
            })
            .header(lock_input(locked, header(palette, visible, catalog)))
            .properties(move |palette| {
                page.properties(palette, locked, registry, icons).map(route)
            });
        }
        View::new(move |palette| {
            let mut content = column![].align_x(Center).spacing(16);
            let hint = if self.selected.is_some() {
                message::mapping_loading()
            } else {
                content = content.push(graphics::Graphic::square(
                    logo::recessed::handle(palette.background),
                    256,
                ));
                message::device_connect_hint()
            };
            container(content.push(label(palette, hint).color(palette.text)))
                .center(Fill)
                .into()
        })
    }
}
