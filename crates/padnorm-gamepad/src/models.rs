//! 内置手柄的显示信息与抽象控件能力。

use padnorm_plugin_api::Axis;
use padnorm_plugin_api::AxisKind;
use serde::Deserialize;
use serde::Serialize;

use crate::AxisTable;
use crate::GamepadButton;
use crate::PressSource;
use crate::PressTable;

/// 输入后端公布的抽象控件集合，和输出协议的能力独立。
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct InputCapabilities {
    buttons: PressTable<bool>,
    axes: AxisTable<bool>,
    touchpad: bool,
}

impl InputCapabilities {
    pub fn new(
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

    pub fn buttons(self) -> impl Iterator<Item = GamepadButton> {
        GamepadButton::ALL
            .into_iter()
            .filter(move |&button| self.supports(button.into()))
    }

    pub fn supports(self, source: PressSource) -> bool {
        match source {
            PressSource::Button(button) => button
                .trigger_axis()
                .map_or_else(|| self.buttons[source], |axis| self.has_axis(axis)),
            PressSource::Touchpad(..) => self.touchpad,
        }
    }

    pub fn has_axis(self, axis: Axis) -> bool {
        self.axes[axis]
    }
}

/// 实体扳机的原始行程超过此值时视为按下，采样与曲线预览共用。
pub const DEFAULT_TRIGGER_THRESHOLD: u8 = 30;

/// 映射后可创建的虚拟手柄。输入类型共用输出协议，不共享配置。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum OutputKind {
    #[serde(rename = "dualsense")]
    DualSense,
    #[serde(rename = "dualsense_edge")]
    DualSenseEdge,
    #[serde(rename = "xbox_360")]
    Xbox360,
    #[serde(rename = "dualshock_4")]
    DualShock4,
    #[serde(rename = "switch_2_pro")]
    Switch2Pro,
}

impl OutputKind {
    pub const ALL: [Self; 5] = [
        Self::DualSenseEdge,
        Self::DualSense,
        Self::Xbox360,
        Self::DualShock4,
        Self::Switch2Pro,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::DualSense => DUALSENSE.name,
            Self::DualSenseEdge => DUALSENSE_EDGE.name,
            Self::Xbox360 => XBOX_360.name,
            Self::DualShock4 => DUALSHOCK_4.name,
            Self::Switch2Pro => "Switch 2 Pro",
        }
    }

    pub const fn output_buttons(self) -> &'static [GamepadButton] {
        match self {
            Self::DualSense => GamepadButton::LeftFunction.before(),
            Self::DualSenseEdge => &GamepadButton::ALL,
            Self::Xbox360 => COMMON,
            Self::DualShock4 => &WITH_TOUCHPAD,
            Self::Switch2Pro => &WITH_PADDLES,
        }
    }

    pub fn supports_button(self, button: GamepadButton) -> bool {
        self.output_buttons().contains(&button)
    }

    pub const fn has_analog_triggers(self) -> bool {
        match self {
            Self::Switch2Pro => false,
            Self::DualSense | Self::DualSenseEdge | Self::DualShock4 | Self::Xbox360 => true,
        }
    }
}

/// 输入类型决定配置目录和可编辑控件。在线设备还需按实际能力筛选。
#[derive(Debug, PartialEq, Eq)]
pub struct DeviceDefinition {
    pub id: &'static str,
    pub name: &'static str,
    pub input_buttons: &'static [GamepadButton],
    pub default_output: OutputKind,
}

impl DeviceDefinition {
    /// 未连接的配置编辑与已识别的原生报告使用同一个能力结构。
    pub fn input_capabilities(&self) -> InputCapabilities {
        InputCapabilities::new(
            self.input_buttons.iter().copied(),
            Axis::ALL.into_iter().filter(|axis| {
                GamepadButton::for_axis(*axis)
                    .is_none_or(|button| self.input_buttons.contains(&button))
            }),
            self.has_touchpad(),
        )
    }

