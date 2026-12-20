//! 品牌标志素材。

#![expect(
    clippy::definition_in_module_root,
    reason = "资源分类入口集中声明嵌入资源"
)]

pub(crate) const PADNORM: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../branding/padnorm-logo.svg"
));
