//! Iced 的受控控件与交互组件。调用方持有业务值、消息和样式。

mod buttons;
mod fields;
pub mod graphics;
pub mod interaction;
pub mod layout;
pub mod markdown;
mod overlays;
pub mod render;
pub mod runtime;
pub mod style;
pub mod text;

pub use buttons::button;
pub use buttons::segmented;
pub use buttons::toggle;
pub use fields::curve;
pub use fields::input;
pub use fields::slider;
pub use interaction::reorder;
pub use overlays::popup;
pub use overlays::select;

pub type Element<'a, Message> = iced::Element<'a, Message, iced::Theme, render::Renderer>;

#[cfg(test)]
#[path = "../tests/src/lib_test.rs"]
mod tests;
