//! 启动桌面会话，将显示事件分发至窗口、终端与原生通知。

use std::borrow::Cow;
use std::hash::Hash;
use std::hash::Hasher;
use std::io;
use std::process::ExitCode;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::PoisonError;
use std::time::SystemTime;
use std::time::UNIX_EPOCH;

use padnorm_core::app;
use padnorm_core::integrations::errors::to_text;
use padnorm_core::integrations::output::Category;
use padnorm_core::integrations::output::Event;
use padnorm_core::integrations::output::Notification;
use padnorm_core::integrations::output::Output;
use padnorm_core::plugins::PluginEntry;
use padnorm_message::Language;
use padnorm_message::Text;
use padnorm_message::message;
use padnorm_platform::process;
use padnorm_plugin_api::LocalizedText;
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

pub(in crate::ui) fn localized_text<'a>(
    text: &'a LocalizedText,
    default_language: Option<&str>,
) -> &'a str {
    localized_text_in(text, default_language, padnorm_i18n::language())
}

fn localized_text_in<'a>(
    text: &'a LocalizedText,
    default_language: Option<&str>,
    language: Language,
) -> &'a str {
    text.get(
        language.code(),
        default_language.unwrap_or(padnorm_plugin_api::DEFAULT_LANGUAGE),
    )
}

/// 声明不可读时用目录名展示。
pub(in crate::ui) fn plugin_name(entry: &PluginEntry, language: Language) -> Cow<'_, str> {
    if let Some(name) = entry
        .manifest
        .as_ref()
        .map(|manifest| {
            localized_text_in(
                &manifest.name,
                manifest.default_language.as_deref(),
                language,
            )
        })
        .filter(|name| !name.is_empty())
    {
        return Cow::Borrowed(name);
    }
    entry.directory.file_name().map_or_else(
        || entry.directory.to_string_lossy(),
        |name| name.to_string_lossy(),
    )
}

/// 距上次抓取的显示时长，系统时间回拨时按零处理。
pub(in crate::ui) fn elapsed_since(timestamp: u64) -> String {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    padnorm_i18n::display::elapsed(now.saturating_sub(timestamp))
}

pub(in crate::ui) fn notice_line(language: Language, notification: &Notification) -> String {
    let category = match notification.category {
        Category::Mapping => message::message_mapping(),
        Category::Settings => message::message_settings(),
        Category::Isolation => message::message_isolation(),
        Category::Plugin => message::message_plugin(),
        Category::Device => message::message_device(),
        Category::App => message::message_app(),
    };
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
