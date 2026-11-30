//! 内置手柄的显示信息与抽象控件能力。

use serde::Deserialize;
use serde::Serialize;

use crate::mapping::gamepad::Axis;
use crate::mapping::gamepad::AxisKind;
use crate::mapping::gamepad::GamepadButton;
use crate::mapping::gamepad::PressSource;
use crate::mapping::gamepad::PressTable;
use crate::mapping::gamepad::controls::axes::AxisTable;

/// 输入后端公布的抽象控件集合，和输出协议的能力独立。
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) struct InputCapabilities {
    buttons: PressTable<bool>,
    axes: AxisTable<bool>,
    touchpad: bool,
}

impl InputCapabilities {
    pub(in crate::mapping::gamepad) fn new(
        buttons: impl IntoIterator<Item = GamepadButton>,
        axes: impl IntoIterator<Item = Axis>,
        touchpad: bool,
    ) -> Self {
        let mut capabilities = Self {
            touchpad,
            ..Self::default()
        };
        for button in buttons {
            capabilities.buttons[button.into()] = true;
        }
        for axis in axes {
            capabilities.axes[axis] = true;
        }
        capabilities
    }

    pub(crate) fn buttons(self) -> impl Iterator<Item = GamepadButton> {
        GamepadButton::ALL
            .into_iter()
            .filter(move |&button| self.supports(button.into()))
    }

    pub(crate) fn supports(self, source: PressSource) -> bool {
        match source {
            PressSource::Button(button) => button
                .trigger_axis()
                .map_or_else(|| self.buttons[source], |axis| self.has_axis(axis)),
            PressSource::Touchpad(..) => self.touchpad,
        }
    }

    pub(crate) fn has_axis(self, axis: Axis) -> bool {
        self.axes[axis]
    }
}

pub(crate) const XBOX_TRIGGER_THRESHOLD: u8 = 30;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum DeviceKind {
    #[serde(rename = "dualsense_5")]
    DualSense5,
    #[serde(rename = "dualsense_edge")]
    DualSenseEdge,
    #[serde(rename = "xbox_360")]
    Xbox360,
}

impl DeviceKind {
    pub(crate) const fn output_buttons(self) -> &'static [GamepadButton] {
        match self {
            Self::DualSense5 => GamepadButton::LeftFunction.before(),
            Self::DualSenseEdge => &GamepadButton::ALL,
            Self::Xbox360 => GamepadButton::Microphone.before(),
        }
    }
}

/// 设备型号和控件能力。
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct DeviceDefinition {
    pub id: &'static str,
    pub name: &'static str,
    pub(in crate::mapping::gamepad) input_buttons: &'static [GamepadButton],
    pub kind: DeviceKind,
}

impl DeviceDefinition {
    #[cfg(test)]
    pub(crate) fn with_test_inputs(&self, input_buttons: &'static [GamepadButton]) -> Self {
        Self {
            input_buttons,
            ..*self
        }
    }

    /// 未连接的配置编辑与已识别的原生报告使用同一个能力结构。
    pub(crate) fn input_capabilities(&self) -> InputCapabilities {
        InputCapabilities::new(
            self.input_buttons.iter().copied(),
            Axis::ALL.into_iter().filter(|axis| {
                GamepadButton::for_axis(*axis)
                    .is_none_or(|button| self.input_buttons.contains(&button))
            }),
            self.input_buttons.contains(&GamepadButton::TouchpadClick),
        )
    }

    /// 触摸板点击由独立区域配置，不作为普通按键源。
    pub(crate) fn mapping_buttons(&self) -> impl Iterator<Item = GamepadButton> + '_ {
        self.input_capabilities()
            .buttons()
            .filter(|&button| button != GamepadButton::TouchpadClick)
    }

    pub(crate) fn has_touchpad(&self) -> bool {
        self.input_capabilities().touchpad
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
        let capabilities = self.input_capabilities();
        capabilities.buttons().map(GamepadButton::control).chain(
            Axis::ALL
                .into_iter()
                .filter(move |axis| axis.kind() == AxisKind::Stick && capabilities.has_axis(*axis))
                .map(Control::Axis),
        )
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
