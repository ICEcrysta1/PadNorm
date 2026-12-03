//! 显示端按指定语言渲染核心消息。

use std::borrow::Cow;
use std::fmt;

use padnorm_message::Text;

use crate::Language;

/// 按当前显示语言渲染。
pub fn render(text: &Text) -> Cow<'_, str> {
    render_in(crate::language(), text)
}

struct Field<'a>(Language, &'a Text);

impl fmt::Display for Field<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&render_in(self.0, self.1))
    }
}

impl fmt::Debug for Field<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        // Debug 参数由调用方取得原始表示，避免重复转义。
        fmt::Display::fmt(self, formatter)
    }
}

macro_rules! declare_renderer {
    (
        {$($plain:ident),+ $(,)?}
        {$($key:ident($($field:ident: $kind:ident),+) => ($($args:tt)+);)+}
    ) => {
        /// 以同一语言渲染消息及其嵌套字段。
        #[expect(clippy::disallowed_macros, reason = "集中渲染结构化消息")]
        pub fn render_in(language: Language, text: &Text) -> Cow<'_, str> {
            match text {
                Text::Raw(value) => Cow::Borrowed(value),
                Text::Localized { entries, default_language } => {
                    let translation = |code: &str| {
                        entries.get(code).map(String::as_str).filter(|value| !value.trim().is_empty())
                    };
                    Cow::Borrowed(translation(language.code()).or_else(|| translation(default_language)).unwrap_or_default())
                }
                Text::Segments(parts) => Cow::Owned(parts.iter().map(|part| render_in(language, part)).collect()),
                Text::KeyboardKey(code) => Cow::Borrowed(crate::display::keyboard_key_in(language, code)),
                Text::Shift(layer) => Cow::Owned(crate::display::shift(*layer).to_string()),
                $(Text::$plain => Cow::Borrowed(i18n!(@language language, $plain)),)+
                $(Text::$key { $($field),+ } => {
                    $(let $field = Field(language, $field);)+
                    Cow::Owned(i18n!(@language language, $key, $($args)+))
                })+
            }
        }
    };
}

padnorm_message::catalog!(declare_renderer);
