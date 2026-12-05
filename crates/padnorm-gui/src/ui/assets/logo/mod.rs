//! 品牌标志素材。

pub(crate) mod recessed;

const PADNORM_SVG: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../branding/padnorm-logo.svg"
));
pub(crate) const PADNORM: &[u8] = PADNORM_SVG.as_bytes();
// 图形左边缘在 SVG 的 128 单位画布内缩 8 单位。
pub(crate) const PADNORM_LEFT_INSET_RATIO: f32 = 8.0 / 128.0;
