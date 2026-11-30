//! DualSense 协议状态编码与原生输出入口。

mod encoding;
#[cfg(padnorm_desktop)]
mod native;

#[cfg(test)]
pub(crate) use encoding::decode_stick;
#[cfg(test)]
pub(crate) use encoding::encode_position;
pub(crate) use encoding::from_mapped;
#[cfg(padnorm_desktop)]
pub(crate) use native::NativeDevice;
