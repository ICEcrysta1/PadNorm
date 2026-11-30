//! DualSense 协议状态编码与原生输出入口。

mod encoding;
#[cfg(windows)]
mod native;

pub(crate) use encoding::DeviceState;
#[cfg(test)]
pub(crate) use encoding::decode_stick;
#[cfg(test)]
pub(crate) use encoding::encode_position;
#[cfg(windows)]
pub(crate) use native::NativeDevice;
