//! 插件页面状态与消息。

mod local;
mod message;
mod page;
mod readme;

pub(super) use message::Filter;
pub(in crate::ui) use message::Message;
pub(super) use message::Selection;
pub(super) use message::SortOrder;
pub(in crate::ui) use page::Page;
