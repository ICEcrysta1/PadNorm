//! 应用的语言选择与通知显示出口。

#[cfg(padnorm_desktop)]
use std::borrow::Cow;

use padnorm_message::Language;
use padnorm_message::Text;
use padnorm_message::message;

use super::output::Category;
use super::output::Event;
use super::output::Notification;

pub(crate) fn set_language(language: Language) {
    #[cfg(padnorm_desktop)]
    crate::settings::set_language(language);
    padnorm_i18n::set_language(language);
}

#[cfg(padnorm_desktop)]
pub(crate) fn localized_text<'a>(
    text: &'a padnorm_plugin_api::LocalizedText,
    default_language: Option<&str>,
) -> &'a str {
    localized_text_in(text, default_language, padnorm_i18n::language())
}

#[cfg(padnorm_desktop)]
fn localized_text_in<'a>(
    text: &'a padnorm_plugin_api::LocalizedText,
    default_language: Option<&str>,
    language: Language,
) -> &'a str {
    text.get(
        language.code(),
        default_language.unwrap_or(padnorm_plugin_api::DEFAULT_LANGUAGE),
    )
}

#[cfg(padnorm_desktop)]
impl crate::plugins::PluginEntry {
    /// 声明不可读时用目录名展示，不从损坏的 YAML 中猜测字段。
    pub fn name(&self, language: Language) -> Cow<'_, str> {
        if let Some(name) = self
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
        self.directory.file_name().map_or_else(
            || self.directory.to_string_lossy(),
            |name| name.to_string_lossy(),
        )
    }
}

/// 终端接收同一类事件，以文字输出通知和诊断。
pub(crate) fn present_terminal(event: Event) {
    match event {
        Event::Notification(notification) => {
            let line = notice_line(padnorm_i18n::language(), &notification);
            padnorm_platform::notification::diagnostic(line.trim_end_matches('\n'));
        }
        Event::Diagnostic { language, text } => trace(language, &text),
        #[cfg(padnorm_desktop)]
        Event::AppFailure(text) => trace(None, &text),
        _ => {}
    }
}

pub(crate) fn trace(language: Option<Language>, text: &Text) {
    let language = language.unwrap_or_else(padnorm_i18n::language);
    padnorm_platform::notification::diagnostic(padnorm_i18n::render_in(language, text));
}

pub(crate) fn notice_line(language: Language, notification: &Notification) -> String {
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
