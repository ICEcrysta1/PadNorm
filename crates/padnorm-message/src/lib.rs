//! 核心与显示出口共用的语言代码、消息标识和参数。

mod catalog;
mod language;
mod text;

pub use language::Language;
pub use text::Text;
pub use text::ToText;
pub use text::message;
