#![expect(
    clippy::definition_in_module_root,
    reason = "资源分类入口集中声明嵌入资源"
)]

pub(crate) const SHIFT0: &str = include_str!("Vector/shift0.svg");
pub(crate) const SHIFT1: &str = include_str!("Vector/shift1.svg");
pub(crate) const SHIFT2: &str = include_str!("Vector/shift2.svg");
pub(crate) const SHIFT3: &str = include_str!("Vector/shift3.svg");
