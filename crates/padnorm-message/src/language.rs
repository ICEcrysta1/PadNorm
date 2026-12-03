//! 配置和插件进程共用的语言代码。

// 语言代码同时用于配置、进程通信和插件，表的顺序也是设置页的显示顺序。
#[doc(hidden)]
#[macro_export]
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

macro_rules! declare_languages {
    (() $($variant:ident, $code:literal, $label:literal, $locale:ident, $path:literal;)+) => {
        /// 应用支持的语言及其配置代码。
        #[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
        #[repr(u8)]
        pub enum Language {
            $(#[serde(rename = $code)] $variant,)+
        }

        impl Language {
            pub const ALL: &[Self] = &[$(Self::$variant,)+];

            pub const fn code(self) -> &'static str {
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
