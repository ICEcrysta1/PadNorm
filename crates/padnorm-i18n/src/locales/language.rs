//! 当前显示语言。

use std::sync::atomic::AtomicU8;
use std::sync::atomic::Ordering;

use padnorm_message::Language;

macro_rules! declare_locale_modules {
    (() $($variant:ident, $code:literal, $label:literal, $locale:ident, $path:literal;)+) => {
        $(#[path = $path] pub(super) mod $locale;)+
    };
}

static LANGUAGE: AtomicU8 = AtomicU8::new(Language::ZhHans as u8);

/// 返回当前译文使用的语言。
pub fn language() -> Language {
    Language::ALL[usize::from(LANGUAGE.load(Ordering::Relaxed))]
}

/// 设置当前显示语言。
pub fn set_language(language: Language) {
    LANGUAGE.store(language as u8, Ordering::Relaxed);
}
