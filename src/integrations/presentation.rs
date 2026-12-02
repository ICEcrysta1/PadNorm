//! 应用的语言选择与通知显示出口。

#[cfg(padnorm_desktop)]
use std::borrow::Cow;

use padnorm_message::Language;
use padnorm_message::Text;
#[cfg(not(test))]
use padnorm_message::message;

#[cfg(not(test))]
use crate::messages::Category;
use crate::messages::Notification;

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

pub(crate) fn trace(text: &Text) {
    padnorm_platform::notification::diagnostic(padnorm_i18n::render(text));
}

#[cfg(not(test))]
fn category_label(category: Category) -> Text {
    match category {
        Category::Mapping => message::message_mapping(),
        Category::Settings => message::message_settings(),
        Category::Isolation => message::message_isolation(),
        Category::Plugin => message::message_plugin(),
        Category::Device => message::message_device(),
        Category::App => message::message_app(),
    }
}

#[cfg(not(test))]
pub(crate) fn display_notifications(batch: &[Notification]) {
    let level = batch
        .iter()
        .map(|item| item.level)
        .max()
        .unwrap_or(crate::messages::Level::Info);
    let language = padnorm_i18n::language();
    let mut body = String::new();
    for item in batch {
        let category = category_label(item.category);
        let label = padnorm_i18n::render_in(language, &category);
        let message = padnorm_i18n::render_in(language, &item.message);
        body.push_str(&padnorm_i18n::display::notification_line(&label, &message));
    }
    let title = message::message_title();
    padnorm_platform::notification::show(
        body.trim_end(),
        &padnorm_i18n::render_in(language, &title),
        level,
    );
}

#[cfg(test)]
pub(crate) fn display_notifications(_: &[Notification]) {}
