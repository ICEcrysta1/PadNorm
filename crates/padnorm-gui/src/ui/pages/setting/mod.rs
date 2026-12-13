//! 设置页面入口。

mod state;
mod view;

pub(in crate::ui) use state::Message;
pub(in crate::ui) use state::Page;
pub(super) use view::setting_row;
