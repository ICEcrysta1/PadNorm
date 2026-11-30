//! Xbox 360 协议报告编码与原生输出入口。

mod encoding;
#[cfg(windows)]
mod native;

pub(crate) use encoding::OutputReport;
#[cfg(test)]
pub(crate) use encoding::decode_i16;
#[cfg(test)]
pub(crate) use encoding::encode_position;
#[cfg(test)]
pub(crate) use encoding::mask;
#[cfg(windows)]
pub(crate) use native::NativeDevice;
