//! 映射选区的控件身份与设备能力。

use std::io;

use padnorm_core::mapping::GamepadButton;
use padnorm_core::mapping::TouchpadAction;
use padnorm_core::mapping::TouchpadId;
use padnorm_core::mapping::TouchpadRegion;
use padnorm_core::mapping::TouchpadSide;
use padnorm_core::mapping::Touchpads;
use padnorm_core::mapping::gamepad::Axis;
use padnorm_core::mapping::gamepad::PressSource;
use padnorm_core::mapping::gamepad::models::InputCapabilities;
use padnorm_core::settings::profile::PluginSlot;
use serde::Deserialize;
use serde::de::IntoDeserializer;

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(in crate::ui) enum Selection {
    Button(GamepadButton),
    Touchpad(TouchpadRegion),
    LeftStick,
    RightStick,
}

impl From<PressSource> for Selection {
    fn from(source: PressSource) -> Self {
        match source {
            PressSource::Button(button) => Self::Button(button),
            PressSource::Touchpad(region, _) => Self::Touchpad(region),
        }
    }
}

impl Selection {
    pub(super) fn all() -> impl Iterator<Item = Self> {
        GamepadButton::ALL
            .into_iter()
            .map(Self::Button)
            .chain([Self::LeftStick, Self::RightStick])
            .chain(
                TouchpadId::ALL
                    .into_iter()
                    .flat_map(|id| TouchpadSide::ALL.map(|side| Self::Touchpad(id.region(side)))),
            )
    }

    pub(in crate::ui::pages::mapping) fn available(
        capabilities: InputCapabilities,
        split: Touchpads<bool>,
    ) -> impl Iterator<Item = Self> {
        Self::all().filter(move |item| item.is_supported(capabilities) && item.is_active(split))
    }

    pub(in crate::ui::pages::mapping) fn is_active(self, touchpad_split: Touchpads<bool>) -> bool {
        match self {
            Self::Touchpad(region) => region.is_active(touchpad_split),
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

    pub(super) fn plugin_slots(self) -> impl Iterator<Item = PluginSlot> {
        match self {
            Self::LeftStick | Self::RightStick => [self.axis().map(PluginSlot::Axis), None],
            Self::Button(button) => [
                Some(PluginSlot::Button(button.into())),
                button.trigger_axis().map(PluginSlot::Axis),
            ],
            Self::Touchpad(region) => TouchpadAction::ALL
                .map(|action| Some(PluginSlot::Button(PressSource::Touchpad(region, action)))),
        }
        .into_iter()
        .flatten()
    }

    pub(in crate::ui::pages::mapping) fn supported_slots(
        self,
        capabilities: InputCapabilities,
    ) -> impl Iterator<Item = PluginSlot> {
        self.plugin_slots().filter(move |slot| match *slot {
            PluginSlot::Button(source) => capabilities.supports(source),
            PluginSlot::Axis(axis) => capabilities.has_axis(axis),
        })
    }

    pub(in crate::ui::pages::mapping) fn is_supported(
        self,
        capabilities: InputCapabilities,
    ) -> bool {
        match self {
            Self::Button(button) => capabilities.supports(button.into()),
            Self::Touchpad(region) => capabilities.touchpad(region.pad).fingers > 0,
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
        if let Some((board, zone)) = name
            .strip_prefix("touchpad_")
            .and_then(|s| s.split_once('_'))
            && let Some(id) = TouchpadId::ALL.into_iter().find(|id| id.name() == board)
            && let Some(side) = TouchpadSide::ALL
                .into_iter()
                .find(|side| side.name() == zone)
        {
            return Ok(Self::Touchpad(id.region(side)));
        }
        let selection: Result<Self, serde::de::value::Error> = match name {
            "left_stick" => Ok(Self::LeftStick),
            "right_stick" => Ok(Self::RightStick),
            "left_stick_press" => Ok(Self::Button(GamepadButton::LeftStick)),
            "right_stick_press" => Ok(Self::Button(GamepadButton::RightStick)),
            _ => GamepadButton::deserialize(name.into_deserializer()).map(Self::Button),
        };
        selection.map_err(io::Error::other)
    }
}
