//! 应用交给前端的显示事件和接收入口。

#[cfg(padnorm_desktop)]
use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::OnceLock;
use std::time::Instant;

use padnorm_message::Language;
use padnorm_message::Text;

use crate::files::catalog::Snapshot;
#[cfg(padnorm_desktop)]
use crate::mapping::gamepad::DeviceUpdate;
#[cfg(padnorm_desktop)]
use crate::plugins::Diagnostic;
#[cfg(padnorm_desktop)]
use crate::plugins::Registry;
#[cfg(padnorm_desktop)]
use crate::plugins::runtime::PluginPhase;
use crate::settings::Settings;

/// 通知来源由核心提供，前端可以按来源选择呈现方式。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Category {
    Mapping,
    Settings,
    Isolation,
    Plugin,
    Device,
    App,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Level {
    Info,
    Warning,
    Error,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Notification {
    pub(crate) category: Category,
    pub(crate) level: Level,
    pub(crate) message: Text,
}

/// 前端接收的状态和消息。文字在消费时按语言渲染。
#[derive(Clone, Debug)]
pub(crate) enum Event {
    #[cfg(padnorm_desktop)]
    Device(DeviceUpdate),
    #[cfg(padnorm_desktop)]
    RememberedDevices(BTreeMap<String, String>),
    #[cfg(padnorm_desktop)]
    PluginPhases(BTreeMap<String, PluginPhase>),
    #[cfg(padnorm_desktop)]
    PluginDiagnostics(Vec<Diagnostic>),
    #[cfg(padnorm_desktop)]
    PluginRegistry(Arc<Registry>),
    Settings(Arc<Settings>),
    Profile {
        id: &'static str,
        revision: u64,
        started: Instant,
        snapshot: Arc<Snapshot>,
    },
    Notification(Notification),
    Diagnostic {
        language: Option<Language>,
        text: Text,
    },
    #[cfg(padnorm_desktop)]
    AppFailure(Text),
}

/// 前端只需提供一个接收显示事件的回调。
#[derive(Clone)]
pub(crate) struct Output(Arc<dyn Fn(Event) + Send + Sync>);

impl Output {
    pub(crate) fn new(receive: impl Fn(Event) + Send + Sync + 'static) -> Self {
        Self(Arc::new(receive))
    }

    pub(crate) fn emit(&self, event: Event) {
        (self.0)(event);
    }

    #[cfg(padnorm_desktop)]
    pub(crate) fn connect(&self) {
        let _ = CURRENT.set(self.clone());
    }
}

static CURRENT: OnceLock<Output> = OnceLock::new();

pub(crate) fn emit(event: Event) {
    if let Some(output) = CURRENT.get() {
        output.emit(event);
        return;
    }
    #[cfg(test)]
    let event = match event {
        Event::Notification(notification) => {
            tests::capture(notification);
            return;
        }
        event => event,
    };
    super::presentation::present_terminal(event);
}

pub(crate) fn error(category: Category, message: impl Into<Text>) {
    emit(Event::Notification(Notification {
        category,
        level: Level::Error,
        message: message.into(),
    }));
}

#[cfg(padnorm_desktop)]
pub(crate) fn warning(category: Category, message: impl Into<Text>) {
    emit(Event::Notification(Notification {
        category,
        level: Level::Warning,
        message: message.into(),
    }));
}

pub(crate) fn diagnostic(text: Text) {
    emit(Event::Diagnostic {
        language: None,
        text,
    });
}

#[cfg(test)]
#[path = "../../tests/src/integrations/output_test.rs"]
mod tests;
#[cfg(test)]
pub(crate) use tests::drain;
#[cfg(test)]
pub(crate) use tests::drain_matching;
#[cfg(test)]
pub(crate) use tests::serial_guard;
