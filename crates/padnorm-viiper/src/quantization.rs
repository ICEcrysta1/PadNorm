//! 各虚拟协议按实际摇杆位宽量化，使用有符号的中心偏移表示。

use padnorm_plugin_api::Quantization;
use padnorm_plugin_api::StickBoundary;
use padnorm_plugin_api::StickOutput;

/// 正负方向的最大行程相差一个刻度。先量化，再检查圆形边界。
pub(super) fn quantize<const BITS: u32>(output: StickOutput) -> [i32; 2] {
    let half = f64::from(1_u32 << (BITS - 1));
    let scale = |value: f64| if value < 0.0 { half } else { half - 1.0 };
    let offsets = output
        .position
        .map(|value| value.clamp(-1.0, 1.0) * scale(value));
    if output.quantization == Quantization::TowardCenter {
        return offsets.map(|value| value as i32);
    }
    let rounded = offsets.map(f64::round);
    if output.boundary == StickBoundary::Circle {
        let [x, y] = rounded.map(|value| value / scale(value));
        if x.hypot(y) > 1.0 {
            return offsets.map(|value| value as i32);
        }
    }
    rounded.map(|value| value as i32)
}
