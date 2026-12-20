//! 组合插件管理操作、共享筛选的两个插件分组与选中项属性。

use std::collections::BTreeMap;

use iced_controls::render::image;
use padnorm_core::plugins::repository::Catalog;
use padnorm_core::plugins::repository::Release;
use padnorm_i18n::message;

use super::super::Message;
use super::super::Page;
use crate::ui::app::theme::Palette;
use crate::ui::workspace::View;
use crate::ui::workspace::save_actions;
use crate::ui::workspace::search_header;

impl Page {
    pub(in crate::ui) fn view<'a, M: Clone + 'a>(
        &'a self,
        palette: Palette,
        catalog: &'a Catalog,
        logos: &'a BTreeMap<Release, image::Handle>,
        refresh: Option<M>,
        on_message: fn(Message) -> M,
    ) -> View<'a, M> {
        let library = self.library(catalog, logos);
        let ready = !self.operation.running();
        let dirty = ready && !self.configurations.is_empty();
        let actions = save_actions(
            palette,
            (ready && self.history.can_undo()).then_some(Message::Undo),
            (ready && self.history.can_redo()).then_some(Message::Redo),
            dirty.then_some(Message::DiscardChanges),
            dirty.then_some(Message::Save),
        );
        let header = search_header(
            palette,
            message::plugin_title(),
            message::plugin_search(),
            &self.search,
            Message::Search,
            Some(message::plugin_downloadable_count(&library.downloadable)),
            actions,
        );
        View::new(move |palette| self.list(palette, &library, refresh.as_ref(), on_message))
            .header(header.map(on_message))
            .properties(move |palette| self.properties(palette, catalog).map(on_message))
    }
}