    /// 触摸板点击由独立区域配置，不作为普通按键源。
    pub fn mapping_buttons(&self) -> impl Iterator<Item = GamepadButton> + '_ {
        self.input_buttons
            .iter()
            .copied()
            .filter(|&button| button != GamepadButton::TouchpadClick)
    }

    pub fn has_touchpad(&self) -> bool {
        self.input_buttons.contains(&GamepadButton::TouchpadClick)
    }

    /// 源按键能力；加载过滤与结构校验共用，避免两处判断标准分叉。
    pub fn supports_source_button(&self, button: GamepadButton) -> bool {
        self.mapping_buttons().any(|source| source == button)
    }

    /// 未指定输出时，按该输入型号的默认协议过滤和校验目标。
    pub fn supports_output_button(&self, button: GamepadButton) -> bool {
        self.default_output.supports_button(button)
    }

    /// 物理控件能力归设备所有；插件注册层只枚举这些抽象身份。
    pub fn controls(&self) -> impl Iterator<Item = padnorm_plugin_api::Control> + '_ {
        use padnorm_plugin_api::Control;
        let capabilities = self.input_capabilities();
        capabilities.buttons().map(GamepadButton::control).chain(
            Axis::ALL
                .into_iter()
                .filter(move |axis| axis.kind() == AxisKind::Stick && capabilities.has_axis(*axis))
                .map(Control::Axis),
        )
    }
}

pub const DEVICES: &[&DeviceDefinition] = &[
    &DUALSENSE_EDGE,
    &DUALSENSE,
    &XBOX_360,
    &DUALSHOCK_4,
    &XBOX_ONE,
    &SWITCH_PRO,
    &STANDARD,
];

pub fn find(id: &str) -> Option<&'static DeviceDefinition> {
    DEVICES.iter().copied().find(|device| device.id == id)
}

const COMMON: &[GamepadButton] = GamepadButton::Microphone.before();

const fn with_extra_buttons<const N: usize>(extra: &[GamepadButton]) -> [GamepadButton; N] {
    let mut buttons = [GamepadButton::South; N];
    let (common, tail) = buttons.split_at_mut(COMMON.len());
    common.copy_from_slice(COMMON);
    tail.copy_from_slice(extra);
    buttons
}

const WITH_PADDLES: [GamepadButton; COMMON.len() + 2] =
    with_extra_buttons(&[GamepadButton::LeftPaddle, GamepadButton::RightPaddle]);
const WITH_TOUCHPAD: [GamepadButton; COMMON.len() + 1] =
    with_extra_buttons(&[GamepadButton::TouchpadClick]);

pub static DUALSENSE_EDGE: DeviceDefinition = DeviceDefinition {
    id: "dualsense_edge",
    name: "DualSense Edge",
    input_buttons: &GamepadButton::ALL,
    default_output: OutputKind::DualSenseEdge,
};
pub static DUALSENSE: DeviceDefinition = DeviceDefinition {
    id: "dualsense",
    name: "DualSense",
    input_buttons: GamepadButton::LeftFunction.before(),
    default_output: OutputKind::DualSense,
};
pub static DUALSHOCK_4: DeviceDefinition = DeviceDefinition {
    id: "dualshock_4",
    name: "DualShock 4",
    input_buttons: &WITH_TOUCHPAD,
    default_output: OutputKind::DualShock4,
};
pub static XBOX_360: DeviceDefinition = DeviceDefinition {
    id: "xbox_360",
    name: "Xbox 360",
    input_buttons: COMMON,
    default_output: OutputKind::Xbox360,
};
pub static XBOX_ONE: DeviceDefinition = DeviceDefinition {
    id: "xbox_one",
    name: "Xbox One",
    input_buttons: &WITH_PADDLES,
    default_output: OutputKind::Xbox360,
};
pub static SWITCH_PRO: DeviceDefinition = DeviceDefinition {
    id: "switch_pro",
    name: "Switch Pro",
    input_buttons: COMMON,
    default_output: OutputKind::Switch2Pro,
};
pub static STANDARD: DeviceDefinition = DeviceDefinition {
    id: "standard",
    name: "Standard Gamepad",
    input_buttons: &WITH_PADDLES,
    default_output: OutputKind::Xbox360,
};
