//! 映射目标共用的图标查找和设备回退规则。

use std::collections::BTreeMap;

use iced_controls::graphics::Icon;
use iced_controls::render::image;
use iced_controls::style::Color;
use padnorm_core::mapping::GamepadButton;
use padnorm_core::mapping::Target;
use padnorm_core::mapping::gamepad::models::DeviceDefinition;
use padnorm_core::mapping::gamepad::models::OutputKind;
use padnorm_core::plugins::ButtonTarget;

use super::super::button_icon;
use super::keyboard_mouse;
use super::super::recolor_icon;
use super::system;
use crate::assets::navigation;

pub(crate) type PluginButtonIcons = BTreeMap<ButtonTarget, image::Handle>;

/// 切换输出后保留旧绑定。输出没有对应按键时，沿用实体手柄的图标和名称。
pub(crate) fn button_model(
    button: GamepadButton,
    output: OutputKind,
    device: &DeviceDefinition,
) -> &DeviceDefinition {
    if output.supports_button(button) && output != device.default_output {
        output.model()
    } else {
        device
    }
}

pub(crate) fn target_icon(
    foreground: Color,
    target: &Target,
    output: OutputKind,
    device: &DeviceDefinition,
    icons: &PluginButtonIcons,
) -> Icon {
    let mapping_svg = |source| recolor_icon(source, foreground);
    let icon = match target {
        Target::Gamepad { gamepad } => {
            button_icon(*gamepad, button_model(*gamepad, output, device), foreground)
        }
        Target::Keyboard { keyboard } => mapping_svg(keyboard_mouse::keyboard(*keyboard)),
        Target::Mouse { mouse } => mapping_svg(keyboard_mouse::mouse(*mouse)),
        Target::System { system } => mapping_svg(system::icon(*system)),
        Target::Plugin { plugin } => {
            if let Some(icon) = icons.get(plugin) {
                return Icon::Png(icon.clone());
            }
            mapping_svg(navigation::PLUGIN)
        }
    };
    icon.into()
}
