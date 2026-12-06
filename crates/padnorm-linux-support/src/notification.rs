//! Linux 桌面通知，桌面服务不可用时写入标准错误。

use std::process::Command;
use std::process::Stdio;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    Info,
    Warning,
    Error,
}

#[expect(clippy::disallowed_macros, reason = "Linux 桌面通知的 stderr 回退")]
pub fn show(text: &str, title: &str, level: Level) {
    let urgency = match level {
        Level::Info => "--urgency=low",
        Level::Warning => "--urgency=normal",
        Level::Error => "--urgency=critical",
    };
    let text_for_display = text
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    let status = Command::new("notify-send")
        .args([
            "--app-name=PadNorm",
            urgency,
            "--",
            title,
            &text_for_display,
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    if !status.is_ok_and(|status| status.success()) {
        eprintln!("{title}\n{text}");
    }
}
