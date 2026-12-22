//! 键鼠、系统按键与手柄素材入口。

mod gamepad;
mod mapping;
#[path = "Nintendo Switch 2/mod.rs"]
mod nintendo_switch;
#[path = "PlayStation Series/mod.rs"]
mod playstation;
#[path = "Steam Controller/mod.rs"]
mod steam;
#[path = "Xbox Series/mod.rs"]
mod xbox;

pub(crate) use gamepad::icons::GamepadVisuals;
pub(crate) use gamepad::icons::button_icon;
pub(crate) use gamepad::icons::recolor_icon;
pub(crate) use gamepad::icons::visuals;
pub(crate) use gamepad::labels::button_label;
pub(crate) use gamepad::labels::touchpad_action_label;
pub(crate) use gamepad::labels::touchpad_label;
pub(crate) use mapping::target::PluginButtonIcons;
pub(crate) use mapping::target::button_model;
pub(crate) use mapping::target::target_icon;
