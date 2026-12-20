//! 映射选区的控件名称和图标。

use iced_controls::render::svg_renderer as svg;
use padnorm_core::mapping::gamepad::models::DeviceDefinition;
use padnorm_core::mapping::gamepad::models::InputCapabilities;
use padnorm_i18n::message;

use super::super::Selection;
use crate::assets::keys::button_label;
use crate::assets::keys::recolor_icon;
use crate::assets::keys::touchpad_label;
use crate::assets::keys::visuals;
use crate::ui::app::theme::Palette;

impl Selection {
    pub(super) fn label(
        self,
        device: &DeviceDefinition,
        capabilities: InputCapabilities,
    ) -> &'static str {
        match self {
            Self::Button(button) => button_label(button, device),
            Self::Touchpad(region) => touchpad_label(region, capabilities),
            Self::LeftStick => message::gamepad_left_stick(),
            Self::RightStick => message::gamepad_right_stick(),
        }
    }

    pub(super) fn icon(self, palette: Palette, device: &DeviceDefinition) -> svg::Handle {
        let icons = visuals(device);
        let source = match self {
            Self::Button(button) => icons.button(button),
            Self::Touchpad(region) => icons.touchpad(region),
            Self::LeftStick => icons.left_stick,
            Self::RightStick => icons.right_stick,
        };
        recolor_icon(source, palette.mapping_icon_foreground)
    }
}

#[cfg(test)]
#[path = "../../../../../tests/src/ui/pages/mapping/view/icons_test.rs"]
mod tests;
