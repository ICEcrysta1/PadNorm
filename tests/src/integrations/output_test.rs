//! 核心回归测试观察统一出口收到的通知。

use std::sync::Mutex;
use std::sync::MutexGuard;
use std::sync::PoisonError;

use super::Notification;

static NOTICES: Mutex<Vec<Notification>> = Mutex::new(Vec::new());

pub(super) fn capture(notification: Notification) {
    NOTICES
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .push(notification);
}

pub(crate) fn drain() -> Vec<Notification> {
    std::mem::take(&mut *NOTICES.lock().unwrap_or_else(PoisonError::into_inner))
}

pub(crate) fn drain_matching(needle: &str) -> Vec<Notification> {
    let mut notices = NOTICES.lock().unwrap_or_else(PoisonError::into_inner);
    let mut matched = Vec::new();
    notices.retain(|notice| {
        if notice.message.to_string().contains(needle) {
            matched.push(notice.clone());
            false
        } else {
            true
        }
    });
    matched
}

pub(crate) fn serial_guard() -> MutexGuard<'static, ()> {
    static SERIAL: Mutex<()> = Mutex::new(());
    let guard = SERIAL.lock().unwrap_or_else(PoisonError::into_inner);
    drain();
    guard
}
