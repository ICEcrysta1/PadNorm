//! 界面语言与各语种译文。

#[macro_use]
mod language;

padnorm_message::languages!(declare_locale_modules());

pub use language::language;
pub use language::set_language;
