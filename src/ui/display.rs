//! 将统一显示事件接入窗口和原生通知。

use std::hash::Hash;
use std::hash::Hasher;
use std::process::ExitCode;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::PoisonError;

use padnorm_message::Language;
use padnorm_message::Text;
use tokio::sync::mpsc;

use super::messages;
use super::messages::Messages;
use crate::app;
use crate::integrations::errors::to_text;
use crate::integrations::output::Event;
use crate::integrations::output::Notification;
use crate::integrations::output::Output;
use crate::integrations::presentation::category_label;
use crate::integrations::presentation::localized_text_in;

pub fn launch() -> ExitCode {
    padnorm_i18n::set_language(crate::settings::system_language());
    let display = Display::new();
    let output = &display.output;
    // 内部任务也会发布诊断，因此在分派任务之前接好显示出口。
    if !output.connect() {
        return ExitCode::FAILURE;
    }
    match app::run_internal(output) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => {
            match display.with_notifications(|screen| {
                let settings = crate::settings::Settings::load()?;
                padnorm_i18n::set_language(settings.language);
                app::run(output, &settings, |session| {
                    super::window::run(screen, session)
                })
            }) {
                Ok(()) => ExitCode::SUCCESS,
                Err(error) => {
                    output.emit(Event::AppFailure(to_text(&error)));
                    ExitCode::FAILURE
                }
            }
        }
        Err(error) => {
            output.emit(Event::Diagnostic {
                language: None,
                text: to_text(&error),
            });
            ExitCode::FAILURE
        }
    }
}

pub(in crate::ui) fn set_language(language: Language) {
    crate::settings::set_language(language);
    padnorm_i18n::set_language(language);
}

pub(in crate::ui) fn localized_text<'a>(
    text: &'a padnorm_plugin_api::LocalizedText,
    default_language: Option<&str>,
) -> &'a str {
    localized_text_in(text, default_language, padnorm_i18n::language())
}

pub(in crate::ui) fn notice_line(language: Language, notification: &Notification) -> String {
    let category = category_label(notification.category);
    let label = padnorm_i18n::render_in(language, &category);
    let message = padnorm_i18n::render_in(language, &notification.message);
    padnorm_i18n::display::notification_line(&label, &message)
}

fn trace(language: Option<Language>, text: &Text) {
    let language = language.unwrap_or_else(padnorm_i18n::language);
    padnorm_platform::notification::diagnostic(padnorm_i18n::render_in(language, text));
}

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
            Event::Diagnostic { language, text } => trace(language, &text),
            Event::AppFailure(text) => {
                messages::show_failure(&text);
                trace(None, &text);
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
