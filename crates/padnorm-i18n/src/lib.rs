//! PadNorm 的编译期译文、语言代码与显示格式。

mod locales;
mod translation;

pub use locales::language;
pub use locales::set_language;
pub use padnorm_message::Language;
pub use translation::display;
pub use translation::message;
pub use translation::render::render;
pub use translation::render::render_in;
