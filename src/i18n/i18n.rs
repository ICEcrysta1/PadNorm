//! 编译期文案；静态文字不分配内存，格式化沿用 Rust 的编译期参数检查。

use std::sync::LazyLock;
use std::sync::atomic::AtomicU8;
use std::sync::atomic::Ordering;

use tokio::sync::watch;

use crate::settings::Language;

#[path = "locales/de.rs"]
mod de;
#[path = "locales/en.rs"]
mod en;
#[path = "locales/fr.rs"]
mod fr;
#[path = "locales/ja.rs"]
mod ja;
#[path = "locales/ko.rs"]
mod ko;
#[path = "locales/zh-hans.rs"]
mod zh_hans;
#[path = "locales/zh-hant.rs"]
mod zh_hant;

// 由统一配置路径应用语言；显示时只读原子值，插件通过通知接收变化。
static LANGUAGE: AtomicU8 = AtomicU8::new(0);
static LANGUAGE_UPDATES: LazyLock<watch::Sender<Language>> =
    LazyLock::new(|| watch::channel(language()).0);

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

pub(crate) fn set_language(language: Language) {
    if LANGUAGE.swap(language as u8, Ordering::Relaxed) != language as u8 {
        LANGUAGE_UPDATES.send_replace(language);
    }
}

pub(crate) fn subscribe() -> watch::Receiver<Language> {
    LANGUAGE_UPDATES.subscribe()
}

macro_rules! i18n {
    (@render $locale:ident, $key:ident) => {
        $crate::i18n::$locale::message!($key)
    };
    (@render $locale:ident, $key:ident, $($args:tt)*) => {
        format!($crate::i18n::$locale::message!($key), $($args)*)
    };
    ($key:ident $(, $($args:tt)*)?) => {
        match $crate::i18n::language() {
            $crate::settings::Language::ZhHans => i18n!(@render zh_hans, $key $(, $($args)*)?),
            $crate::settings::Language::ZhHant => i18n!(@render zh_hant, $key $(, $($args)*)?),
            $crate::settings::Language::En => i18n!(@render en, $key $(, $($args)*)?),
            $crate::settings::Language::Ja => i18n!(@render ja, $key $(, $($args)*)?),
            $crate::settings::Language::Ko => i18n!(@render ko, $key $(, $($args)*)?),
            $crate::settings::Language::Fr => i18n!(@render fr, $key $(, $($args)*)?),
            $crate::settings::Language::De => i18n!(@render de, $key $(, $($args)*)?),
        }
    };
}

pub(crate) mod display;
#[cfg_attr(not(windows), allow(dead_code))]
#[expect(
    clippy::disallowed_macros,
    reason = "统一文案函数在此生成并检查各语言的格式参数"
)]
pub(crate) mod message;
#[expect(
    clippy::disallowed_macros,
    reason = "与独立构建脚本共用路径错误文案的展开位置"
)]
mod path_error;

#[cfg(windows)]
pub(crate) use display::APP_BRAND;
#[cfg(windows)]
pub(crate) use display::APP_NAME;
#[cfg(windows)]
pub(crate) use display::APP_VERSION;
#[cfg(windows)]
pub(crate) use display::button_label;
pub(crate) use display::localized_text;
#[cfg(windows)]
pub(crate) use display::milliseconds;
#[cfg(windows)]
pub(crate) use display::percent;
#[cfg(windows)]
pub(crate) use display::sensitivity;
