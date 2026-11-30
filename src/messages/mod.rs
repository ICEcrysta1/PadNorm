//! 统一通知与报错管线：所有错误/通知按来源分类后经唯一入口入队，由专门消费端
//! 投递，不再由各函数自行决定如何报错、往哪报。当前消费端通过平台入口聚合弹窗；
//! 界面侧订阅可复用 [`drain`]。
//!
//! 生产端只调用 [`push`]（或 [`error`]/[`warning`]/[`info`]），传入分类与已本地化
//! 的文案；去重、排队、投递方式全部归本模块，避免错误散落与被各处的忙/守门逻辑吞掉。

mod queue;

pub use padnorm_platform::notification::Level;
pub use queue::Category;
pub use queue::Notification;
pub use queue::drain;
#[cfg(test)]
pub use queue::drain_matching;
pub use queue::error;
pub use queue::info;
pub use queue::push;
#[cfg(test)]
pub use queue::serial_guard;
pub use queue::warning;
pub(crate) use queue::with_consumer;
