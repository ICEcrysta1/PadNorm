//! 启动桌面会话，将显示事件分发至窗口、终端与原生通知。

use std::hash::Hash;
use std::hash::Hasher;
use std::io;
use std::process::ExitCode;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::PoisonError;

use padnorm_core::app;
use padnorm_core::integrations::errors::to_text;
use padnorm_core::integrations::output::Event;
use padnorm_core::integrations::output::Output;
use padnorm_message::Language;
use padnorm_message::Text;
use padnorm_platform::process;
use tokio::sync::mpsc;

use super::configuration::GuiSettings;
use crate::ui::messages;
use crate::ui::messages::Messages;
use crate::ui::window;

pub fn launch() -> ExitCode {
    padnorm_i18n::set_language(padnorm_core::settings::system_language());
    let display = Display::new();
    let output = &display.output;
    match app::run_internal(output) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => match launch_desktop(display) {
            Ok(status) => status,
            Err(error) => {
                let text = to_text(&error);
                messages::show_failure(&text);
                trace(None, &text);
                ExitCode::FAILURE
            }
        },
        Err(error) => {
            output.emit(Event::Diagnostic {
                language: None,
                text: to_text(&error),
            });
            ExitCode::FAILURE
        }
    }
}

fn launch_desktop(display: Display) -> io::Result<ExitCode> {
    process::prepare_desktop()?;
    if std::env::var_os("ICED_BACKEND").is_none_or(|backend| backend.is_empty())
        && tokio::runtime::Builder::new_current_thread()
            .build()?
            .block_on(iced_controls::render::prefer_software_renderer(
                padnorm_platform::window::avoid_adapter,
            ))
    {
        return process::relaunch_with_env("ICED_BACKEND", "tiny-skia");
    }

    let output = &display.output;
    display.messages.with_consumer(|| {
        let settings = padnorm_core::settings::Settings::load()?;
        padnorm_i18n::set_language(settings.language);
        let directory = padnorm_core::files::directory()?;
        app::run(output, &settings, |session| {
            let gui = GuiSettings::load_at(&GuiSettings::path_in(&directory))
                .map_err(|error| to_text(&error));
            window::run(display.screen, session, directory, gui, output)
        })
    })?;
    Ok(ExitCode::SUCCESS)
}

fn trace(language: Option<Language>, text: &Text) {
    let language = language.unwrap_or_else(padnorm_i18n::language);
    padnorm_platform::notification::diagnostic(padnorm_i18n::render_in(language, text));
}

/// 已路由到窗口的事件，与原生弹窗和日志共享同一个前端接入。
#[derive(Clone)]
pub(in crate::ui) struct Screen(Arc<Mutex<mpsc::UnboundedReceiver<Event>>>);

impl Screen {
    pub(in crate::ui) fn drain(&self) -> Vec<Event> {
        let mut receiver = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        std::iter::from_fn(|| receiver.try_recv().ok()).collect()
    }
}

impl Hash for Screen {
    fn hash<H: Hasher>(&self, state: &mut H) {
        Arc::as_ptr(&self.0).hash(state);
    }
}

pub(in crate::ui) struct Display {
    pub(in crate::ui) output: Output,
    pub(in crate::ui) screen: Screen,
    messages: Arc<Messages>,
}

impl Display {
    #[expect(clippy::disallowed_methods, reason = "显示事件统一在此送入窗口")]
    pub(in crate::ui) fn new() -> Self {
        let (sender, receiver) = mpsc::unbounded_channel();
        let messages: Arc<Messages> = Arc::default();
        let queue = messages.clone();
        let output = Output::new(move |event| match event {
            Event::Notification(notification) => queue.push(notification),
            Event::Diagnostic { language, text } => trace(language, &text),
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
}
