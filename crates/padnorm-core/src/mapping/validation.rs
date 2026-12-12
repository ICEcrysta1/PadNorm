//! 映射配置的结构化校验错误。

use std::fmt;

use padnorm_message::Text;
use padnorm_message::ToText;
use padnorm_message::message;
use padnorm_plugin_api::Axis;

use super::GamepadButton;
use super::gamepad::CURVE_POINT_COUNT;
use super::gamepad::CURVE_STRENGTH;

#[derive(Debug)]
pub(crate) enum TargetRole {
    Button,
    Touchpad,
}

#[derive(Debug)]
pub(crate) enum ValidationError {
    AxisKind(Axis),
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

impl ToText for ValidationError {
    fn to_text(&self) -> Text {
        match self {
            Self::AxisKind(axis) => message::err_mapping_axis_kind(&axis.name()),
            Self::CurveStrength => {
                message::err_mapping_curve_strength(CURVE_STRENGTH.start(), CURVE_STRENGTH.end())
            }
            Self::CurvePoints => message::err_mapping_curve_points(
                CURVE_POINT_COUNT.start(),
                CURVE_POINT_COUNT.end(),
            ),
            Self::Sensitivity => message::err_mapping_sensitivity(),
            Self::Actuation => message::err_mapping_actuation(),
            Self::Deadzone => message::err_mapping_deadzone(),
            Self::ShiftTurbo => message::err_mapping_shift_turbo(),
            Self::TurboInterval => message::err_mapping_turbo_interval(),
            Self::TurboJitter => message::err_mapping_turbo_jitter(),
            Self::TargetSyntax => message::err_mapping_target_syntax(),
            Self::EmptyTarget => message::err_mapping_empty_target(),
            Self::UnknownTarget(field) => {
                message::err_mapping_unknown_target(field, &message::err_mapping_target_syntax())
            }
            Self::SingleTarget => message::err_mapping_single_target(),
            Self::UnsupportedTarget {
                device,
                role,
                button,
            } => {
                let role = match role {
                    TargetRole::Button => message::err_mapping_target_button(),
                    TargetRole::Touchpad => message::err_mapping_touchpad_target(),
                };
                message::err_mapping_unsupported_target(device, &role, button)
            }
        }
    }
}

impl fmt::Display for ValidationError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.to_text().fmt(formatter)
    }
}

impl std::error::Error for ValidationError {}

impl From<ValidationError> for std::io::Error {
    fn from(error: ValidationError) -> Self {
        Self::new(std::io::ErrorKind::InvalidData, error)
    }
}
