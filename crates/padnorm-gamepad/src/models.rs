//! 内置手柄的显示信息与抽象控件能力。

use padnorm_plugin_api::Axis;
use serde::Deserialize;
use serde::Serialize;

use crate::AxisTable;
use crate::GamepadButton;
use crate::PressSource;
use crate::PressTable;
use crate::TouchpadAction;
use crate::TouchpadId;
use crate::Touchpads;

/// 原生槽位数量和按压来源彼此独立。没有触点的普通按钮不占用物理板。
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct TouchpadCapability {
    pub fingers: u8,
    pub press: Option<GamepadButton>,
}

pub const PLAYSTATION_TOUCHPADS: &[TouchpadCapability] = &[TouchpadCapability {
    fingers: 2,
    press: Some(GamepadButton::Touchpad),
}];

const STEAM_TOUCHPADS: &[TouchpadCapability] = &[
    TouchpadCapability {
        fingers: 1,
        press: Some(GamepadButton::Touchpad),
    },
    TouchpadCapability {
        fingers: 1,
        press: Some(GamepadButton::Misc2),
    },
];

/// 输入后端公布的抽象控件集合，和输出协议的能力独立。
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct InputCapabilities {
    buttons: PressTable<bool>,
    axes: AxisTable<bool>,
    touchpads: Touchpads<TouchpadCapability>,
}

impl InputCapabilities {
    pub fn new(
        buttons: impl IntoIterator<Item = GamepadButton>,
        axes: impl IntoIterator<Item = Axis>,
        touchpads: &[TouchpadCapability],
    ) -> Self {
        let mut capabilities = Self {
            touchpads: Touchpads::from_fn(|pad| {
                touchpads.get(pad as usize).copied().unwrap_or_default()
            }),
            ..Self::default()
        };
        for button in buttons {
            capabilities.buttons[button.into()] = true;
        }
        // 归属物理板的按压键仅作为触摸板动作提供。
        for button in touchpads.iter().filter_map(|pad| pad.press) {
            capabilities.buttons[button.into()] = false;
        }
        for axis in axes {
            capabilities.axes[axis] = true;
        }
        capabilities
    }

    pub fn press_sources(self) -> impl Iterator<Item = PressSource> {
        PressSource::all().filter(move |&source| self.supports(source))
    }

    pub fn supports(&self, source: PressSource) -> bool {
        match source {
            PressSource::Button(button) => button
                .trigger_axis()
                .map_or_else(|| self.buttons[source], |axis| self.has_axis(axis)),
            PressSource::Touchpad(region, action) => {
                let pad = self.touchpads[region.pad];
                pad.fingers > 0 && (action == TouchpadAction::Touch || pad.press.is_some())
            }
        }
    }

    pub fn has_axis(&self, axis: Axis) -> bool {
        self.axes[axis]
    }

    pub fn touchpads(self) -> impl Iterator<Item = TouchpadId> {
        TouchpadId::ALL
            .into_iter()
            .filter(move |&pad| self.touchpads[pad].fingers > 0)
    }

    pub fn touchpad(&self, pad: TouchpadId) -> TouchpadCapability {
        self.touchpads[pad]
    }
}

/// 实体扳机的原始行程超过此值时视为按下，采样与曲线预览共用。
pub const DEFAULT_TRIGGER_THRESHOLD: u8 = 30;

/// 运行时 USB 端点。键鼠可以和配置选定的虚拟手柄同时存在。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum UsbOutput {
    Gamepad(OutputKind),
    Keyboard,
    Mouse,
}

impl UsbOutput {
    pub fn name(self) -> &'static str {
        match self {
            Self::Gamepad(kind) => kind.name(),
            Self::Keyboard => "HID Keyboard",
            Self::Mouse => "HID Mouse",
        }
    }

    pub const fn usb_id(self) -> (u16, u16) {
        match self {
            Self::Gamepad(kind) => kind.usb_id(),
            Self::Keyboard => (0x2e8a, 0x0010),
            Self::Mouse => (0x2e8a, 0x0011),
        }
    }
}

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
    #[serde(rename = "nintendo_switch_2_pro")]
    NintendoSwitch2Pro,
}

