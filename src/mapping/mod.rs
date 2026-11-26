//! 抽象映射入口与键鼠共享的系统输出。

pub mod gamepad;
pub(crate) mod keyboard;
pub(crate) mod mouse;
pub(crate) mod system;

pub(crate) use gamepad::ButtonBinding;
pub(crate) use gamepad::Curve;
pub(crate) use gamepad::GamepadButton;
pub(crate) use gamepad::GamepadOutput;
pub(crate) use gamepad::Input;
pub(crate) use gamepad::Mapper;
pub(crate) use gamepad::NumberParameter;
pub(crate) use gamepad::StickConfig;
pub(crate) use gamepad::Target;
pub(crate) use gamepad::TouchpadAction;
pub(crate) use gamepad::TouchpadSide;
pub(crate) use gamepad::TriggerConfig;
pub(crate) use gamepad::TriggerOutput;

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
