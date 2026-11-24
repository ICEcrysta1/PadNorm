//! 统一通知管线回归：分类、级别、去重、顺序与取走。

use super::{Category, Level, drain, error, info, push, warning};
use std::sync::{Mutex, MutexGuard};

/// 队列为全局静态；串行化测试，避免并行取走互相的通知。
static SERIAL: Mutex<()> = Mutex::new(());

fn guard() -> MutexGuard<'static, ()> {
    let guard = SERIAL.lock().unwrap_or_else(|error| error.into_inner());
    drain();
    guard
}

#[test]
fn push_categorizes_levels_and_drains_in_order() {
    let _guard = guard();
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
    let _guard = guard();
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
fn category_labels_are_localized_and_nonempty() {
    let _guard = guard();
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
