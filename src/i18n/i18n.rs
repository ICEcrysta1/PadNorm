//! 编译期文案；静态文字不分配内存，格式化沿用 Rust 的编译期参数检查。

use std::sync::LazyLock;
use std::sync::atomic::AtomicU8;
use std::sync::atomic::Ordering;

use tokio::sync::watch;

// 语言代码同时用于配置、进程通信和插件，表的顺序也是设置页的显示顺序。
macro_rules! languages {
    ($apply:ident ($($input:tt)*)) => {
        $apply! {
            ($($input)*)
            De,     "de",      "Deutsch",  de,      "locales/de.rs";
            En,     "en",      "English",  en,      "locales/en.rs";
            Fr,     "fr",      "Français", fr,      "locales/fr.rs";
            Ja,     "ja",      "日本語",     ja,      "locales/ja.rs";
            Ko,     "ko",      "한국어",     ko,      "locales/ko.rs";
            ZhHans, "zh-hans", "简体中文",   zh_hans, "locales/zh-hans.rs";
            ZhHant, "zh-hant", "繁體中文",   zh_hant, "locales/zh-hant.rs";
        }
    };
}

macro_rules! declare_languages {
    (() $($variant:ident, $code:literal, $label:literal, $locale:ident, $path:literal;)+) => {
        $(#[path = $path] mod $locale;)+

        /// 由统一配置管理的界面语言。
        #[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
        #[repr(u8)]
        pub enum Language {
            $(#[serde(rename = $code)] $variant,)+
        }

        impl Language {
            pub(crate) const ALL: &[Self] = &[$(Self::$variant,)+];

            pub(crate) const fn code(self) -> &'static str {
                match self { $(Self::$variant => $code,)+ }
            }
        }

        impl std::fmt::Display for Language {
            fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str(match self { $(Self::$variant => $label,)+ })
            }
        }
    };
}
languages!(declare_languages());

// 只有语言枚举可写入原子量，读路径按同一张表取值。
static LANGUAGE: AtomicU8 = AtomicU8::new(Language::ZhHans as u8);
static LANGUAGE_UPDATES: LazyLock<watch::Sender<Language>> =
    LazyLock::new(|| watch::channel(language()).0);

pub(crate) fn language() -> Language {
    Language::ALL[usize::from(LANGUAGE.load(Ordering::Relaxed))]
}

pub(crate) fn set_language(language: Language) {
    if LANGUAGE.swap(language as u8, Ordering::Relaxed) != language as u8 {
        LANGUAGE_UPDATES.send_replace(language);
    }
}

pub(crate) fn subscribe() -> watch::Receiver<Language> {
    LANGUAGE_UPDATES.subscribe()
}

macro_rules! render_for_language {
    (($key:ident $args:tt) $($variant:ident, $code:literal, $label:literal, $locale:ident, $path:literal;)+) => {
        match $crate::i18n::language() {
            $($crate::i18n::Language::$variant => i18n!(@render $locale $key $args),)+
        }
    };
}

macro_rules! i18n {
    (@render $locale:ident $key:ident ()) => {
        $crate::i18n::$locale::message!($key)
    };
    (@render $locale:ident $key:ident ($($args:tt)+)) => {
        format!($crate::i18n::$locale::message!($key), $($args)+)
    };
    ($key:ident $(, $($args:tt)+)?) => {
        languages!(render_for_language ($key ($($($args)+)?)))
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
