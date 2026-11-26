//! SDL 控件与 PadNorm 抽象输入之间的转换。

mod dualsense;
#[cfg(windows)]
pub(super) mod sdl;

pub(crate) use dualsense::Report;
pub(crate) use dualsense::ReportError;
pub(crate) use dualsense::decode_stick;
#[cfg(any(windows, test))]
pub(crate) use dualsense::dualsense;
