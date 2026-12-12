//! 摇杆轴的归一化及输出量化。

pub(super) use padnorm_gamepad::decode_i16;
use padnorm_plugin_api::Quantization;
use padnorm_plugin_api::StickBoundary;
use padnorm_plugin_api::StickOutput;

/// 在输出边界检查协议量化后的圆形约束。
pub(super) fn quantize<T>(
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
