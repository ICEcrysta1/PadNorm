//! 标准 DualSense 的型号身份、19键能力与USB映射入口。

use crate::{
    devices::gamepad::{BackendDefinition, DeviceDefinition, DualSenseUsb},
    mapping::{GamepadButton, dualsense::Button as DualSenseButton},
};

const BUTTONS: [GamepadButton; buttons::ALL.len()] = {
    let mut buttons = [GamepadButton::DualSense(DualSenseButton::Cross); buttons::ALL.len()];
    let mut index = 0;
    while index < buttons::ALL.len() {
        buttons[index] = GamepadButton::DualSense(buttons::ALL[index]);
        index += 1;
    }
    buttons
};

pub(crate) static DEFINITION: DeviceDefinition = DeviceDefinition {
    id: "dualsense_5",
    name: "DualSense 5",
    vendor_id: 0x054c,
    product_id: 0x0ce6,
    buttons: &BUTTONS,
    svg: include_bytes!("../../../assets/PlayStation Series/dualsense_5.svg"),
    layout_yaml: include_str!("../../../assets/PlayStation Series/dualsense_5.yaml"),
    backend: BackendDefinition::DualSense(DualSenseUsb {
        interface: "&mi_03",
        raw_create_symbol: b"CreateDualSenseRawDevice\0",
        // 实体USB描述符：high-speed，bInterval=6，即4ms（250Hz）。
        usb_speed: 3,
        usb_interval: 6,
    }),
    passthrough_supported: true,
};

pub mod buttons;
pub use super::dualsense::{InputReport, left_stick, right_stick, touchpad};
