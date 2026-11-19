//! 内置手柄的实体身份与抽象控件能力。

use crate::mapping::gamepad::{
    GamepadButton,
    reports::{dualsense::STANDARD_BUTTONS, xbox::BUTTONS},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DeviceKind {
    DualSense5,
    DualSenseEdge,
    Xbox360,
}

/// 设备型号、实体匹配参数及控件能力。
#[derive(Debug)]
pub(crate) struct DeviceDefinition {
    pub id: &'static str,
    pub name: &'static str,
    pub vendor_id: u16,
    pub product_id: u16,
    pub input_buttons: &'static [GamepadButton],
    pub kind: DeviceKind,
    pub passthrough_supported: bool,
}

impl DeviceDefinition {
    /// 物理控件能力归设备所有；插件注册层只枚举这些抽象身份。
    pub(crate) fn controls(&self) -> impl Iterator<Item = padnorm_plugin_api::Control> + '_ {
        use padnorm_plugin_api::{Control, Stick};
        self.input_buttons
            .iter()
            .map(|button| button.control())
            .chain([Control::Stick(Stick::Left), Control::Stick(Stick::Right)])
    }

    pub(crate) fn is_xbox(&self) -> bool {
        self.kind == DeviceKind::Xbox360
    }
}

pub(crate) const DEVICES: &[&DeviceDefinition] = &[&DUALSENSE_EDGE, &DUALSENSE_5, &XBOX_360];

pub(crate) fn find(id: &str) -> Option<&'static DeviceDefinition> {
    DEVICES.iter().copied().find(|device| device.id == id)
}

pub(super) static DUALSENSE_EDGE: DeviceDefinition = DeviceDefinition {
    id: "dualsense_edge",
    name: "DualSense Edge",
    vendor_id: 0x054c,
    product_id: 0x0df2,
    input_buttons: &GamepadButton::ALL,
    kind: DeviceKind::DualSenseEdge,
    passthrough_supported: true,
};
static DUALSENSE_5: DeviceDefinition = DeviceDefinition {
    id: "dualsense_5",
    name: "DualSense 5",
    vendor_id: 0x054c,
    product_id: 0x0ce6,
    input_buttons: STANDARD_BUTTONS,
    kind: DeviceKind::DualSense5,
    passthrough_supported: true,
};
static XBOX_360: DeviceDefinition = DeviceDefinition {
    id: "xbox_360",
    name: "Xbox 360",
    vendor_id: 0x045e,
    product_id: 0x028e,
    input_buttons: BUTTONS,
    kind: DeviceKind::Xbox360,
    passthrough_supported: true,
};
