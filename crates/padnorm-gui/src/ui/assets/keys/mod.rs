//! 按输入设备与系统动作分组的按键图标。

mod icons;

#[path = "Keyboard & Mouse/mod.rs"]
pub(crate) mod keyboard_mouse;
#[path = "Nintendo Switch 2/mod.rs"]
pub(crate) mod switch;
#[path = "PlayStation Series/mod.rs"]
pub(crate) mod playstation;
#[path = "System/mod.rs"]
pub(crate) mod system;
#[path = "Xbox Series/mod.rs"]
pub(crate) mod xbox;

pub(crate) use icons::button_icon;
pub(crate) use icons::button_label;
pub(crate) use icons::recolor_icon;
pub(crate) use icons::stick_icons;
