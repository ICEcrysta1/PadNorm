//! 抽象手柄状态到各原生协议的编码与虚拟输出。

#[cfg(any(padnorm_desktop, test))]
pub(crate) mod dualsense;
mod quantization;
#[cfg(padnorm_desktop)]
pub(crate) mod viiper;
pub(crate) mod xbox;

use quantization::quantize;
#[cfg(padnorm_desktop)]
pub(super) use viiper::Endpoint;

#[cfg(test)]
#[path = "../../../../tests/src/mapping/gamepad/outputs/mod_test.rs"]
pub(crate) mod tests;
