//! 编译期文案；静态文字不分配内存，格式化沿用 Rust 的编译期参数检查。

use std::sync::atomic::{AtomicU8, Ordering};

use crate::settings::Language;

#[path = "locales/de.rs"]
pub(crate) mod de;
#[path = "locales/en.rs"]
pub(crate) mod en;
#[path = "locales/fr.rs"]
pub(crate) mod fr;
#[path = "locales/ja.rs"]
pub(crate) mod ja;
#[path = "locales/ko.rs"]
pub(crate) mod ko;
#[path = "locales/zh-hans.rs"]
pub(crate) mod zh_hans;
#[path = "locales/zh-hant.rs"]
pub(crate) mod zh_hant;

// 启动时由 app 传入统一 Settings 中的语言；本模块不读取、保存或监听配置。
static LANGUAGE: AtomicU8 = AtomicU8::new(0);

pub(crate) fn language() -> Language {
    match LANGUAGE.load(Ordering::Relaxed) {
        0 => Language::ZhHans,
        1 => Language::ZhHant,
        3 => Language::Ja,
        4 => Language::Ko,
        5 => Language::Fr,
        6 => Language::De,
        _ => Language::En,
    }
}

pub(crate) fn initialize(language: Language) {
    LANGUAGE.store(language as u8, Ordering::Relaxed);
}

macro_rules! i18n {
    ($key:ident) => {
        match $crate::i18n::language() {
            $crate::settings::Language::ZhHans => $crate::i18n::zh_hans::message!($key),
            $crate::settings::Language::ZhHant => $crate::i18n::zh_hant::message!($key),
            $crate::settings::Language::En => $crate::i18n::en::message!($key),
            $crate::settings::Language::Ja => $crate::i18n::ja::message!($key),
            $crate::settings::Language::Ko => $crate::i18n::ko::message!($key),
            $crate::settings::Language::Fr => $crate::i18n::fr::message!($key),
            $crate::settings::Language::De => $crate::i18n::de::message!($key),
        }
    };
    ($key:ident, $($args:tt)*) => {
        match $crate::i18n::language() {
            $crate::settings::Language::ZhHans => format!($crate::i18n::zh_hans::message!($key), $($args)*),
            $crate::settings::Language::ZhHant => format!($crate::i18n::zh_hant::message!($key), $($args)*),
            $crate::settings::Language::En => format!($crate::i18n::en::message!($key), $($args)*),
            $crate::settings::Language::Ja => format!($crate::i18n::ja::message!($key), $($args)*),
            $crate::settings::Language::Ko => format!($crate::i18n::ko::message!($key), $($args)*),
            $crate::settings::Language::Fr => format!($crate::i18n::fr::message!($key), $($args)*),
            $crate::settings::Language::De => format!($crate::i18n::de::message!($key), $($args)*),
        }
    };
}
