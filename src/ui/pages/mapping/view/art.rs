//! 手柄大图与交互布局按型号成对加载。

use crate::assets::gamepad;

pub(in crate::ui) struct GamepadArt {
    pub svg: &'static [u8],
    pub layout: &'static str,
}

impl GamepadArt {
    pub(in crate::ui) fn for_model(id: &str) -> Option<Self> {
        let (svg, layout) = match id {
            "dualsense_5" => gamepad::DUALSENSE_5,
            "dualsense_edge" => gamepad::DUALSENSE_EDGE,
            "xbox_360" => gamepad::XBOX_360,
            _ => return None,
        };
        Some(Self { svg, layout })
    }
}

#[cfg(test)]
#[path = "../../../../../tests/src/ui/pages/mapping/view/art_test.rs"]
mod tests;
