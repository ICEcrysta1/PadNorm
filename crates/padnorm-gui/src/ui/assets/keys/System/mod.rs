#![expect(
    clippy::definition_in_module_root,
    reason = "资源分类入口集中声明嵌入资源"
)]

use padnorm_core::mapping::SystemButton;

pub(super) fn icon(key: SystemButton) -> &'static str {
    use SystemButton::*;

    match key {
        Shift0 => include_str!("Vector/shift0.svg"),
        Shift1 => include_str!("Vector/shift1.svg"),
        Shift2 => include_str!("Vector/shift2.svg"),
        Shift3 => include_str!("Vector/shift3.svg"),
    }
}
