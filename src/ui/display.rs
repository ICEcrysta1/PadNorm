//! 将统一显示事件接入窗口和原生通知。

use std::hash::Hash;
use std::hash::Hasher;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::PoisonError;

use tokio::sync::mpsc;

use super::messages;
use super::messages::Messages;
use crate::integrations::output::Event;
use crate::integrations::output::Output;
use crate::integrations::presentation;

/// 已路由到窗口的事件，与原生弹窗和日志共享同一个前端接入。
#[derive(Clone)]
pub(crate) struct Screen(Arc<Mutex<mpsc::UnboundedReceiver<Event>>>);

impl Screen {
    pub(super) fn drain(&self) -> Vec<Event> {
        let mut receiver = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        std::iter::from_fn(|| receiver.try_recv().ok()).collect()
    }
}

impl Hash for Screen {
    fn hash<H: Hasher>(&self, state: &mut H) {
        Arc::as_ptr(&self.0).hash(state);
    }
}

pub(crate) struct Display {
    pub(crate) output: Output,
    screen: Screen,
    messages: Arc<Messages>,
}

impl Display {
    #[expect(clippy::disallowed_methods, reason = "显示事件统一在此送入窗口")]
    pub(crate) fn new() -> Self {
        let (sender, receiver) = mpsc::unbounded_channel();
        let messages: Arc<Messages> = Arc::default();
        let queue = messages.clone();
        let output = Output::new(move |event| match event {
            Event::Notification(notification) => queue.push(notification),
            Event::Diagnostic { language, text } => presentation::trace(language, &text),
            Event::AppFailure(text) => {
                messages::show_failure(&text);
                presentation::trace(None, &text);
            }
            event => {
                let _ = sender.send(event);
            }
        });
        Self {
            output,
            screen: Screen(Arc::new(Mutex::new(receiver))),
            messages,
        }
    }

    pub(crate) fn with_notifications<T>(&self, run: impl FnOnce(Screen) -> T) -> T {
        self.messages.with_consumer(|| run(self.screen.clone()))
    }

    #[cfg(test)]
    pub(super) fn screen(&self) -> Screen {
        self.screen.clone()
    }
}
