//! 设置页面状态与消息。

mod message;
mod page;

#[cfg(test)]
pub(in crate::ui) use message::Appearance;
pub(in crate::ui) use message::Message;
pub(in crate::ui) use page::Page;
pub(super) use page::Work;
