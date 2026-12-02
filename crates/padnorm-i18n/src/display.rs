//! 与界面组件无关的显示格式。

use std::fmt;

use super::message;

pub const APP_NAME: &str = "PadNorm";
pub const APP_BRAND: &str = "PadNorm / CONTROL";
pub const HERTZ: &str = " Hz";
pub const MICROSECONDS: &str = " µs";
pub const PERCENT_SCALE_LABELS: (&str, &str, &str) = ("0", "100", "100%");

pub fn with_unit(value: impl fmt::Display, unit: &str) -> String {
    format!("{value}{unit}")
}

pub fn version(value: &str) -> String {
    format!("v{value}")
}

pub fn plugin_id(id: &str) -> String {
    format!("ID · {id}")
}

pub fn detail(label: impl fmt::Display, value: impl fmt::Display) -> String {
    format!("{label} · {value}")
}

pub fn status_with_bullet(status: &str) -> String {
    format!("•  {status}")
}

pub fn mapping_time(duration: std::time::Duration) -> String {
    format!(" {:.0}", duration.as_secs_f64() * 1_000_000.0)
}

pub fn control_title(plugin: &str, control: &str) -> String {
    format!("{plugin} / {control}")
}

/// 显示已经过去的秒数。
pub fn elapsed(age: u64) -> String {
    match age {
        0..60 => message::ui_just_now().to_owned(),
        60..3600 => message::ui_minutes_ago(&(age / 60)),
        3600..86400 => message::ui_hours_ago(&(age / 3600)),
        _ => message::ui_days_ago(&(age / 86400)),
    }
}

pub const PERCENT_SIGN: &str = "%";

pub fn percent(value: f64) -> String {
    let number = format!("{value:.2}");
    format!(
        "{}{PERCENT_SIGN}",
        number.trim_end_matches('0').trim_end_matches('.')
    )
}

pub fn sensitivity(value: f64) -> String {
    format!("{value:.2}×")
}

pub fn milliseconds(value: f64) -> String {
    format!("{value} ms")
}

pub fn notification_line(category: &str, message: &str) -> String {
    format!("[{category}] {message}\n")
}

pub fn breadcrumb(parts: &[&str]) -> String {
    parts.join("   /   ")
}

pub fn sort_label(label: &str) -> String {
    format!("· {label}")
}

struct Shift(usize);

impl fmt::Display for Shift {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "Shift{}", self.0)
    }
}

/// 显示映射的切层键。
pub fn shift(layer: usize) -> impl fmt::Display {
    Shift(layer)
}

/// 接收键盘键的标准名称，返回当前语言的键帽标签。
pub fn keyboard_key(code: &str) -> &str {
    keyboard_key_in(crate::language(), code)
}

#[expect(clippy::disallowed_macros, reason = "按键标签复用指定语言的译文")]
pub(crate) fn keyboard_key_in(language: crate::Language, code: &str) -> &str {
    match code {
        "ControlLeft" => i18n!(@language language, key_control_left),
        "ControlRight" => i18n!(@language language, key_control_right),
        "ShiftLeft" => i18n!(@language language, key_shift_left),
        "ShiftRight" => i18n!(@language language, key_shift_right),
        "AltLeft" => i18n!(@language language, key_alt_left),
        "AltRight" => i18n!(@language language, key_alt_right),
        "MetaLeft" => i18n!(@language language, key_meta_left),
        "MetaRight" => i18n!(@language language, key_meta_right),
        "Escape" => "Esc",
        "PrintScreen" => "Print Screen",
        "ScrollLock" => "Scroll Lock",
        "Backquote" => "`",
        "Minus" => "-",
        "Equal" => "=",
        "BracketLeft" => "[",
        "BracketRight" => "]",
        "Backslash" => "\\",
        "CapsLock" => "Caps Lock",
        "Semicolon" => ";",
        "Quote" => "'",
        "Comma" => ",",
        "Period" => ".",
        "Slash" => "/",
        "Space" => i18n!(@language language, key_space),
        "ContextMenu" => i18n!(@language language, key_context_menu),
        "PageUp" => "Page Up",
        "PageDown" => "Page Down",
        "ArrowUp" => "↑",
        "ArrowDown" => "↓",
        "ArrowLeft" => "←",
        "ArrowRight" => "→",
        "NumLock" => "Num Lock",
        "Numpad0" => i18n!(@language language, key_numpad0),
        "Numpad1" => i18n!(@language language, key_numpad1),
        "Numpad2" => i18n!(@language language, key_numpad2),
        "Numpad3" => i18n!(@language language, key_numpad3),
        "Numpad4" => i18n!(@language language, key_numpad4),
        "Numpad5" => i18n!(@language language, key_numpad5),
        "Numpad6" => i18n!(@language language, key_numpad6),
        "Numpad7" => i18n!(@language language, key_numpad7),
        "Numpad8" => i18n!(@language language, key_numpad8),
        "Numpad9" => i18n!(@language language, key_numpad9),
        "NumpadDivide" => i18n!(@language language, key_numpad_divide),
        "NumpadMultiply" => i18n!(@language language, key_numpad_multiply),
        "NumpadSubtract" => i18n!(@language language, key_numpad_subtract),
        "NumpadAdd" => i18n!(@language language, key_numpad_add),
        "NumpadEnter" => i18n!(@language language, key_numpad_enter),
        "NumpadDecimal" => i18n!(@language language, key_numpad_decimal),
        "IntlBackslash" => "ISO \\",
        "VolumeMute" => i18n!(@language language, key_volume_mute),
        "VolumeDown" => i18n!(@language language, key_volume_down),
        "VolumeUp" => i18n!(@language language, key_volume_up),
        "MediaPlayPause" => i18n!(@language language, key_media_play_pause),
        "MediaStop" => i18n!(@language language, key_media_stop),
        "MediaTrackNext" => i18n!(@language language, key_media_track_next),
        "MediaTrackPrevious" => i18n!(@language language, key_media_track_previous),
        _ => code.strip_prefix("Digit").unwrap_or(code),
    }
}
