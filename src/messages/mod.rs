//! 统一通知与报错管线：所有错误/通知按来源分类后经唯一入口入队，由专门消费端
//! 投递，不再由各函数自行决定如何报错、往哪报。当前消费端为独立的原生 Windows
//! 窗口（聚合弹窗）；界面侧订阅接入后续另行实现，届时复用 [`drain`] 即可。
//!
//! 生产端只调用 [`push`]（或 [`error`]/[`warning`]/[`info`]），传入分类与已本地化
//! 的文案；去重、排队、投递方式全部归本模块，避免错误散落与被各处的忙/守门逻辑吞掉。

#[cfg(windows)]
use crate::i18n::message;
use std::collections::VecDeque;
use std::sync::Condvar;
use std::sync::Mutex;
use std::sync::MutexGuard;
use std::sync::PoisonError;

/// 通知来源分类，对应目前散落报错的几大归属。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Category {
    /// 映射配置与映射管线。
    Mapping,
    /// 全局设置与配置读写。
    Settings,
    /// HidHide 设备隐藏。
    Hidhide,
    /// 插件加载与运行。
    Plugin,
    /// 设备发现与会话。
    Device,
    /// 应用级（启动/退出/窗口等）。
    App,
}

/// 通知级别；序关系用于聚合弹窗时取最高严重度选图标。
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    Info,
    Warning,
    Error,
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

/// 子进程和尽力而为的清理保留 stderr 诊断，避免在退出或重试期间触发通知。
#[cfg(windows)]
#[expect(clippy::disallowed_macros, reason = "运行时内部诊断的统一 stderr 入口")]
pub(crate) fn diagnostic(message: impl std::fmt::Display) {
    eprintln!("{message}");
}

/// 应用启动或退出失败时，通知消费线程已结束，原生对话框同步投递最后一条错误。
#[cfg(windows)]
pub(crate) fn show_app_error(error: &std::io::Error) {
    show_native(
        &message::app_error(error),
        message::app_error_title(),
        Level::Error,
    );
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
#[cfg(windows)]
pub(crate) fn with_consumer<T>(run: impl FnOnce() -> T) -> T {
    let consumer = std::thread::spawn(|| consume(&QUEUE, &READY, display));
    let result = run();
    queue().finished = true;
    READY.notify_one();
    let _ = consumer.join();
    result
}

#[cfg(any(windows, test))]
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

/// 聚合一批通知为一条弹窗，按最高级别选图标，避免逐条弹窗刷屏。
#[cfg(all(not(test), windows))]
fn display(batch: &[Notification]) {
    let level = batch
        .iter()
        .map(|item| item.level)
        .max()
        .unwrap_or(Level::Info);
    let mut text = String::new();
    for item in batch {
        text.push_str(&crate::i18n::display::notification_line(item));
    }
    show_native(text.trim_end(), message::message_title(), level);
}

/// 独立原生窗口投递（不依赖界面线程，忙/守门状态不会吞掉错误）。
#[cfg(windows)]
#[expect(
    clippy::disallowed_methods,
    reason = "统一通知的 Windows 消费端及应用生命周期末端共用"
)]
fn show_native(text: &str, title: &str, level: Level) {
    use windows_sys::Win32::UI::WindowsAndMessaging::MB_ICONERROR;
    use windows_sys::Win32::UI::WindowsAndMessaging::MB_ICONINFORMATION;
    use windows_sys::Win32::UI::WindowsAndMessaging::MB_ICONWARNING;
    use windows_sys::Win32::UI::WindowsAndMessaging::MB_OK;
    use windows_sys::Win32::UI::WindowsAndMessaging::MB_SETFOREGROUND;
    use windows_sys::Win32::UI::WindowsAndMessaging::MessageBoxW;

    let icon = match level {
        Level::Error => MB_ICONERROR,
        Level::Warning => MB_ICONWARNING,
        Level::Info => MB_ICONINFORMATION,
    };
    let message: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    let title: Vec<u16> = title.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            message.as_ptr(),
            title.as_ptr(),
            MB_OK | icon | MB_SETFOREGROUND,
        );
    }
}

#[cfg(all(test, windows))]
fn display(_batch: &[Notification]) {}

#[cfg(test)]
#[path = "../../tests/src/messages/mod_test.rs"]
mod tests;
