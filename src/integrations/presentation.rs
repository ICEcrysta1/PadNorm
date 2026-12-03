//! 为前端提供通知文案键和插件声明中的多语言字段。

#[cfg(padnorm_desktop)]
use std::borrow::Cow;

#[cfg(padnorm_desktop)]
use padnorm_message::Language;
use padnorm_message::Text;
use padnorm_message::message;

use super::output::Category;

#[cfg(padnorm_desktop)]
pub(crate) fn localized_text_in<'a>(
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

pub fn category_label(category: Category) -> Text {
    match category {
        Category::Mapping => message::message_mapping(),
        Category::Settings => message::message_settings(),
        Category::Isolation => message::message_isolation(),
        Category::Plugin => message::message_plugin(),
        Category::Device => message::message_device(),
        Category::App => message::message_app(),
    }
}
