//! 统一通知与报错管线：所有错误/通知按来源分类后经唯一入口入队，由专门消费端
//! 投递。显示端消费通知时按当前语言渲染正文，界面侧也可通过 [`drain`] 取走通知。
//!
//! 生产端调用 [`push`]（或 [`error`]/[`warning`]/[`info`]）传入分类、消息和字段。
//! 队列统一处理去重、排序和消费生命周期。

mod queue;

pub use padnorm_platform::notification::Level;
pub use queue::Category;
pub use queue::Notification;
#[cfg(padnorm_desktop)]
pub(crate) use queue::diagnostic;
pub use queue::drain;
#[cfg(test)]
pub use queue::drain_matching;
pub use queue::error;
pub use queue::info;
pub use queue::push;
#[cfg(test)]
pub use queue::serial_guard;
pub use queue::set_diagnostic_sink;
pub use queue::warning;
pub(crate) use queue::with_consumer;
