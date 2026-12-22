//! Iced 的受控控件与交互组件。调用方持有业务值、消息和样式。

mod buttons;
mod components;
mod fields;
pub mod graphics;
pub mod interaction;
mod overlays;
pub mod render;
mod support;

pub use buttons::button;
pub use buttons::segmented;
pub use buttons::toggle;
pub use components::layout;
pub use components::markdown;
pub use components::text;
pub use fields::curve;
pub use fields::input;
pub use fields::slider;
pub use interaction::reorder;
pub use overlays::popup;
pub use overlays::select;
pub use support::runtime;
pub use support::style;

pub type Element<'a, Message> = iced::Element<'a, Message, iced::Theme, render::Renderer>;

#[cfg(test)]
#[path = "../tests/src/lib_test.rs"]
mod tests;