impl OutputKind {
    pub const ALL: [Self; 5] = [
        Self::DualSenseEdge,
        Self::DualSense,
        Self::Xbox360,
        Self::DualShock4,
        Self::NintendoSwitch2Pro,
    ];

    pub fn name(self) -> &'static str {
        self.model().name
    }

    pub const fn model(self) -> &'static DeviceDefinition {
        match self {
            Self::DualSense => &DUALSENSE,
            Self::DualSenseEdge => &DUALSENSE_EDGE,
            Self::Xbox360 => &XBOX_360,
            Self::DualShock4 => &DUALSHOCK_4,
            Self::NintendoSwitch2Pro => &NINTENDO_SWITCH_2_PRO,
        }
    }

    /// 注册虚拟设备和确认系统枚举时使用相同的 USB 身份。
    pub const fn usb_id(self) -> (u16, u16) {
        match self {
            Self::DualSense => (0x054c, 0x0ce6),
            Self::DualSenseEdge => (0x054c, 0x0df2),
            Self::DualShock4 => (0x054c, 0x09cc),
            Self::NintendoSwitch2Pro => (0x057e, 0x2069),
            Self::Xbox360 => (0x045e, 0x028e),
        }
    }

    pub const fn output_buttons(self) -> &'static [GamepadButton] {
        self.model().input_buttons
    }

    pub fn supports_button(self, button: GamepadButton) -> bool {
        self.output_buttons().contains(&button)
    }

    /// 新建手柄映射时优先使用同位按键，缺少该键时选用通用的南侧按键。
    pub fn default_button(self, source: PressSource) -> GamepadButton {
        let button = source.output_button();
        if self.supports_button(button) {
            button
        } else {
            GamepadButton::South
        }
    }

    pub const fn has_analog_triggers(self) -> bool {
        match self {
            Self::NintendoSwitch2Pro => false,
            Self::DualSense | Self::DualSenseEdge | Self::DualShock4 | Self::Xbox360 => true,
        }
    }
}

/// 输入类型决定配置目录、默认布局和默认输出。在线按键由输入后端提供。
#[derive(Debug, PartialEq, Eq)]
pub struct DeviceDefinition {
    pub id: &'static str,
    pub name: &'static str,
    pub input_buttons: &'static [GamepadButton],
    pub touchpads: &'static [TouchpadCapability],
    pub default_output: OutputKind,
}

impl DeviceDefinition {
    /// 没有连接设备时使用的默认布局。
    pub fn input_capabilities(&self) -> InputCapabilities {
        InputCapabilities::new(
            self.input_buttons.iter().copied(),
            Axis::ALL.into_iter().filter(|axis| {
                GamepadButton::for_axis(*axis)
                    .is_none_or(|button| self.input_buttons.contains(&button))
            }),
            self.touchpads,
        )
    }
}

/// 输入型号按产品系列和世代排列，通用手柄放在最后。
pub const DEVICES: &[&DeviceDefinition] = &[
    &DUALSHOCK_4,
    &DUALSENSE,
    &DUALSENSE_EDGE,
    &NINTENDO_SWITCH_PRO,
    &NINTENDO_SWITCH_2_PRO,
    &XBOX_360,
    &XBOX_ONE_S,
    &STEAM_CONTROLLER,
    &STANDARD_GAMEPAD,
];

pub fn find(id: &str) -> Option<&'static DeviceDefinition> {
    DEVICES.iter().copied().find(|device| device.id == id)
}

// 离线布局共用这些按键，按型号追加图中的扩展键。
macro_rules! buttons {
    ($($extra:ident),* $(,)?) => {{
        use GamepadButton::*;
        &[
            South, East, West, North, DpadUp, DpadRight, DpadDown, DpadLeft,
            LeftShoulder, RightShoulder, LeftTrigger, RightTrigger, LeftStick, RightStick,
            Back, Start, Guide, $($extra),*
        ]
    }};
}

