//! Xbox 360 协议报告编码与原生输出入口。

#[cfg(windows)]
mod native;
mod report;

#[cfg(windows)]
pub(crate) use native::NativeDevice;
pub(crate) use report::OutputReport;
#[cfg(test)]
pub(crate) use report::decode_i16;
#[cfg(test)]
pub(crate) use report::encode_position;
#[cfg(test)]
pub(crate) use report::mask;
