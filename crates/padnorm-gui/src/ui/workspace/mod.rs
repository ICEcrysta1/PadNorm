//! 由各页组合的工作区内容和公共控件。

mod controls;
mod history;
mod plugin;
mod view;

pub(super) use controls::PROPERTY_INDENT;
pub(super) use controls::action_button;
pub(super) use controls::compact_action;
pub(super) use controls::header;
pub(super) use controls::icon_action;
pub(super) use controls::property_row;
pub(super) use controls::save_actions;
pub(super) use controls::search_header;
pub(super) use controls::section_style;
pub(super) use controls::setting_row;
pub(super) use history::History;
pub(super) use history::edit_finished;
pub(super) use plugin::localized_text;
pub(super) use plugin::plugin_form;
pub(super) use plugin::plugin_name;
pub(super) use view::View;
