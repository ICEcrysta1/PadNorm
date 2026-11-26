//! 内置手柄的显示信息与抽象控件能力。

use crate::mapping::gamepad::GamepadButton;

pub(crate) const XBOX_TRIGGER_THRESHOLD: u8 = 30;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DeviceKind {
    DualSense5,
    DualSenseEdge,
    Xbox360,
}

impl DeviceKind {
    pub(crate) const fn output_buttons(self) -> &'static [GamepadButton] {
        match self {
            Self::DualSense5 => {
                GamepadButton::ALL
                    .split_at(GamepadButton::LeftFunction.index())
                    .0
            }
            Self::DualSenseEdge => &GamepadButton::ALL,
            Self::Xbox360 => {
                GamepadButton::ALL
                    .split_at(GamepadButton::Microphone.index())
                    .0
            }
        }
    }
}

/// 设备型号和控件能力。
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct DeviceDefinition {
    pub id: &'static str,
    pub name: &'static str,
    pub input_buttons: &'static [GamepadButton],
    pub kind: DeviceKind,
}

impl DeviceDefinition {
    /// 触摸板点击由独立区域配置，不作为普通按键源。
    pub(crate) fn mapping_buttons(&self) -> impl Iterator<Item = GamepadButton> + '_ {
        self.input_buttons
            .iter()
            .copied()
            .filter(|&button| button != GamepadButton::TouchpadClick)
    }

    pub(crate) fn has_touchpad(&self) -> bool {
        self.input_buttons.contains(&GamepadButton::TouchpadClick)
    }

    /// 源按键能力；加载过滤与结构校验共用，避免两处判断标准分叉。
    pub(crate) fn supports_source_button(&self, button: GamepadButton) -> bool {
        self.mapping_buttons().any(|source| source == button)
    }

    /// 输出目标能力；加载过滤与结构校验共用。
    pub(crate) fn supports_output_button(&self, button: GamepadButton) -> bool {
        self.kind.output_buttons().contains(&button)
    }

    /// 物理控件能力归设备所有；插件注册层只枚举这些抽象身份。
    pub(crate) fn controls(&self) -> impl Iterator<Item = padnorm_plugin_api::Control> + '_ {
        use padnorm_plugin_api::Control;
        use padnorm_plugin_api::Stick;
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

static DUALSENSE_EDGE: DeviceDefinition = DeviceDefinition {
    id: "dualsense_edge",
    name: "DualSense Edge",
    input_buttons: &GamepadButton::ALL,
    kind: DeviceKind::DualSenseEdge,
};
static DUALSENSE_5: DeviceDefinition = DeviceDefinition {
    id: "dualsense_5",
    name: "DualSense 5",
    input_buttons: DeviceKind::DualSense5.output_buttons(),
    kind: DeviceKind::DualSense5,
};
static XBOX_360: DeviceDefinition = DeviceDefinition {
    id: "xbox_360",
    name: "Xbox 360",
    input_buttons: DeviceKind::Xbox360.output_buttons(),
    kind: DeviceKind::Xbox360,
};
