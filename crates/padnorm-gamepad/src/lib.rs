//! 手柄输入、设备能力、映射配置与虚拟输出共用的数据类型。

#![forbid(unsafe_code)]

use std::fmt;

use padnorm_plugin_api::Axis;
use padnorm_plugin_api::ButtonState;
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

/// 摇杆输出在协议量化后仍须遵守的边界。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum StickBoundary {
    /// 每个分量分别位于 -1..=1，保留方形角落。
    Square,
    /// 两个分量的径向距离不超过 1。
    Circle,
}

/// 归一化坐标编码为协议整数时的量化方式。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Quantization {
    /// 舍入到最近整数，保留通常的坐标精度。
    Nearest,
    /// 向中立位置截断，避免边界坐标因舍入而越界。
    TowardCenter,
}

/// 经宿主处理的轴状态，按同一个轴身份交给输出协议。
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum AxisOutput {
    Stick(StickOutput),
    Trigger(ButtonState),
}

/// 映射后的摇杆输出，由虚拟设备按目标协议精度编码。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StickOutput {
    /// 有限的归一化 X、Y 坐标；X 正向为右，Y 正向为上。
    pub position: [f64; 2],
    /// 输出坐标及协议量化结果必须满足的边界。
    pub boundary: StickBoundary,
    /// 协议编码使用的量化方式，量化结果仍需满足 `boundary`。
    pub quantization: Quantization,
}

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
    boundary: StickBoundary::Square,
    quantization: Quantization::Nearest,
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
            Self::ReadyTimeout => "等待虚拟 USB 设备就绪超时",
        })
    }
}

impl std::error::Error for OutputError {}
