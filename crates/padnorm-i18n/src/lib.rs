//! PadNorm 的编译期译文、语言代码与显示格式。

pub mod display;
#[macro_use]
mod language;
mod locales;
#[expect(
    clippy::disallowed_macros,
    reason = "统一文案函数在此生成并检查各语言的格式参数"
)]
pub mod message;

pub use language::Language;
pub use language::language;
pub use language::set_language;
