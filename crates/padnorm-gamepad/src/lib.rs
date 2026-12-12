//! 手柄输入、设备能力与映射配置共用的数据类型。

#![forbid(unsafe_code)]

use std::fmt;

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
pub use controls::TouchpadSide;
pub use inputs::decode_i16;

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
