//! 协调页面导航及共享的仓库刷新。

mod repositories;
mod state;

pub(in crate::ui) use state::Message;
pub(in crate::ui) use state::Page;
pub(in crate::ui) use state::Pages;