const DUALSENSE_EDGE_BUTTONS: &[GamepadButton] = buttons!(
    Misc1,
    Touchpad,
    LeftPaddle1,
    RightPaddle1,
    LeftPaddle2,
    RightPaddle2,
);
const DUALSENSE_BUTTONS: &[GamepadButton] = buttons!(Misc1, Touchpad);
const DUALSHOCK_4_BUTTONS: &[GamepadButton] = buttons!(Touchpad);
const XBOX_360_BUTTONS: &[GamepadButton] = buttons!();
const XBOX_ONE_S_BUTTONS: &[GamepadButton] = buttons!();
const NINTENDO_SWITCH_PRO_BUTTONS: &[GamepadButton] = buttons!(Misc1);
const NINTENDO_SWITCH_2_PRO_BUTTONS: &[GamepadButton] =
    buttons!(Misc1, Misc2, LeftPaddle1, RightPaddle1);
const STANDARD_GAMEPAD_BUTTONS: &[GamepadButton] = buttons!(LeftPaddle1, RightPaddle1);

pub static DUALSENSE_EDGE: DeviceDefinition = DeviceDefinition {
    id: "dualsense_edge",
    name: "DualSense Edge",
    input_buttons: DUALSENSE_EDGE_BUTTONS,
    touchpads: PLAYSTATION_TOUCHPADS,
    default_output: OutputKind::DualSenseEdge,
};
pub static DUALSENSE: DeviceDefinition = DeviceDefinition {
    id: "dualsense",
    name: "DualSense",
    input_buttons: DUALSENSE_BUTTONS,
    touchpads: PLAYSTATION_TOUCHPADS,
    default_output: OutputKind::DualSense,
};
pub static DUALSHOCK_4: DeviceDefinition = DeviceDefinition {
    id: "dualshock_4",
    name: "DualShock 4",
    input_buttons: DUALSHOCK_4_BUTTONS,
    touchpads: PLAYSTATION_TOUCHPADS,
    default_output: OutputKind::DualShock4,
};
pub static XBOX_360: DeviceDefinition = DeviceDefinition {
    id: "xbox_360",
    name: "Xbox 360",
    input_buttons: XBOX_360_BUTTONS,
    touchpads: &[],
    default_output: OutputKind::Xbox360,
};
pub static XBOX_ONE_S: DeviceDefinition = DeviceDefinition {
    id: "xbox_one_s",
    name: "Xbox One S",
    input_buttons: XBOX_ONE_S_BUTTONS,
    touchpads: &[],
    default_output: OutputKind::Xbox360,
};
pub static NINTENDO_SWITCH_PRO: DeviceDefinition = DeviceDefinition {
    id: "nintendo_switch_pro",
    name: "Nintendo Switch Pro",
    input_buttons: NINTENDO_SWITCH_PRO_BUTTONS,
    touchpads: &[],
    default_output: OutputKind::NintendoSwitch2Pro,
};
pub static NINTENDO_SWITCH_2_PRO: DeviceDefinition = DeviceDefinition {
    id: "nintendo_switch_2_pro",
    name: "Nintendo Switch 2 Pro",
    input_buttons: NINTENDO_SWITCH_2_PRO_BUTTONS,
    touchpads: &[],
    default_output: OutputKind::NintendoSwitch2Pro,
};
pub static STEAM_CONTROLLER: DeviceDefinition = DeviceDefinition {
    id: "steam_controller",
    name: "Steam Controller (2026)",
    input_buttons: buttons!(
        Misc1,
        Touchpad,
        Misc2,
        Misc3,
        Misc4,
        Misc5,
        Misc6,
        LeftPaddle1,
        RightPaddle1,
        LeftPaddle2,
        RightPaddle2
    ),
    touchpads: STEAM_TOUCHPADS,
    default_output: OutputKind::Xbox360,
};
pub static STANDARD_GAMEPAD: DeviceDefinition = DeviceDefinition {
    id: "standard_gamepad",
    name: "Standard Gamepad",
    input_buttons: STANDARD_GAMEPAD_BUTTONS,
    touchpads: &[],
    default_output: OutputKind::Xbox360,
};
