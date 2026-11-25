//! SDL 控件与 PadNorm 抽象输入之间的转换。

mod dualsense;
#[cfg(windows)]
pub(super) mod sdl;

#[cfg(any(windows, test))]
pub(crate) use dualsense::dualsense;
pub(crate) use dualsense::{Report, ReportError, decode_stick};
