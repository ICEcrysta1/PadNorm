//! 按输入设备与系统动作分组的按键图标。

mod icons;

#[path = "Keyboard & Mouse/mod.rs"]
pub(crate) mod keyboard_mouse;
#[path = "Nintendo Switch 2/mod.rs"]
mod nintendo_switch;
#[path = "PlayStation Series/mod.rs"]
mod playstation;
#[path = "Steam Controller/mod.rs"]
mod steam;
#[path = "System/mod.rs"]
pub(crate) mod system;
#[path = "Xbox Series/mod.rs"]
mod xbox;

pub(crate) use icons::button_icon;
pub(crate) use icons::button_label;
pub(crate) use icons::recolor_icon;
pub(crate) use icons::visuals;
