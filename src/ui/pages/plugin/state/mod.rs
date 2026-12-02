//! 插件页面状态与消息。

mod message;
mod page;

pub(super) use message::Filter;
pub(in crate::ui) use message::Message;
pub(super) use message::SortOrder;
pub(in crate::ui) use page::ButtonIcons;
pub(in crate::ui) use page::Page;
pub(super) use page::PngHandle;
