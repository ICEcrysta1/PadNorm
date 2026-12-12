//! 抽象按键身份与绑定目标。

use std::io;

use padnorm_gamepad::models::DeviceDefinition;
use padnorm_gamepad::models::OutputKind;
use serde::Deserialize;
use serde::Serialize;

use super::super::keyboard::Key as KeyboardKey;
use super::super::mouse::Action as MouseAction;
use super::super::system::Button as SystemButton;
use super::GamepadButton;
use crate::mapping::TargetRole;
use crate::mapping::ValidationError;

impl From<GamepadButton> for Target {
    fn from(gamepad: GamepadButton) -> Self {
        Self::Gamepad { gamepad }
    }
}

/// 所有映射目标统一使用所属协议或设备类别作为唯一字段。
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(untagged)]
pub enum Target {
    Gamepad {
        gamepad: GamepadButton,
    },
    Keyboard {
        keyboard: KeyboardKey,
    },
    Mouse {
        mouse: MouseAction,
    },
    System {
        system: SystemButton,
    },
    Plugin {
        plugin: crate::plugins::ButtonTarget,
    },
}

impl<'de> Deserialize<'de> for Target {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct TargetVisitor;

        impl<'de> serde::de::Visitor<'de> for TargetVisitor {
            type Value = Target;

            fn expecting(&self, formatter: &mut std::fmt::Formatter) -> std::fmt::Result {
                std::fmt::Display::fmt(&ValidationError::TargetSyntax, formatter)
            }

            fn visit_map<A: serde::de::MapAccess<'de>>(
                self,
                mut map: A,
            ) -> Result<Target, A::Error> {
                let Some(field) = map.next_key::<String>()? else {
                    return Err(serde::de::Error::custom(ValidationError::EmptyTarget));
                };
                // 直接读取具体枚举，保留键名n等值的类型提示，避免untagged缓存转换。
                let target = match field.as_str() {
                    "gamepad" => Target::Gamepad {
                        gamepad: map.next_value()?,
                    },
                    "keyboard" => Target::Keyboard {
                        keyboard: map.next_value()?,
                    },
                    "mouse" => Target::Mouse {
                        mouse: map.next_value()?,
                    },
                    "system" => Target::System {
                        system: map.next_value()?,
                    },
                    "plugin" => Target::Plugin {
                        plugin: map.next_value()?,
                    },
                    _ => {
                        return Err(serde::de::Error::custom(ValidationError::UnknownTarget(
                            field,
                        )));
                    }
                };
                if map.next_key::<serde::de::IgnoredAny>()?.is_some() {
                    return Err(serde::de::Error::custom(ValidationError::SingleTarget));
                }
                Ok(target)
            }
        }

        deserializer.deserialize_map(TargetVisitor)
    }
}

impl Target {
    pub fn is_supported_by(&self, output: OutputKind) -> bool {
        match self {
            Self::Gamepad { gamepad } => output.output_buttons().contains(gamepad),
            _ => true,
        }
    }

    /// 共享层检查输出能力；设备配置无需判断其它设备的目标类型。
    pub(crate) fn validate_for_device(
        &self,
        device: &DeviceDefinition,
        role: TargetRole,
    ) -> io::Result<()> {
        let Self::Gamepad { gamepad: button } = self else {
            return Ok(());
        };
        if !device.supports_output_button(*button) {
            return Err(ValidationError::UnsupportedTarget {
                device: device.name,
                role,
                button: *button,
            }
            .into());
        }
        Ok(())
    }
}
