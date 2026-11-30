//! 系统显示语言。

use windows_sys::Win32::Globalization::GetUserDefaultUILanguage;

/// 将用户的显示语言映射为可用于界面语言匹配的代码。
pub fn ui_language() -> &'static str {
    language_code(unsafe { GetUserDefaultUILanguage() })
}

fn language_code(language: u16) -> &'static str {
    match language {
        // 台湾、香港、澳门及繁体中文中性语言标识。
        0x0404 | 0x0c04 | 0x1404 | 0x7c04 => "zh-hant",
        // LANGID 低 10 位为主语言，其余中文区域使用简体。
        language if language & 0x03ff == 0x0004 => "zh-hans",
        language if language & 0x03ff == 0x0011 => "ja",
        language if language & 0x03ff == 0x0012 => "ko",
        language if language & 0x03ff == 0x000c => "fr",
        language if language & 0x03ff == 0x0007 => "de",
        _ => "en",
    }
}

#[cfg(test)]
#[path = "../tests/src/locale_test.rs"]
mod tests;
