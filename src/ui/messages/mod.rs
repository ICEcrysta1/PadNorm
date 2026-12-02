//! Windows 前端的弹窗与通知队列。

mod popup;
mod queue;

pub(super) use popup::show_failure;
pub(super) use queue::Messages;
