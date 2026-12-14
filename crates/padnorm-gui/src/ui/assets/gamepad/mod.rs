//! 按型号配对嵌入手柄轮廓与映射布局。

#![expect(
    clippy::definition_in_module_root,
    reason = "资源分类入口集中声明嵌入资源"
)]

pub(crate) const DUALSENSE: (&[u8], &str) = (
    include_bytes!("PlayStation Series/dualsense.svg"),
    include_str!("PlayStation Series/dualsense.yaml"),
);
pub(crate) const DUALSENSE_EDGE: (&[u8], &str) = (
    include_bytes!("PlayStation Series/dualsense_edge.svg"),
    include_str!("PlayStation Series/dualsense_edge.yaml"),
);
pub(crate) const DUALSHOCK_4: (&[u8], &str) = (
    include_bytes!("PlayStation Series/dualshock_4.svg"),
    include_str!("PlayStation Series/dualshock_4.yaml"),
);
pub(crate) const NINTENDO_SWITCH_PRO: (&[u8], &str) = (
    include_bytes!("Nintendo Switch/nintendo_switch_pro.svg"),
    include_str!("Nintendo Switch/nintendo_switch_pro.yaml"),
);
pub(crate) const NINTENDO_SWITCH_2_PRO: (&[u8], &str) = (
    include_bytes!("Nintendo Switch/nintendo_switch_2_pro.svg"),
    include_str!("Nintendo Switch/nintendo_switch_2_pro.yaml"),
);
pub(crate) const STEAM_CONTROLLER: (&[u8], &str) = (
    include_bytes!("Steam Controller/steam_controller.svg"),
    include_str!("Steam Controller/steam_controller.yaml"),
);
pub(crate) const XBOX_SERIES_S: (&[u8], &str) = (
    include_bytes!("Xbox Series/xbox_series_s.svg"),
    include_str!("Xbox Series/xbox_series_s.yaml"),
);
