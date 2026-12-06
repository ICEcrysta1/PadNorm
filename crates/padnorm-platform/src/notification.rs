//! 统一通知投递和内部诊断入口。

#[cfg(padnorm_desktop)]
pub use crate::backend::notification::Level;
#[cfg(padnorm_desktop)]
pub use crate::backend::notification::show;

/// 序关系供应用按批次选取最高严重度。
#[cfg(not(padnorm_desktop))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    Info,
    Warning,
    Error,
}

#[cfg(not(padnorm_desktop))]
pub fn show(text: &str, title: &str, _: Level) {
    diagnostic(format_args!("{title}\n{text}"));
}

/// 子进程和退出清理的诊断直接写入 stderr。
#[expect(clippy::disallowed_macros, reason = "运行时内部诊断的统一 stderr 入口")]
pub fn diagnostic(message: impl std::fmt::Display) {
    eprintln!("{message}");
}
