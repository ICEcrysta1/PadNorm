//! DualSense 协议状态编码与原生输出入口。

#[cfg(windows)]
mod native;
mod state;

#[cfg(windows)]
pub(crate) use native::NativeDevice;
pub(crate) use state::DeviceState;
#[cfg(test)]
pub(crate) use state::decode_stick;
#[cfg(test)]
pub(crate) use state::encode_position;
