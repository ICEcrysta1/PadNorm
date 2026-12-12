//! 映射选区的控件身份与设备能力。

use std::io;

use padnorm_core::mapping::GamepadButton;
use padnorm_core::mapping::TouchpadAction;
use padnorm_core::mapping::TouchpadSide;
use padnorm_core::mapping::gamepad::Axis;
use padnorm_core::mapping::gamepad::PressSource;
use padnorm_core::mapping::gamepad::models::DeviceDefinition;
use padnorm_core::mapping::gamepad::models::InputCapabilities;
use padnorm_core::settings::profile::PluginSlot;
use serde::Deserialize;
use serde::de::IntoDeserializer;

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(in crate::ui) enum Selection {
    Button(GamepadButton),
    Touchpad(TouchpadSide),
    LeftStick,
    RightStick,
}

impl Selection {
    pub(super) fn all() -> impl Iterator<Item = Self> {
        GamepadButton::ALL
            .into_iter()
            .map(Self::Button)
            .chain([Self::LeftStick, Self::RightStick])
            .chain(TouchpadSide::ALL.map(Self::Touchpad))
    }

    pub(in crate::ui::pages::mapping) fn available(
        device: &DeviceDefinition,
        capabilities: InputCapabilities,
        split: bool,
    ) -> impl Iterator<Item = Self> {
        let regions =
            device.has_touchpad() && Self::Touchpad(TouchpadSide::Whole).is_supported(capabilities);
        Self::all().filter(move |&item| {
            item.is_supported(capabilities)
                && item.is_active(split)
                && match item {
                    Self::Button(GamepadButton::Touchpad) => !regions,
                    Self::Touchpad(_) => regions,
                    _ => true,
                }
        })
    }

    pub(in crate::ui::pages::mapping) fn is_active(self, touchpad_split: bool) -> bool {
        match self {
            Self::Touchpad(side) => side.is_active(touchpad_split),
            _ => true,
        }
    }

    pub(in crate::ui::pages::mapping) const fn axis(self) -> Option<Axis> {
        match self {
            Self::LeftStick => Some(Axis::LeftStick),
            Self::RightStick => Some(Axis::RightStick),
            Self::Button(button) => button.trigger_axis(),
            Self::Touchpad(_) => None,
        }
    }

    pub(in crate::ui::pages::mapping) fn plugin_slots(self) -> [Option<PluginSlot>; 2] {
        match self {
            Self::LeftStick | Self::RightStick => [self.axis().map(PluginSlot::Axis), None],
            Self::Button(button) => [
                Some(PluginSlot::Button(button.into())),
                button.trigger_axis().map(PluginSlot::Axis),
            ],
            Self::Touchpad(side) => TouchpadAction::ALL
                .map(|action| Some(PluginSlot::Button(PressSource::Touchpad(side, action)))),
        }
    }

    pub(in crate::ui::pages::mapping) fn is_supported(
        self,
        capabilities: InputCapabilities,
    ) -> bool {
        match self {
            Self::Button(button) => capabilities.supports(button.into()),
            Self::Touchpad(side) => {
                capabilities.supports(PressSource::Touchpad(side, TouchpadAction::Touch))
            }
            Self::LeftStick | Self::RightStick => {
                self.axis().is_some_and(|axis| capabilities.has_axis(axis))
            }
        }
    }

    pub(in crate::ui::pages::mapping) fn is_face_button(self) -> bool {
        matches!(
            self,
            Self::Button(
                GamepadButton::South
                    | GamepadButton::East
                    | GamepadButton::West
                    | GamepadButton::North
            )
        )
    }

    pub(in crate::ui::pages::mapping) fn parse(name: &str) -> io::Result<Self> {
        let selection: Result<Self, serde::de::value::Error> = match name {
            "left_stick" => Ok(Self::LeftStick),
            "right_stick" => Ok(Self::RightStick),
            "touchpad_whole" => Ok(Self::Touchpad(TouchpadSide::Whole)),
            "touchpad_left" => Ok(Self::Touchpad(TouchpadSide::Left)),
            "touchpad_right" => Ok(Self::Touchpad(TouchpadSide::Right)),
            "left_stick_press" => Ok(Self::Button(GamepadButton::LeftStick)),
            "right_stick_press" => Ok(Self::Button(GamepadButton::RightStick)),
            _ => GamepadButton::deserialize(name.into_deserializer()).map(Self::Button),
        };
        selection.map_err(io::Error::other)
    }
}
