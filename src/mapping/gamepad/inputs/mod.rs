//! SDL 控件与 PadNorm 抽象输入之间的转换。

#[cfg(windows)]
pub(super) mod sdl;

#[cfg(any(windows, test))]
#[derive(Clone, Copy, Default)]
pub(crate) struct Sample {
    pub input: super::Input,
    pub contacts: [Option<[f32; 2]>; 2],
    pub gyro: [f32; 3],
    pub accel: [f32; 3],
}
