//! Xbox 360 及使用其 XUSB 身份的兼容手柄。

use crate::{
    devices::gamepad::{BackendDefinition, DeviceDefinition},
    mapping::{GamepadButton, xbox::Button as XboxButton},
};

const BUTTONS: [GamepadButton; XboxButton::ALL.len()] = {
    let mut buttons = [GamepadButton::Xbox(XboxButton::A); XboxButton::ALL.len()];
    let mut index = 0;
    while index < XboxButton::ALL.len() {
        buttons[index] = GamepadButton::Xbox(XboxButton::ALL[index]);
        index += 1;
    }
    buttons
};

pub(crate) static DEFINITION: DeviceDefinition = DeviceDefinition {
    id: "xbox_360",
    name: "Xbox 360",
    vendor_id: 0x045e,
    product_id: 0x028e,
    buttons: &BUTTONS,
    svg: include_bytes!("../../../assets/Xbox Series/xbox_series_s.svg"),
    layout_yaml: include_str!("../../../assets/Xbox Series/xbox_360.yaml"),
    backend: BackendDefinition::Xbox360,
    passthrough_supported: true,
};

pub use super::xbox::InputReport;
