//! 映射选区的控件名称和图标。

use iced_controls::graphics::Icon;
use iced_controls::render::svg_renderer as svg;
use iced_controls::style::Color;
use padnorm_core::mapping::gamepad::models::DeviceDefinition;
use padnorm_core::mapping::gamepad::models::InputCapabilities;
use padnorm_core::mapping::gamepad::models::OutputKind;
use padnorm_i18n::message;

use super::super::Selection;
use super::layout::Editor;
use crate::assets::keys::PluginButtonIcons;
use crate::assets::keys::button_label;
use crate::assets::keys::recolor_icon;
use crate::assets::keys::target_icon;
use crate::assets::keys::touchpad_label;
use crate::assets::keys::visuals;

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

    pub(super) fn icon(self, foreground: Color, device: &DeviceDefinition) -> svg::Handle {
        let icons = visuals(device);
        let source = match self {
            Self::Button(button) => icons.button(button),
            Self::Touchpad(region) => icons.touchpad(region),
            Self::LeftStick => icons.left_stick,
            Self::RightStick => icons.right_stick,
        };
        recolor_icon(source, foreground)
    }

    pub(super) fn mapped_icon(
        self,
        foreground: Color,
        editor: &Editor<'_>,
        icons: &PluginButtonIcons,
    ) -> Icon {
        let device = editor.device;
        let output = editor.draft.output;
        let binding = match self {
            Self::Button(button) => editor.draft.layers[editor.layer].binding(button),
            // 轻触优先于按压。映射回触摸板自身时，继续查找其他目标。
            Self::Touchpad(_) => editor.bindings(self).find_map(|(source, binding)| {
                binding.filter(|binding| binding.target != source.output_button().into())
            }),
            Self::LeftStick | Self::RightStick => {
                return self
                    .icon(foreground, output.map_or(device, OutputKind::model))
                    .into();
            }
        };
        match binding {
            Some(binding) => target_icon(foreground, &binding.target, output, device, icons),
            None => self.icon(foreground, device).into(),
        }
    }
}

#[cfg(test)]
#[path = "../../../../../tests/src/ui/pages/mapping/view/icons_test.rs"]
mod tests;
