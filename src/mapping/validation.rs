//! 映射配置的结构化校验错误。

use super::GamepadButton;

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
