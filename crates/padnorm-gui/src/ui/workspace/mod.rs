//! 由各页组合的工作区内容和公共控件。

mod controls;
mod history;
pub(super) mod plugin_form;
mod view;

pub(super) use controls::PROPERTY_INDENT;
pub(super) use controls::compact_action;
pub(super) use controls::header;
pub(super) use controls::header_action;
pub(super) use controls::icon_action;
pub(super) use controls::property_action;
pub(super) use controls::property_row;
pub(super) use controls::save_actions;
pub(super) use controls::search_header;
pub(super) use controls::section_style;
pub(super) use controls::setting_row;
pub(super) use history::History;
pub(super) use history::edit_finished;
pub(super) use view::View;
