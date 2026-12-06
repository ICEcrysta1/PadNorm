//! Linux 原生消息对话框，无法显示时写入标准错误。

use std::process::Command;
use std::process::Stdio;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    Info,
    Warning,
    Error,
}

/// 同步显示消息，直到用户关闭对话框。
#[expect(clippy::disallowed_macros, reason = "Linux 消息对话框的 stderr 回退")]
pub fn show(text: &str, title: &str, level: Level) {
    let kind = match level {
        Level::Info => "--info",
        Level::Warning => "--warning",
        Level::Error => "--error",
    };
    let status = Command::new("zenity")
        .args([kind, "--no-markup"])
        .arg(format!("--title={title}"))
        .arg(format!("--text={text}"))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::inherit())
        .status();
    match status {
        Ok(status) if status.success() => {}
        Ok(status) => eprintln!("{title}\n{text}\nzenity: {status}"),
        Err(error) => eprintln!("{title}\n{text}\nzenity: {error}"),
    }
}
