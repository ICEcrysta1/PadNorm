//! Windows 弹窗队列的顺序、去重与退出排空。

use padnorm_core::integrations::output::Category;
use padnorm_core::integrations::output::Level;

use super::Finish;
use super::Messages;
use super::Notification;

fn notice(category: Category, level: Level, text: &str) -> Notification {
    Notification {
        category,
        level,
        message: text.into(),
    }
}

fn drain(messages: &Messages) -> Vec<Notification> {
    drop(Finish(messages));
    let mut shown = Vec::new();
    messages.consume(|batch| shown.extend(batch));
    shown
}

#[test]
fn consumes_notifications_in_order() {
    let messages = Messages::default();
    let batch = [
        notice(Category::Mapping, Level::Error, "映射错误"),
        notice(Category::Settings, Level::Warning, "设置警告"),
        notice(Category::Isolation, Level::Info, "隐藏通知"),
    ];
    for notification in &batch {
        messages.push(notification.clone());
    }
    assert_eq!(drain(&messages), batch);
    assert!(messages.queue().items.is_empty());
    // 级别序关系供聚合弹窗取最高严重度。
    assert!(Level::Error > Level::Warning && Level::Warning > Level::Info);
}

#[test]
fn identical_pending_notification_is_deduplicated() {
    let messages = Messages::default();
    let first = notice(Category::Device, Level::Error, "同一错误");
    let plugin = notice(Category::Plugin, Level::Error, "同一错误");
    let warning = notice(Category::Device, Level::Warning, "同一错误");
    for item in [&first, &first, &first, &plugin, &warning] {
        messages.push(item.clone());
    }
    assert_eq!(drain(&messages), [first, plugin, warning]);
}

#[test]
fn consumer_delivers_queued_errors_before_returning_at_shutdown() {
    let messages = Messages::default();
    let first = notice(Category::Mapping, Level::Error, "映射保存失败");
    let last = notice(Category::App, Level::Error, "退出时布局保存失败");
    messages.push(first.clone());
    let mut shown = Vec::new();
    messages.consume(|batch| {
        shown.extend(batch);
        if shown.len() == 1 {
            // 第一个弹窗还在显示时，最后一个保存失败并且生产者退出。
            messages.push(last.clone());
            drop(Finish(&messages));
        }
    });
    assert_eq!(shown, [first, last]);
}
