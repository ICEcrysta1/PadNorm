//! 手柄输入、设备能力与映射配置共用的数据类型。

#![forbid(unsafe_code)]

use std::fmt;

use padnorm_plugin_api::Axis;
use padnorm_plugin_api::AxisOutput;
use padnorm_plugin_api::ButtonState;
use padnorm_plugin_api::StickOutput;
use padnorm_plugin_api::TouchpadContact;

mod controls;
pub mod discovery;
pub mod inputs;
pub mod isolation;
pub mod models;

pub use controls::AxisTable;
pub use controls::GamepadButton;
pub use controls::PressSource;
pub use controls::PressTable;
pub use controls::TouchpadAction;
pub use controls::TouchpadId;
pub use controls::TouchpadRegion;
pub use controls::TouchpadSide;
pub use controls::Touchpads;
pub use inputs::decode_i16;

/// 映射生成的统一输出帧，原生协议在提交时读取。
#[derive(PartialEq)]
pub struct GamepadOutput {
    pub buttons: PressTable<ButtonState>,
    pub axes: AxisTable<AxisOutput>,
    /// 仍按物理板和原生槽排列，映射占用的触点置空，输出端决定虚拟板路由。
    pub touchpads: Touchpads<Option<[Option<TouchpadContact>; 2]>>,
    pub gyro: [f32; 3],
    pub accel: [f32; 3],
}

const NEUTRAL_STICK: StickOutput = StickOutput {
    position: [0.0; 2],
    boundary: padnorm_plugin_api::StickBoundary::Square,
    quantization: padnorm_plugin_api::Quantization::Nearest,
};

impl Default for GamepadOutput {
    fn default() -> Self {
        Self {
            buttons: PressTable::default(),
            axes: AxisTable::from_fn(|axis| match axis.kind() {
                padnorm_plugin_api::AxisKind::Stick => AxisOutput::Stick(NEUTRAL_STICK),
                padnorm_plugin_api::AxisKind::Trigger => {
                    AxisOutput::Trigger(ButtonState::default())
                }
            }),
            touchpads: Touchpads::default(),
            gyro: [0.0; 3],
            accel: [0.0; 3],
        }
    }
}

impl GamepadOutput {
    pub fn button(&self, button: GamepadButton) -> ButtonState {
        if let Some(axis) = button.trigger_axis()
            && let AxisOutput::Trigger(state) = self.axes[axis]
        {
            return state;
        }
        self.buttons[button.into()]
    }

    pub fn stick(&self, axis: Axis) -> StickOutput {
        if let AxisOutput::Stick(state) = self.axes[axis] {
            return state;
        }
        NEUTRAL_STICK
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum OutputError {
    CapacityExhausted,
    ReadyTimeout,
}

impl fmt::Display for OutputError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::CapacityExhausted => "没有可用的虚拟手柄输出容量",
            Self::ReadyTimeout => "等待虚拟手柄输出就绪超时",
        })
    }
}

impl std::error::Error for OutputError {}
