//! 测试可显式选择自己的事件接收方。

use std::sync::mpsc;

use super::Category;
use super::Event;
use super::Output;

impl Output {
    pub(crate) fn capture() -> (Self, mpsc::Receiver<Event>) {
        let (sender, receiver) = mpsc::channel();
        let output = Self::new(move |event| {
            let _ = sender.send(event);
        });
        (output, receiver)
    }

    pub(crate) fn discard() -> Self {
        Self::new(|_| {})
    }
}

#[test]
fn notification_reaches_only_the_given_output() {
    let (first, first_events) = Output::capture();
    let (second, second_events) = Output::capture();
    first.error(Category::Settings, "配置");
    second.error(Category::Plugin, "插件");
    assert!(matches!(
        first_events.try_recv(),
        Ok(Event::Notification(notice)) if notice.category == Category::Settings
    ));
    assert!(matches!(
        second_events.try_recv(),
        Ok(Event::Notification(notice)) if notice.category == Category::Plugin
    ));
    assert!(first_events.try_recv().is_err());
    assert!(second_events.try_recv().is_err());
}
