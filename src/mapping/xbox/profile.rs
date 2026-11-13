//! Xbox映射YAML结构、默认值及型号能力校验。

use std::{collections::BTreeMap, io};

use serde::{Deserialize, Serialize};

use crate::{
    devices::gamepad::DeviceDefinition,
    mapping::{ButtonBinding, GamepadButton, StickConfig, TriggerConfig},
};

use super::Button;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Profile {
    pub(crate) buttons: BTreeMap<Button, ButtonBinding>,
    pub(crate) left_stick: StickConfig,
    pub(crate) right_stick: StickConfig,
    pub(crate) left_trigger: TriggerConfig,
    pub(crate) right_trigger: TriggerConfig,
}

impl Profile {
    pub(crate) fn for_device(device: &DeviceDefinition) -> Self {
        Self {
            buttons: device
                .buttons
                .iter()
                .filter_map(|button| match button {
                    GamepadButton::Xbox(button) => {
                        Some((*button, ButtonBinding::identity(*button)))
                    }
                    _ => None,
                })
                .collect(),
            left_stick: StickConfig::default(),
            right_stick: StickConfig::default(),
            left_trigger: TriggerConfig::default(),
            right_trigger: TriggerConfig::default(),
        }
    }

    #[cfg(test)]
    pub(crate) fn parse_for_device(content: &str, device: &DeviceDefinition) -> io::Result<Self> {
        let profile: Self = serde_saphyr::from_str(content).map_err(io::Error::other)?;
        profile.validate_for_device(device)?;
        Ok(profile)
    }

    pub(crate) fn validate_for_device(&self, device: &DeviceDefinition) -> io::Result<()> {
        for source in device.buttons {
            let GamepadButton::Xbox(button) = source else {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    i18n!(err_mapping_xbox_model),
                ));
            };
            let binding = self.buttons.get(button).ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::InvalidData,
                    i18n!(err_mapping_missing_xbox_button, button = button),
                )
            })?;
            binding.validate()?;
            binding
                .target
                .validate_for_device(device, i18n!(err_mapping_target_button))?;
        }
        for button in self.buttons.keys() {
            if !device.buttons.contains(&GamepadButton::Xbox(*button)) {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    i18n!(err_mapping_xbox_source, device.name, button = button),
                ));
            }
        }
        self.left_stick.validate()?;
        self.right_stick.validate()?;
        self.left_trigger.validate()?;
        self.right_trigger.validate()?;
        Ok(())
    }

    #[cfg(test)]
    pub(in crate::mapping) fn to_yaml(&self) -> io::Result<String> {
        serde_saphyr::to_string(self).map_err(io::Error::other)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mapping::dualsense::Button as DualSenseButton;

    fn device() -> &'static DeviceDefinition {
        crate::devices::gamepad::find("xbox_360").unwrap()
    }

    #[test]
    fn xbox_profiles_reject_ds_targets_and_keep_namespaces_on_roundtrip() {
        let mut profile = Profile::for_device(device());
        profile.buttons.get_mut(&Button::A).unwrap().target = Button::DpadUp.into();
        let yaml = profile.to_yaml().unwrap();
        assert_eq!(Profile::parse_for_device(&yaml, device()).unwrap(), profile);
        assert!(yaml.contains("xbox: dpad_up"));
        assert!(
            Profile::parse_for_device(&yaml.replace("xbox: dpad_up", "keyboard: w"), device())
                .is_ok()
        );
        assert!(
            Profile::parse_for_device(
                &yaml.replace("xbox: dpad_up", "xbox: a\n      mouse: left"),
                device()
            )
            .is_err()
        );
        profile.buttons.get_mut(&Button::A).unwrap().target = DualSenseButton::Cross.into();
        assert!(profile.validate_for_device(device()).is_err());
    }
}
