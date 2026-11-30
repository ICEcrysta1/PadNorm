//! 抽象手柄状态到各原生协议的编码与虚拟输出。

#[cfg(any(windows, test))]
pub(crate) mod dualsense;
mod quantization;
#[cfg(windows)]
pub(crate) mod viiper;
pub(crate) mod xbox;

use quantization::quantize;

#[cfg(test)]
#[path = "../../../../tests/src/mapping/gamepad/outputs/mod_test.rs"]
pub(crate) mod tests;
