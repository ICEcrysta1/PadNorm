//! SDL 控件与 PadNorm 抽象输入之间的转换。

#[cfg(windows)]
pub(super) mod sdl;
mod state;

pub(crate) use state::Input;
pub(crate) use state::RawInput;
#[cfg(any(windows, test))]
pub(crate) use state::Sample;
