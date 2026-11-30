//! 标题栏视图与 Windows 原生窗口边框的模块入口。

mod native;
mod view;

pub(super) use native::background;
pub(super) use native::resize_state;
pub(super) use view::Message;
pub(super) use view::Titlebar;
