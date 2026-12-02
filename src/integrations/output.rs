//! 应用交给前端的显示事件和接收入口。

#[cfg(padnorm_desktop)]
use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::OnceLock;
use std::time::Instant;

use padnorm_message::Language;
use padnorm_message::Text;

pub use crate::files::catalog::Snapshot;
#[cfg(padnorm_desktop)]
pub use crate::mapping::gamepad::device::Battery;
#[cfg(padnorm_desktop)]
pub use crate::mapping::gamepad::device::DeviceStatus;
#[cfg(padnorm_desktop)]
pub use crate::mapping::gamepad::device::DeviceUpdate;
#[cfg(padnorm_desktop)]
pub use crate::mapping::gamepad::device::Metrics;
#[cfg(padnorm_desktop)]
pub use crate::mapping::gamepad::device::Phase;
pub use crate::mapping::gamepad::device::models::DeviceDefinition;
pub use crate::mapping::gamepad::device::models::DeviceKind;
pub use crate::mapping::gamepad::device::models::InputCapabilities;
#[cfg(padnorm_desktop)]
pub use crate::mapping::gamepad::discovery::Connection;
#[cfg(padnorm_desktop)]
pub use crate::mapping::gamepad::discovery::DeviceInfo;
#[cfg(padnorm_desktop)]
pub use crate::plugins::Diagnostic;
#[cfg(padnorm_desktop)]
pub use crate::plugins::Registry;
#[cfg(padnorm_desktop)]
pub use crate::plugins::runtime::PluginPhase;
use crate::settings::Settings;
pub use crate::settings::profile::Profile;

/// 通知来源由核心提供，前端可以按来源选择呈现方式。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Category {
    Mapping,
    Settings,
    Isolation,
    Plugin,
    Device,
    App,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    Info,
    Warning,
    Error,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notification {
    pub category: Category,
    pub level: Level,
    pub message: Text,
}

/// 前端接收的状态和消息。文字在消费时按语言渲染。
#[derive(Clone, Debug)]
pub enum Event {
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
///
/// ```
/// use padnorm::integrations::output::Category;
/// use padnorm::integrations::output::Event;
/// use padnorm::integrations::output::Level;
/// use padnorm::integrations::output::Notification;
/// use padnorm::integrations::output::Output;
///
/// let (sender, receiver) = std::sync::mpsc::channel();
/// let output = Output::new(move |event| sender.send(event).unwrap());
/// output.emit(Event::Notification(Notification {
///     category: Category::App,
///     level: Level::Warning,
///     message: "example".into(),
/// }));
/// let Event::Notification(notification) = receiver.recv().unwrap() else {
///     panic!("expected a notification");
/// };
/// assert_eq!(notification.level, Level::Warning);
/// ```
#[derive(Clone)]
pub struct Output(Arc<dyn Fn(Event) + Send + Sync>);

impl Output {
    pub fn new(receive: impl Fn(Event) + Send + Sync + 'static) -> Self {
        Self(Arc::new(receive))
    }

    pub fn emit(&self, event: Event) {
        (self.0)(event);
    }

    /// 注册进程内共享的出口。已有接收方时返回 `false`。
    pub fn connect(&self) -> bool {
        CURRENT.set(self.clone()).is_ok()
    }
}

static CURRENT: OnceLock<Output> = OnceLock::new();

pub(crate) fn emit(event: Event) {
    let output = CURRENT.get();
    #[cfg(test)]
    if output.is_none()
        && let Event::Notification(notification) = event
    {
        tests::capture(notification);
        return;
    }
    if let Some(output) = output {
        output.emit(event);
    }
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
