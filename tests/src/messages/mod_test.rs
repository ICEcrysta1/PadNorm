//! 统一通知管线回归：分类、级别、去重、顺序与取走。

use super::{Category, Level, drain, error, info, push, serial_guard, warning};

#[test]
fn push_categorizes_levels_and_drains_in_order() {
    let _guard = serial_guard();
    error(Category::Mapping, "映射错误");
    warning(Category::Settings, "设置警告");
    info(Category::Hidhide, "隐藏通知");
    let batch = drain();
    assert_eq!(batch.len(), 3);
    assert_eq!(batch[0].category, Category::Mapping);
    assert_eq!(batch[0].level, Level::Error);
    assert_eq!(batch[0].message, "映射错误");
    assert_eq!(batch[1].category, Category::Settings);
    assert_eq!(batch[1].level, Level::Warning);
    assert_eq!(batch[2].category, Category::Hidhide);
    assert_eq!(batch[2].level, Level::Info);
    assert!(drain().is_empty());
    // 级别序关系供聚合弹窗取最高严重度。
    assert!(Level::Error > Level::Warning && Level::Warning > Level::Info);
}

#[test]
fn identical_pending_notification_is_deduplicated() {
    let _guard = serial_guard();
    error(Category::Device, "同一错误");
    error(Category::Device, "同一错误");
    push(Category::Device, Level::Error, "同一错误");
    assert_eq!(drain().len(), 1);
    // 分类或文案不同则不去重。
    error(Category::Device, "同一错误");
    error(Category::Plugin, "同一错误");
    assert_eq!(drain().len(), 2);
}

#[test]
fn consumer_delivers_queued_errors_before_returning_at_shutdown() {
    use std::sync::{Condvar, Mutex};

    let first = super::Notification {
        category: Category::Mapping,
        level: Level::Error,
        message: "映射保存失败".into(),
    };
    let last = super::Notification {
        category: Category::App,
        level: Level::Error,
        message: "退出时布局保存失败".into(),
    };
    let queue = Mutex::new(super::Queue {
        items: [first.clone()].into(),
        finished: false,
    });
    let mut shown = Vec::new();
    super::consume(&queue, &Condvar::new(), |batch| {
        shown.extend_from_slice(batch);
        if shown.len() == 1 {
            // 第一个弹窗还在显示时，最后一个保存失败并且生产者退出。
            let mut queue = queue.lock().unwrap();
            queue.items.push_back(last.clone());
            queue.finished = true;
        }
    });
    assert_eq!(shown, [first, last]);
}

#[test]
fn category_labels_are_localized_and_nonempty() {
    let _guard = serial_guard();
    for category in [
        Category::Mapping,
        Category::Settings,
        Category::Hidhide,
        Category::Plugin,
        Category::Device,
        Category::App,
    ] {
        assert!(!category.label().is_empty());
    }
}
