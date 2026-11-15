//! Xbox 家族总控：统一输入状态与连接入口，具体传输由子模块负责。

#[cfg(windows)]
mod connect;
#[cfg(windows)]
pub(crate) use connect::{Passthrough, discover};

/// 保留 Xbox 原生的有符号 16 位摇杆及两路独立 8 位扳机。
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct InputReport {
    pub(crate) buttons: u16,
    pub(crate) left_trigger: u8,
    pub(crate) right_trigger: u8,
    pub(crate) left_stick: [i16; 2],
    pub(crate) right_stick: [i16; 2],
}
