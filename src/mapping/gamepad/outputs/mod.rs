//! 抽象手柄状态到各原生协议的编码与虚拟输出。

pub(crate) mod dualsense;
#[cfg(windows)]
pub(crate) mod viiper;
pub(crate) mod xbox;

use padnorm_plugin_api::{Quantization, StickBoundary, StickOutput};

use super::{GamepadButton, device::models::DeviceKind, reports};

pub(crate) fn buttons(kind: DeviceKind) -> &'static [GamepadButton] {
    match kind {
        DeviceKind::DualSense5 => reports::dualsense::STANDARD_BUTTONS,
        DeviceKind::DualSenseEdge => &GamepadButton::ALL,
        DeviceKind::Xbox360 => reports::xbox::BUTTONS,
    }
}

/// 在输出边界检查协议量化后的圆形约束。
fn quantize<T>(
    output: StickOutput,
    encode: impl Fn([f64; 2], bool) -> T,
    decode: impl Fn(&T) -> [f64; 2],
) -> T {
    let encoded = encode(
        output.position,
        output.quantization == Quantization::TowardCenter,
    );
    if output.boundary == StickBoundary::Circle {
        let [x, y] = decode(&encoded);
        if x.hypot(y) > 1.0 {
            return encode(output.position, true);
        }
    }
    encoded
}
