//! 手柄轮廓和同型号的映射布局。

pub(crate) const DUALSENSE_5_SVG: &[u8] = include_bytes!("PlayStation Series/dualsense_5.svg");
pub(crate) const DUALSENSE_5_LAYOUT: &str = include_str!("PlayStation Series/dualsense_5.yaml");

pub(crate) const DUALSENSE_EDGE_SVG: &[u8] =
    include_bytes!("PlayStation Series/dualsense_edge.svg");
pub(crate) const DUALSENSE_EDGE_LAYOUT: &str =
    include_str!("PlayStation Series/dualsense_edge.yaml");

pub(crate) const XBOX_360_SVG: &[u8] = include_bytes!("Xbox Series/xbox_series_s.svg");
pub(crate) const XBOX_360_LAYOUT: &str = include_str!("Xbox Series/xbox_360.yaml");
