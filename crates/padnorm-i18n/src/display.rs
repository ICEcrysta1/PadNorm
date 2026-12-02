//! 与界面组件无关的显示格式。

use std::fmt;

use super::message;

pub fn context(label: impl fmt::Display, message: impl fmt::Display) -> String {
    message::message_context(&label, &message)
}

#[derive(Debug)]
struct FileError(std::path::PathBuf, std::io::Error);

impl fmt::Display for FileError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&context(self.0.display(), &self.1))
    }
}

impl std::error::Error for FileError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.1)
    }
}

pub fn error_at(path: &std::path::Path, error: std::io::Error) -> std::io::Error {
    std::io::Error::new(error.kind(), FileError(path.to_owned(), error))
}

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

pub fn percent(value: f64) -> String {
    let number = format!("{value:.2}");
    format!("{}%", number.trim_end_matches('0').trim_end_matches('.'))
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
    match code {
        "ControlLeft" => message::key_control_left(),
        "ControlRight" => message::key_control_right(),
        "ShiftLeft" => message::key_shift_left(),
        "ShiftRight" => message::key_shift_right(),
        "AltLeft" => message::key_alt_left(),
        "AltRight" => message::key_alt_right(),
        "MetaLeft" => message::key_meta_left(),
        "MetaRight" => message::key_meta_right(),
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
        "Space" => message::key_space(),
        "ContextMenu" => message::key_context_menu(),
        "PageUp" => "Page Up",
        "PageDown" => "Page Down",
        "ArrowUp" => "↑",
        "ArrowDown" => "↓",
        "ArrowLeft" => "←",
        "ArrowRight" => "→",
        "NumLock" => "Num Lock",
        "Numpad0" => message::key_numpad0(),
        "Numpad1" => message::key_numpad1(),
        "Numpad2" => message::key_numpad2(),
        "Numpad3" => message::key_numpad3(),
        "Numpad4" => message::key_numpad4(),
        "Numpad5" => message::key_numpad5(),
        "Numpad6" => message::key_numpad6(),
        "Numpad7" => message::key_numpad7(),
        "Numpad8" => message::key_numpad8(),
        "Numpad9" => message::key_numpad9(),
        "NumpadDivide" => message::key_numpad_divide(),
        "NumpadMultiply" => message::key_numpad_multiply(),
        "NumpadSubtract" => message::key_numpad_subtract(),
        "NumpadAdd" => message::key_numpad_add(),
        "NumpadEnter" => message::key_numpad_enter(),
        "NumpadDecimal" => message::key_numpad_decimal(),
        "IntlBackslash" => "ISO \\",
        "VolumeMute" => message::key_volume_mute(),
        "VolumeDown" => message::key_volume_down(),
        "VolumeUp" => message::key_volume_up(),
        "MediaPlayPause" => message::key_media_play_pause(),
        "MediaStop" => message::key_media_stop(),
        "MediaTrackNext" => message::key_media_track_next(),
        "MediaTrackPrevious" => message::key_media_track_previous(),
        _ => code.strip_prefix("Digit").unwrap_or(code),
    }
}
