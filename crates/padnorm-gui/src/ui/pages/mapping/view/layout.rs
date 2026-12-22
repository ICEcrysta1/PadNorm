//! 映射页面组合配置标题、手柄图与当前控件属性。

use iced_controls::Element;
use iced_controls::interaction::lock_input;
use iced_controls::layout::Fill;
use iced_controls::layout::column;
use iced_controls::layout::container;
use iced_controls::segmented;
use iced_controls::text::label;
use padnorm_core::mapping::ButtonBinding;
use padnorm_core::mapping::SystemButton;
use padnorm_core::mapping::gamepad::PressSource;
use padnorm_core::mapping::gamepad::models::DeviceDefinition;
use padnorm_core::mapping::gamepad::models::InputCapabilities;
use padnorm_core::plugins::Registry;
use padnorm_core::settings::profile::PluginSlot;
use padnorm_core::settings::profile::Profile;
use padnorm_i18n::message;

use super::super::Message;
use super::super::Page;
use super::super::Selection;
use super::super::workspace::Message as WorkspaceMessage;
use super::super::workspace::Workspace;
use crate::assets::keys::PluginButtonIcons;
use crate::ui::app::theme::PANEL_PADDING;
use crate::ui::app::theme::Palette;
use crate::ui::pages::catalog::Catalog;
use crate::ui::pages::catalog::profile_name;
use crate::ui::workspace;
use crate::ui::workspace::View;

/// 手柄图和属性栏共用同一份选区与草稿，切换设备时可分别指向新旧页面。
pub(super) struct Editor<'a> {
    pub(super) device: &'static DeviceDefinition,
    pub(super) capabilities: InputCapabilities,
    pub(super) selection: Selection,
    pub(super) draft: &'a Profile,
    pub(super) layer: usize,
}

impl<'a> From<&'a Page> for Editor<'a> {
    fn from(page: &'a Page) -> Self {
        Self {
            device: page.device,
            capabilities: page.capabilities,
            selection: page.selected,
            draft: &page.draft,
            layer: page.layer,
        }
    }
}

impl Editor<'_> {
    pub(super) fn bindings(
        &self,
        selection: Selection,
    ) -> impl Iterator<Item = (PressSource, Option<&ButtonBinding>)> {
        let layer = &self.draft.layers[self.layer];
        selection
            .supported_slots(self.capabilities)
            .filter_map(move |slot| match slot {
                PluginSlot::Button(source) => Some((source, layer.binding(source))),
                PluginSlot::Axis(_) => None,
            })
    }
}

impl Page {
    fn body<'a>(
        &'a self,
        palette: Palette,
        icons: &'a PluginButtonIcons,
        previous: Option<&'a Page>,
    ) -> Element<'a, Message> {
        let layers = (0..SystemButton::ALL.len()).map(|layer| {
            (
                layer == self.layer,
                message::mapping_layer(&layer),
                Message::Layer(layer),
            )
        });
        let bar = container(segmented::view(palette, layers)).padding(PANEL_PADDING);

        let visible = previous.unwrap_or(self);
        let content = visible
            .diagram
            .view(palette, visible.into(), visible.layer_changes(), icons);
        let diagram = self.diagram.observe(
            palette,
            self.selected,
            self.draft.touchpad_split,
            lock_input(previous.is_some(), content),
        );
        column![bar, diagram].width(Fill).height(Fill).into()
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
        let action = |message| WorkspaceMessage::ForDevice(id, message);
        let dirty = page.dirty();
        // 写入时整页已锁定，保留保存按钮原来的外观。
        let can_save = dirty && !catalog.reordering();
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
        self.page_with_profile(catalog, catalog.selected()?)
    }

    fn page_with_profile<'a>(
        &'a self,
        catalog: &'a Catalog,
        id: &str,
    ) -> Option<(&'a Page, &'a str)> {
        let profile = &catalog.snapshot(id)?.catalog.active;
        Some((self.pages.get(id)?, profile_name(profile)))
    }

    pub(in crate::ui) fn view<'a>(
        &'a self,
        palette: Palette,
        catalog: &'a Catalog,
        registry: &'a Registry,
        icons: &'a PluginButtonIcons,
    ) -> View<'a, WorkspaceMessage> {
        let current = self.current(catalog);
        let previous = self.previous.and_then(|id| self.pages.get(id));
        // 等待新型号的配置时保留原布局并锁定旧设备的输入；配置到达后只保留旧图。
        let visible = current.or_else(|| self.page_with_profile(catalog, self.previous?));
        if let Some((page, _)) = visible {
            let locked = current.is_none() || catalog.locks_mapping();
            let fallback = previous.filter(|_| !page.diagram.has_frame());
            let route = move |message| WorkspaceMessage::ForDevice(page.device.id, message);
            return View::new(move |palette| {
                lock_input(locked, page.body(palette, icons, fallback)).map(route)
            })
            .header(lock_input(locked, header(palette, visible, catalog)))
            .properties(move |palette| {
                page.properties(palette, locked, registry, icons).map(route)
            });
        }
        let hint = if catalog.selected().is_some() {
            message::mapping_loading()
        } else {
            message::device_connect_hint()
        };
        View::new(move |palette| {
            container(label(palette, hint).color(palette.foreground_secondary))
                .center(Fill)
                .into()
        })
    }
}
