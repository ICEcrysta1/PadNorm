//! 由各页组合的工作区内容和公共控件。

mod controls;
mod history;
mod plugin;
mod view;

pub(super) use controls::PROPERTY_INDENT;
pub(super) use controls::centered_content;
pub(super) use controls::header;
pub(super) use controls::save_actions;
pub(super) use controls::search_field;
pub(super) use controls::search_header;
pub(super) use controls::section_style;
pub(super) use controls::settings_panel;
pub(super) use controls::settings_section;
pub(super) use history::History;
pub(super) use history::edit_finished;
pub(super) use plugin::localized_text;
pub(super) use plugin::plugin_form;
pub(super) use plugin::plugin_name;
pub(super) use view::View;
