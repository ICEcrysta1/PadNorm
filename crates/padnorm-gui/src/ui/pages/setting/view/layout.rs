//! 设置页的搜索、分组折叠和操作区。

use iced_controls::Element;
use iced_controls::button;
use iced_controls::interaction::lock_input;
use iced_controls::layout::Fill;
use iced_controls::layout::Padding;
use iced_controls::layout::collapsible;
use iced_controls::layout::column;
use iced_controls::layout::list_panel;
use iced_controls::text::caption;
use padnorm_core::plugins::Registry;
use padnorm_core::plugins::repository::Catalog;
use padnorm_i18n::message;

use super::super::Message;
use super::super::Page;
use super::super::state::Section;
use super::super::state::Work;
use super::appearance;
use super::mappings;
use super::repositories;
use crate::assets::action;
use crate::ui::app::theme::Palette;
use crate::ui::workspace::View;
use crate::ui::workspace::icon_action;
use crate::ui::workspace::save_actions;
use crate::ui::workspace::search_header;
use crate::ui::workspace::section_style;

impl Page {
    pub(in crate::ui) fn view<'a>(
        &'a self,
        palette: Palette,
        catalog: &'a Catalog,
        refreshing: bool,
        registry: &'a Registry,
    ) -> View<'a, Message> {
        let work = self.preference_work();
        let locked = work.is_some();
        let status = match work {
            Some(Work::Save) => Some(message::ui_saving()),
            Some(Work::Reload) => Some(message::settings_status_reloading()),
            None if refreshing => Some(message::settings_status_loading_sources()),
            None => None,
        };
        let actions = save_actions(
            palette,
            self.history.can_undo().then_some(Message::Undo),
            self.history.can_redo().then_some(Message::Redo),
            Some(Message::Reload),
            self.draft_changed().then_some(Message::Save),
        );
        let header = search_header(
            palette,
            message::settings_title(),
            message::settings_search(),
            &self.search,
            Message::Search,
            status.map(str::to_owned),
            actions,
        );
        let search = self.search.trim().to_lowercase();
        View::new(move |palette| {
            let mut sections = Vec::new();
            for (group, title) in [
                (
                    Section::Repositories,
                    message::settings_online_repositories(),
                ),
                (Section::Mappings, message::settings_persistent_mapping()),
                (Section::Other, message::settings_other()),
            ] {
                // 命中分组名时保留整组内容，切换搜索不改变用户的折叠选择。
                let query = if matches(&search, &[title]) {
                    ""
                } else {
                    &search
                };
                let build = || match group {
                    Section::Repositories => {
                        repositories::view(palette, self, catalog, refreshing, query)
                    }
                    Section::Mappings => mappings::view(palette, self, query),
                    Section::Other => appearance::view(palette, self, registry, query),
                };
                let content = if query.is_empty() {
                    None
                } else if let Some(filtered) = build() {
                    Some(filtered)
                } else {
                    continue;
                };
                let defaults = (group == Section::Other).then(|| {
                    button::view(
                        palette,
                        caption(palette, message::ui_defaults()),
                        button::Tone::Text,
                    )
                    .padding(8)
                    .on_press(Message::Defaults)
                    .into()
                });
                sections.push(
                    collapsible(
                        section_style(palette),
                        title,
                        !self.collapsed.contains(&group),
                        Message::ToggleSection(group),
                        defaults,
                        || {
                            content
                                .or_else(build)
                                .unwrap_or_else(|| iced_controls::layout::space().into())
                        },
                    )
                    .into(),
                );
            }
            if sections.is_empty() {
                sections.push(caption(palette, message::ui_no_results()).into());
            }
            let list = column(sections).spacing(12).width(Fill);
            list_panel(palette, None, lock_input(locked, list))
        })
        .header(lock_input(locked, header))
    }
}

pub(super) fn matches(query: &str, values: &[&str]) -> bool {
    query.is_empty()
        || values
            .iter()
            .any(|value| value.to_lowercase().contains(query))
}

pub(super) fn rows(items: Vec<Element<'_, Message>>) -> Option<Element<'_, Message>> {
    (!items.is_empty()).then(|| {
        column(items)
            .width(Fill)
            .spacing(2)
            .padding(Padding::ZERO.left(8))
            .into()
    })
}

pub(super) fn remove_button(palette: Palette, message: Message) -> Element<'static, Message> {
    icon_action(palette, action::TRASH, palette.danger)
        .on_press(message)
        .into()
}
