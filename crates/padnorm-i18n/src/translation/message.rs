//! 应用通过这些函数取文案，译文和 Rust 格式检查都留在 i18n 内部。

use std::fmt::Debug;
use std::fmt::Display;

macro_rules! render_for_language {
    (($language:expr, $key:ident $args:tt) $($variant:ident, $code:literal, $label:literal, $locale:ident, $path:literal;)+) => {
        match $language {
            $($crate::Language::$variant => i18n!(@render $locale $key $args),)+
        }
    };
}

macro_rules! i18n {
    (@render $locale:ident $key:ident ()) => {
        $crate::locales::$locale::message!($key)
    };
    (@render $locale:ident $key:ident ($($args:tt)+)) => {
        format!($crate::locales::$locale::message!($key), $($args)+)
    };
    (@language $language:expr, $key:ident $(, $($args:tt)+)?) => {
        padnorm_message::languages!(render_for_language ($language, $key ($($($args)+)?)))
    };
    ($key:ident $(, $($args:tt)+)?) => {
        i18n!(@language $crate::language(), $key $(, $($args)+)?)
    };
}

macro_rules! messages {
    ($($(#[$meta:meta])* $key:ident),+ $(,)?) => {
        $($(#[$meta])* pub fn $key() -> &'static str { i18n!($key) })+
    };
}

macro_rules! formatted_messages {
    ($($key:ident($($name:ident: $kind:ident),+) => ($($args:tt)+);)+) => {
        $(pub fn $key($($name: &(impl $kind + ?Sized)),+) -> String {
            i18n!($key, $($args)+)
        })+
    };
}

macro_rules! declare_messages {
    ({$($plain:ident),+ $(,)?} {$($formatted:tt)*}) => {
        messages! { $($plain),+ }
        formatted_messages! { $($formatted)* }
    };
}

padnorm_message::catalog!(declare_messages);
