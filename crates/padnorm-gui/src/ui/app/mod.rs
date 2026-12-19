//! 桌面会话、显示出口与共享服务。

mod animation;
pub(super) mod configuration;
pub(super) mod dialog;
mod display;
pub(super) mod task;
pub(super) mod theme;

pub(super) use animation::background_subscription;
pub(super) use animation::svg_animation_status;
#[cfg(test)]
pub(super) use display::Display;
pub(super) use display::Screen;
pub(super) use display::elapsed_since;
pub use display::launch;
pub(super) use display::localized_text;
pub(super) use display::notice_line;
pub(super) use display::plugin_name;
