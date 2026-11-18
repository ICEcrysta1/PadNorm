//! 手柄大图与交互布局按型号成对加载。

pub(in crate::ui) struct GamepadArt {
    pub svg: &'static [u8],
    pub layout: &'static str,
}

impl GamepadArt {
    pub(in crate::ui) fn for_model(id: &str) -> Option<Self> {
        Some(match id {
            "dualsense_5" => Self {
                svg: include_bytes!("../assets/gamepad/PlayStation Series/dualsense_5.svg"),
                layout: include_str!("../assets/gamepad/PlayStation Series/dualsense_5.yaml"),
            },
            "dualsense_edge" => Self {
                svg: include_bytes!("../assets/gamepad/PlayStation Series/dualsense_edge.svg"),
                layout: include_str!("../assets/gamepad/PlayStation Series/dualsense_edge.yaml"),
            },
            "xbox_360" => Self {
                svg: include_bytes!("../assets/gamepad/Xbox Series/xbox_series_s.svg"),
                layout: include_str!("../assets/gamepad/Xbox Series/xbox_360.yaml"),
            },
            _ => return None,
        })
    }
}
