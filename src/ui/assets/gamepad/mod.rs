//! 按型号配对嵌入手柄轮廓与映射布局。

pub(crate) const DUALSENSE_5: (&[u8], &str) = (
    include_bytes!("PlayStation Series/dualsense_5.svg"),
    include_str!("PlayStation Series/dualsense_5.yaml"),
);
pub(crate) const DUALSENSE_EDGE: (&[u8], &str) = (
    include_bytes!("PlayStation Series/dualsense_edge.svg"),
    include_str!("PlayStation Series/dualsense_edge.yaml"),
);
pub(crate) const XBOX_360: (&[u8], &str) = (
    include_bytes!("Xbox Series/xbox_series_s.svg"),
    include_str!("Xbox Series/xbox_360.yaml"),
);
