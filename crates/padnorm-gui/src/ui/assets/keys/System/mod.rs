#![expect(
    clippy::definition_in_module_root,
    reason = "资源分类入口集中声明嵌入资源"
)]

use padnorm_core::mapping::SystemButton;

pub(super) const SHIFT: [&str; SystemButton::ALL.len()] = [
    include_str!("Vector/shift0.svg"),
    include_str!("Vector/shift1.svg"),
    include_str!("Vector/shift2.svg"),
    include_str!("Vector/shift3.svg"),
];
