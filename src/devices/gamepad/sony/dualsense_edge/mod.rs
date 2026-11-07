//! 有线 DualSense Edge；按键与坐标读取均保留原始报告。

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
    id: "dualsense_edge",
    name: "DualSense Edge",
    vendor_id: 0x054c,
    product_id: 0x0df2,
    buttons: &BUTTONS,
    svg: include_bytes!("../../../assets/PlayStation Series/dualsense_edge.svg"),
    layout_yaml: include_str!("../../../assets/PlayStation Series/dualsense_edge.yaml"),
    backend: BackendDefinition::DualSense(DualSenseUsb {
        interface: "&mi_03",
        raw_create_symbol: b"CreateDualSenseEdgeRawDevice\0",
        usb_speed: 2,
        usb_interval: 1,
    }),
    passthrough_supported: true,
};

pub mod buttons;
pub use super::dualsense::{InputReport, left_stick, right_stick, touchpad};
#[cfg(windows)]
pub use super::dualsense::{Passthrough, run_guardian_if_requested};
