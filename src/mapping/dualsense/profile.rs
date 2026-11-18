//! DS映射YAML结构、默认值及型号能力校验。

use std::{collections::BTreeMap, io};

use serde::{Deserialize, Serialize};

use crate::{
    devices::gamepad::DeviceDefinition,
    mapping::{ButtonBinding, StickConfig, TriggerConfig},
};

use super::{TouchpadConfig, buttons::Button};
use crate::mapping::PluginOverrides;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Profile {
    pub(crate) buttons: BTreeMap<Button, ButtonBinding>,
    pub(crate) left_stick: StickConfig,
    pub(crate) right_stick: StickConfig,
    pub(crate) left_trigger: TriggerConfig,
    pub(crate) right_trigger: TriggerConfig,
    pub(crate) touchpad: TouchpadConfig,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) plugin_config: PluginOverrides,
}

impl Profile {
    pub(crate) fn for_device(device: &DeviceDefinition) -> Self {
        Self {
            buttons: device
                .buttons
                .iter()
                .filter_map(|button| match button {
                    crate::mapping::GamepadButton::DualSense(button) => Some(*button),
                    _ => None,
                })
                .filter(|button| *button != Button::TouchpadClick)
                .map(|button| (button, ButtonBinding::identity(button)))
                .collect(),
            left_stick: StickConfig::default(),
            right_stick: StickConfig::default(),
            left_trigger: TriggerConfig::default(),
            right_trigger: TriggerConfig::default(),
            touchpad: TouchpadConfig::default(),
            plugin_config: BTreeMap::new(),
        }
    }

    pub(crate) fn validate_for_device(&self, device: &DeviceDefinition) -> io::Result<()> {
        for button in device
            .buttons
            .iter()
            .filter_map(|button| match button {
                crate::mapping::GamepadButton::DualSense(button) => Some(button),
                _ => None,
            })
            .filter(|button| **button != Button::TouchpadClick)
        {
            let binding = self.buttons.get(button).ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::InvalidData,
                    i18n!(err_mapping_missing_button, button = button),
                )
            })?;
            binding.validate()?;
            binding
                .target
                .validate_for_device(device, i18n!(err_mapping_target_button))?;
        }
        for button in self.buttons.keys() {
            if *button == Button::TouchpadClick
                || !device
                    .buttons
                    .contains(&crate::mapping::GamepadButton::DualSense(*button))
            {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    i18n!(err_mapping_source_button, device.name, button = button),
                ));
            }
        }
        for binding in self.touchpad.bindings().into_iter().flatten() {
            binding.validate()?;
            binding
                .target
                .validate_for_device(device, i18n!(err_mapping_touchpad_target))?;
        }
        self.left_stick.validate()?;
        self.right_stick.validate()?;
        self.left_trigger.validate()?;
        self.right_trigger.validate()?;
        Ok(())
    }

    pub(in crate::mapping) fn bindings(&self) -> [ButtonBinding; Button::COUNT] {
        // 型号未声明的字段保持原位透传，例如标准 DualSense 的四个 Edge 保留位。
        Button::ALL.map(|button| {
            self.buttons
                .get(&button)
                .copied()
                .unwrap_or_else(|| ButtonBinding::identity(button))
        })
    }
}

#[cfg(test)]
#[path = "../../../tests/src/mapping/dualsense/profile_test.rs"]
mod tests;
