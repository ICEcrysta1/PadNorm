//! 映射页面的状态、工作区和视图入口。

mod state;
mod view;

pub(in crate::ui) use state::BindingEdit;
pub(in crate::ui) use state::CurveEdit;
pub(in crate::ui) use state::Message;
pub(in crate::ui) use state::Page;
pub(in crate::ui) use state::Selection;
pub(in crate::ui) use state::workspace;
pub(super) use view::icons::touchpad_action_label;
pub(super) use view::other_config::view as other_config_view;
