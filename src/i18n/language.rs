//! 语言登记表、当前语言及切换通知。

use std::sync::LazyLock;
use std::sync::atomic::AtomicU8;
use std::sync::atomic::Ordering;

use tokio::sync::watch;

// 语言代码同时用于配置、进程通信和插件，表的顺序也是设置页的显示顺序。
macro_rules! languages {
    ($apply:ident ($($input:tt)*)) => {
        $apply! {
            ($($input)*)
            De,     "de",      "Deutsch",  de,      "de.rs";
            En,     "en",      "English",  en,      "en.rs";
            Fr,     "fr",      "Français", fr,      "fr.rs";
            Ja,     "ja",      "日本語",     ja,      "ja.rs";
            Ko,     "ko",      "한국어",     ko,      "ko.rs";
            ZhHans, "zh-hans", "简体中文",   zh_hans, "zh-hans.rs";
            ZhHant, "zh-hant", "繁體中文",   zh_hant, "zh-hant.rs";
        }
    };
}

macro_rules! declare_locale_modules {
    (() $($variant:ident, $code:literal, $label:literal, $locale:ident, $path:literal;)+) => {
        $(#[path = $path] pub(super) mod $locale;)+
    };
}

macro_rules! declare_languages {
    (() $($variant:ident, $code:literal, $label:literal, $locale:ident, $path:literal;)+) => {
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
