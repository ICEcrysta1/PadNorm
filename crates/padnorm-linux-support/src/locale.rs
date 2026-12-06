//! 系统显示语言。

use std::sync::OnceLock;

pub fn ui_language() -> &'static str {
    static LANGUAGE: OnceLock<&'static str> = OnceLock::new();
    LANGUAGE.get_or_init(|| {
        let locale = ["LC_ALL", "LC_MESSAGES", "LANG"]
            .into_iter()
            .find_map(|key| std::env::var(key).ok().filter(|value| !value.is_empty()));
        let Some(locale) = locale else {
            return "en";
        };
        let locale = locale.to_ascii_lowercase();
        let mut components = locale
            .split(['.', '@'])
            .next()
            .unwrap_or_default()
            .split(['_', '-']);
        match components.next() {
            Some("zh") if components.any(|part| matches!(part, "hant" | "tw" | "hk" | "mo")) => {
                "zh-hant"
            }
            Some("zh") => "zh-hans",
            Some("ja") => "ja",
            Some("ko") => "ko",
            Some("fr") => "fr",
            Some("de") => "de",
            _ => "en",
        }
    })
}
