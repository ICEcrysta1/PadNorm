//! 抽象映射入口与键鼠共享的系统输出。

pub mod gamepad;
pub(crate) mod keyboard;
pub(crate) mod mouse;
pub(crate) mod system;

pub(crate) use gamepad::{
    ButtonBinding, Curve, GamepadButton, GamepadOutput, Input, Mapper, NumberParameter,
    StickConfig, Target, TouchpadAction, TouchpadSide, TriggerConfig, TriggerOutput,
};

#[derive(Debug)]
pub(crate) enum TargetRole {
    Button,
    Touchpad,
}

#[derive(Debug)]
pub(crate) enum ValidationError {
    CurveStrength,
    CurvePoints,
    Sensitivity,
    Actuation,
    Deadzone,
    ShiftTurbo,
    TurboInterval,
    TurboJitter,
    TargetSyntax,
    EmptyTarget,
    UnknownTarget(String),
    SingleTarget,
    UnsupportedTarget {
        device: &'static str,
        role: TargetRole,
        button: GamepadButton,
    },
}

impl std::error::Error for ValidationError {}

impl From<ValidationError> for std::io::Error {
    fn from(error: ValidationError) -> Self {
        Self::new(std::io::ErrorKind::InvalidData, error)
    }
}

#[cfg(windows)]
pub(crate) mod send_input;
