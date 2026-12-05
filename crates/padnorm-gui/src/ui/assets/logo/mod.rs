//! 品牌标志素材。

pub(crate) const PADNORM: &[u8] = include_bytes!("padnorm-logo.svg");
// 图形左边缘在 SVG 的 128 单位画布内缩 8 单位。
pub(crate) const PADNORM_LEFT_INSET_RATIO: f32 = 8.0 / 128.0;
