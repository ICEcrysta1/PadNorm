//! SDL 控件与 PadNorm 抽象输入之间的转换。

#[cfg(padnorm_desktop)]
pub(super) mod sdl;
mod state;

pub(crate) use state::Input;
pub(crate) use state::RawInput;
#[cfg(any(padnorm_desktop, test))]
pub(crate) use state::Sample;
