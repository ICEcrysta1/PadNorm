//! PadNorm 的编译期译文、语言代码与显示格式。

#[macro_use]
mod language;
mod locales;
#[expect(
    clippy::disallowed_macros,
    reason = "统一文案函数在此生成并检查各语言的格式参数"
)]
#[macro_use]
pub mod message;
pub mod display;
mod render;

pub use language::language;
pub use language::set_language;
pub use padnorm_message::Language;
pub use render::render;
pub use render::render_in;
