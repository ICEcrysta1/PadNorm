//! 映射页面状态、消息和工作区。

mod message;
mod page;
mod selection;
pub(in crate::ui) mod workspace;

pub(in crate::ui) use message::BindingEdit;
pub(in crate::ui) use message::CurveEdit;
pub(in crate::ui) use message::Message;
pub(in crate::ui) use page::Page;
pub(in crate::ui) use selection::Selection;
