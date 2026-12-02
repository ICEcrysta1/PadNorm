//! 通知分类、去重、队列与消费生命周期。

use std::collections::VecDeque;
use std::sync::Condvar;
use std::sync::Mutex;
use std::sync::MutexGuard;
use std::sync::PoisonError;

use padnorm_i18n::message;
use padnorm_platform::notification::Level;

/// 通知来源分类，对应目前散落报错的几大归属。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Category {
    /// 映射配置与映射管线。
    Mapping,
    /// 全局设置与配置读写。
    Settings,
    /// 实体设备隔离与恢复。
    Isolation,
    /// 插件加载与运行。
    Plugin,
    /// 设备发现与会话。
    Device,
    /// 应用级（启动/退出/窗口等）。
    App,
}

impl Category {
    pub fn label(self) -> &'static str {
        match self {
            Self::Mapping => message::message_mapping(),
            Self::Settings => message::message_settings(),
            Self::Isolation => message::message_isolation(),
            Self::Plugin => message::message_plugin(),
            Self::Device => message::message_device(),
            Self::App => message::message_app(),
        }
    }
}

/// 一条待投递通知。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notification {
    pub category: Category,
    pub level: Level,
    pub message: String,
}

struct Queue {
    items: VecDeque<Notification>,
    finished: bool,
}

static QUEUE: Mutex<Queue> = Mutex::new(Queue {
    items: VecDeque::new(),
    finished: false,
});
static READY: Condvar = Condvar::new();

/// 通知队列锁； poisoning 不应让报错通道本身崩溃，取回内部数据继续。
fn queue() -> MutexGuard<'static, Queue> {
    QUEUE.lock().unwrap_or_else(PoisonError::into_inner)
}

/// 唯一推送入口：分类入队并唤醒消费端。已在队中的相同通知不重复入队，避免刷屏。
pub fn push(category: Category, level: Level, message: impl Into<String>) {
    let notification = Notification {
        category,
        level,
        message: message.into(),
    };
    let mut queue = queue();
    if !queue.items.contains(&notification) {
        queue.items.push_back(notification);
    }
    drop(queue);
    READY.notify_one();
}

/// 报错便捷入口。
pub fn error(category: Category, message: impl Into<String>) {
    push(category, Level::Error, message);
}

/// 警告便捷入口。
pub fn warning(category: Category, message: impl Into<String>) {
    push(category, Level::Warning, message);
}

/// 通知便捷入口。
pub fn info(category: Category, message: impl Into<String>) {
    push(category, Level::Info, message);
}

/// 取走当前全部待投递通知；消费端与后续界面订阅共用。
pub fn drain() -> Vec<Notification> {
    queue().items.drain(..).collect()
}

/// 测试串行守卫：队列为全局静态，断言通知的测试须互斥并先清空，避免并行互相取走。
#[cfg(test)]
pub fn serial_guard() -> MutexGuard<'static, ()> {
    static SERIAL: Mutex<()> = Mutex::new(());
    let guard = SERIAL.lock().unwrap_or_else(PoisonError::into_inner);
    drain();
    guard
}

/// 测试按文案子串取走匹配通知（如按唯一临时目录隔离本测试的报错），保留其余通知，
/// 避免并行测试互相取走对方的断言目标。
#[cfg(test)]
pub fn drain_matching(needle: &str) -> Vec<Notification> {
    let mut queue = queue();
    let mut matched = Vec::new();
    queue.items.retain(|item| {
        if item.message.contains(needle) {
            matched.push(item.clone());
            false
        } else {
            true
        }
    });
    matched
}

/// 窗口及后台生产者退出后，等消费线程投递队列中和正在显示的通知。
pub(crate) fn with_consumer<T>(run: impl FnOnce() -> T) -> T {
    let consumer = std::thread::spawn(|| consume(&QUEUE, &READY, display));
    let result = run();
    queue().finished = true;
    READY.notify_one();
    let _ = consumer.join();
    result
}

fn consume(queue: &Mutex<Queue>, ready: &Condvar, mut display: impl FnMut(&[Notification])) {
    loop {
        let guard = queue.lock().unwrap_or_else(PoisonError::into_inner);
        let mut guard = ready
            .wait_while(guard, |queue| queue.items.is_empty() && !queue.finished)
            .unwrap_or_else(PoisonError::into_inner);
        if guard.items.is_empty() {
            return;
        }
        let batch: Vec<_> = guard.items.drain(..).collect();
        drop(guard);
        display(&batch);
    }
}

/// 每批共用一条弹窗并按最高级别选图标。
#[cfg(not(test))]
fn display(batch: &[Notification]) {
    let level = batch
        .iter()
        .map(|item| item.level)
        .max()
        .unwrap_or(Level::Info);
    let mut text = String::new();
    for item in batch {
        text.push_str(&padnorm_i18n::display::notification_line(
            item.category.label(),
            &item.message,
        ));
    }
    padnorm_platform::notification::show(text.trim_end(), message::message_title(), level);
}

#[cfg(test)]
fn display(_: &[Notification]) {}

#[cfg(test)]
#[path = "../../tests/src/messages/queue_test.rs"]
mod tests;
