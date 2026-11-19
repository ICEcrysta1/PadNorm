//! SDL 控件与 PadNorm 抽象输入之间的转换。

mod dualsense;
#[cfg(windows)]
pub(super) mod sdl;

pub(crate) use dualsense::dualsense;
