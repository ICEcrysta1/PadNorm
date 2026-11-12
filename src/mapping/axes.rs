//! 手柄摇杆与扳机的死区、曲线及触发状态，保留各协议坐标精度。

use std::{io, time::Duration};

use padnorm_plugin_api::{
    Processor, Quantization, StickBoundary, StickContribution, StickInput, StickMix, StickOutput,
};
use serde::{Deserialize, Serialize};

use super::NumberParameter;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Curve {
    #[default]
    Linear,
    EaseIn,
    EaseOut,
}

impl Curve {
    fn apply(self, value: f64) -> f64 {
        match self {
            Self::Linear => value,
            Self::EaseIn => value * value,
            Self::EaseOut => value.sqrt(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct StickConfig {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plugin: Option<crate::plugins::StickTarget>,
    /// 摇杆离中心的径向距离百分比；死区内两个轴一起归零。
    pub inner_deadzone: f64,
    /// 达到满幅输出所需的行程百分比，并非裁掉的百分比。
    pub outer_deadzone: f64,
    pub curve: Curve,
    pub sensitivity: f64,
    pub invert_y: bool,
    pub circular: bool,
}

impl Default for StickConfig {
    fn default() -> Self {
        Self {
            plugin: None,
            inner_deadzone: 0.0,
            outer_deadzone: 100.0,
            curve: Curve::Linear,
            sensitivity: 1.0,
            invert_y: false,
            circular: false,
        }
    }
}

impl StickConfig {
    pub(crate) const NUMBER_PARAMETERS: [NumberParameter<Self>; 3] = [
        NumberParameter {
            label: || i18n!(inner_deadzone),
            step: 1.0,
            display: percent,
            value: |config| Some(config.inner_deadzone),
            range: |_| 0.0..=100.0,
            write: |config, value| {
                config.inner_deadzone = edit_deadzone(value, config.outer_deadzone, true);
            },
        },
        NumberParameter {
            label: || i18n!(outer_deadzone),
            step: 1.0,
            display: percent,
            value: |config| Some(config.outer_deadzone),
            range: |_| 0.0..=100.0,
            write: |config, value| {
                config.outer_deadzone = edit_deadzone(value, config.inner_deadzone, false);
            },
        },
        NumberParameter {
            label: || i18n!(sensitivity),
            step: 0.01,
            display: |value| format!("{value:.2}×"),
            value: |config| Some(config.sensitivity),
            range: |config| 0.0..=config.sensitivity.min(f64::from(f32::MAX)).max(2.0),
            write: |config, value| {
                config.sensitivity = (value.max(0.01) * 100.0).round() / 100.0;
            },
        },
    ];

    pub fn validate(&self) -> io::Result<()> {
        BuiltinStick::validate_config(self)
    }

    /// 采样正向径向响应，复用实际摇杆处理；协议整数的最终量化不参与绘图。
    pub(crate) fn response_curve(&self) -> Vec<[f64; 2]> {
        (0..=u8::MAX)
            .map(|value| {
                let position = f64::from(value) / 255.0;
                let output = BuiltinStick.process(
                    StickInput {
                        position: [position, 0.0],
                    },
                    self,
                    Duration::ZERO,
                );
                [position, output.position[0]]
            })
            .collect()
    }

    /// 死区与曲线作用于整体半径，统一缩放两个分量，保持原方向。
    #[cfg(test)]
    pub(crate) fn apply_u8(&self, position: [u8; 2]) -> [u8; 2] {
        self.apply_u8_with_plugin(position, StickContribution::default())
    }

    pub(crate) fn apply_u8_with_plugin(
        &self,
        position: [u8; 2],
        contribution: StickContribution,
    ) -> [u8; 2] {
        self.apply(
            position,
            contribution,
            |position| {
                let [x, y] = position.map(decode_stick);
                [x, -y]
            },
            |[x, y], inward| [x, -y].map(|value| encode_stick(value, inward)),
        )
    }

    /// Xbox 坐标直接按有符号16位编解码，不经过DS的8位量化。
    pub(crate) fn apply_i16_with_plugin(
        &self,
        position: [i16; 2],
        contribution: StickContribution,
    ) -> [i16; 2] {
        self.apply(
            position,
            contribution,
            |position| position.map(decode_i16),
            |position, inward| position.map(|value| encode_i16(value, inward)),
        )
    }

    fn apply<T: Copy>(
        &self,
        position: [T; 2],
        contribution: StickContribution,
        decode: fn([T; 2]) -> [f64; 2],
        encode: fn([f64; 2], bool) -> [T; 2],
    ) -> [T; 2] {
        let mut output = match contribution.mix {
            StickMix::Add => {
                let mut output = BuiltinStick.process(
                    StickInput {
                        position: decode(position),
                    },
                    self,
                    Duration::ZERO,
                );
                output.position = std::array::from_fn(|index| {
                    output.position[index] + contribution.position[index]
                });
                output
            }
            StickMix::Replace => StickOutput {
                position: contribution.position,
                boundary: if self.circular {
                    StickBoundary::Circle
                } else {
                    StickBoundary::Square
                },
                quantization: Quantization::Nearest,
            },
        };
        output.position = output.position.map(|value| {
            if value.is_finite() {
                if output.boundary == StickBoundary::Square {
                    value.clamp(-1.0, 1.0)
                } else {
                    value
                }
            } else {
                0.0
            }
        });
        if output.boundary == StickBoundary::Circle {
            let radius = output.position[0].hypot(output.position[1]);
            if radius > 1.0 {
                output.position = output.position.map(|value| value / radius);
                output.quantization = Quantization::TowardCenter;
            }
        }
        let inward = output.quantization == Quantization::TowardCenter;
        let encoded = encode(output.position, inward);
        if output.boundary == StickBoundary::Circle {
            let [x, y] = decode(encoded);
            if x.hypot(y) > 1.0 {
                return encode(output.position, true);
            }
        }
        encoded
    }
}

/// 内置摇杆与第三方处理器使用相同契约，协议坐标量化仍由核心负责。
#[derive(Default)]
pub(crate) struct BuiltinStick;

impl Processor for BuiltinStick {
    const ID: &'static str = "builtin_stick";
    const NAME: &'static str = "内置摇杆";

    type Config = StickConfig;
    type Input = StickInput;
    type Output = StickOutput;

    fn validate_config(config: &StickConfig) -> io::Result<()> {
        validate_deadzones(config.inner_deadzone, config.outer_deadzone)?;
        if !config.sensitivity.is_finite() || config.sensitivity <= 0.0 {
            return Err(invalid("sensitivity 必须为有限的正数"));
        }
        Ok(())
    }

    fn process(
        &mut self,
        input: Self::Input,
        config: &Self::Config,
        _now: Duration,
    ) -> Self::Output {
        let input = input.position;
        let boundary = if config.circular {
            StickBoundary::Circle
        } else {
            StickBoundary::Square
        };
        let radius = input[0].hypot(input[1]);
        if radius == 0.0 {
            return StickOutput {
                position: input,
                boundary,
                quantization: Quantization::Nearest,
            };
        }
        // 曲线的100%是单位圆半径；原始方形角落超出圆的行程连续保留，
        // 使默认配置逐字节直通，只有启用 circular 才收回单位圆。
        let magnitude = response(
            radius.min(1.0),
            config.inner_deadzone,
            config.outer_deadzone,
            config.curve,
        ) + (radius - 1.0).max(0.0);
        // 到达轴边界时整向量一起停止放大，不能各自截断而改变方向。
        let gain =
            (magnitude * config.sensitivity / radius).min(1.0 / input[0].abs().max(input[1].abs()));
        let mut output = input.map(|value| value * gain);
        if config.invert_y {
            output[1] = -output[1];
        }
        let radius = output[0].hypot(output[1]);
        let clipped = config.circular && radius > 1.0;
        if clipped {
            output = output.map(|value| value / radius);
        }
        StickOutput {
            position: output,
            boundary,
            quantization: if clipped {
                Quantization::TowardCenter
            } else {
                Quantization::Nearest
            },
        }
    }

    fn reset(&mut self, _baseline: Self::Input) {}
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum TriggerOutput {
    #[default]
    Analog,
    Digital,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct TriggerConfig {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plugin: Option<crate::plugins::TriggerTarget>,
    pub inner_deadzone: f64,
    pub outer_deadzone: f64,
    pub curve: Curve,
    /// 校准死区与曲线后的触发行程百分比；null 保留实体报告的按下位。
    pub actuation: Option<f64>,
    pub quick_trigger: bool,
    pub output_mode: TriggerOutput,
}

impl Default for TriggerConfig {
    fn default() -> Self {
        Self {
            plugin: None,
            inner_deadzone: 0.0,
            outer_deadzone: 100.0,
            curve: Curve::Linear,
            actuation: None,
            quick_trigger: false,
            output_mode: TriggerOutput::Analog,
        }
    }
}

impl TriggerConfig {
    pub(crate) const NUMBER_PARAMETERS: [NumberParameter<Self>; 3] = [
        NumberParameter {
            label: || i18n!(start_deadzone),
            step: 1.0,
            display: percent,
            value: |config| Some(config.inner_deadzone),
            range: |_| 0.0..=100.0,
            write: |config, value| {
                config.inner_deadzone = edit_deadzone(value, config.outer_deadzone, true);
            },
        },
        NumberParameter {
            label: || i18n!(end_range),
            step: 1.0,
            display: percent,
            value: |config| Some(config.outer_deadzone),
            range: |_| 0.0..=100.0,
            write: |config, value| {
                config.outer_deadzone = edit_deadzone(value, config.inner_deadzone, false);
            },
        },
        NumberParameter {
            label: || i18n!(actuation),
            step: 1.0,
            display: percent,
            value: |config| config.actuation,
            range: |_| 0.0..=100.0,
            write: |config, value| config.actuation = Some(value),
        },
    ];

    pub fn validate(&self) -> io::Result<()> {
        validate_deadzones(self.inner_deadzone, self.outer_deadzone)?;
        if let Some(actuation) = self.actuation
            && (!actuation.is_finite() || !(0.0..=100.0).contains(&actuation))
        {
            return Err(invalid("actuation 必须是 0..=100 的有限百分比或 null"));
        }
        Ok(())
    }

    /// 从释放到压下依次采样实际输出；原生按下位未知时不推测数字响应。
    pub(crate) fn response_curve(&self, native_threshold: Option<u8>) -> Option<Vec<[f64; 2]>> {
        if self.output_mode == TriggerOutput::Digital
            && self.actuation.is_none()
            && native_threshold.is_none()
        {
            return None;
        }
        let mut state = TriggerState::default();
        Some(
            (0..=u8::MAX)
                .map(|value| {
                    let pressed = native_threshold.is_some_and(|threshold| value > threshold);
                    let (output, _) = state.process(self, value, pressed);
                    [f64::from(value) / 255.0, f64::from(output) / 255.0]
                })
                .collect(),
        )
    }
}

/// 快速触发跟踪原始行程变化，避免曲线量化掩盖回退动作。
#[derive(Clone, Copy, Debug, Default)]
pub(in crate::mapping) struct TriggerState {
    previous: u8,
    tracking: bool,
    pressed: bool,
}

impl TriggerState {
    pub fn process(&mut self, config: &TriggerConfig, value: u8, pressed: bool) -> (u8, bool) {
        let position = f64::from(value) / 255.0;
        let adjusted = response(
            position,
            config.inner_deadzone,
            config.outer_deadzone,
            config.curve,
        );
        let activation = config.actuation.map_or(pressed, |threshold| {
            adjusted > 0.0 && adjusted * 100.0 >= threshold
        }) && (config.inner_deadzone == 0.0
            || position * 100.0 > config.inner_deadzone);

        if config.quick_trigger {
            // 首次达到触发行程后，回退即释放、再增加即按下；回到内死区重新计次。
            if position * 100.0 <= config.inner_deadzone {
                self.tracking = false;
                self.pressed = false;
            } else if !self.tracking {
                self.pressed = activation;
                self.tracking = activation;
            } else if value != self.previous {
                self.pressed = value > self.previous;
            }
        } else {
            self.tracking = false;
            self.pressed = activation;
        }
        self.previous = value;

        let output = match config.output_mode {
            TriggerOutput::Analog => (adjusted * 255.0).round() as u8,
            TriggerOutput::Digital => {
                if self.pressed {
                    255
                } else {
                    0
                }
            }
        };
        (output, self.pressed)
    }
}

fn response(value: f64, inner: f64, outer: f64, curve: Curve) -> f64 {
    curve.apply(((value * 100.0 - inner) / (outer - inner)).clamp(0.0, 1.0))
}

pub(super) fn decode_stick(value: u8) -> f64 {
    let signed = f64::from(value) - 128.0;
    signed / if value < 128 { 128.0 } else { 127.0 }
}

fn encode_stick(value: f64, inward: bool) -> u8 {
    let offset = value * if value < 0.0 { 128.0 } else { 127.0 };
    // 需要收回圆内的坐标向中心量化，其余坐标保持最近整数舍入。
    let offset = if inward {
        offset.trunc()
    } else {
        offset.round()
    };
    (128.0 + offset) as u8
}

pub(super) fn decode_i16(value: i16) -> f64 {
    f64::from(value) / if value < 0 { 32768.0 } else { 32767.0 }
}

fn encode_i16(value: f64, inward: bool) -> i16 {
    let value = value * if value < 0.0 { 32768.0 } else { 32767.0 };
    if inward {
        value.trunc() as i16
    } else {
        value.round() as i16
    }
}

pub(crate) fn percent(value: f64) -> String {
    let number = format!("{value:.2}");
    format!("{}%", number.trim_end_matches('0').trim_end_matches('.'))
}

fn edit_deadzone(value: f64, boundary: f64, inner: bool) -> f64 {
    // 仅在编辑越界时退回一个滑条步长，加载的合法小数与小于1%的间距保持不变。
    if inner && value >= boundary {
        (boundary - 1.0).max(0.0)
    } else if !inner && value <= boundary {
        (boundary + 1.0).min(100.0)
    } else {
        value
    }
}

fn validate_deadzones(inner: f64, outer: f64) -> io::Result<()> {
    if !inner.is_finite() || !outer.is_finite() || inner < 0.0 || inner >= outer || outer > 100.0 {
        return Err(invalid(
            "死区必须是有限百分比，并满足 0 <= inner_deadzone < outer_deadzone <= 100",
        ));
    }
    Ok(())
}

fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deadzone_edits_stop_at_boundaries_without_rewriting_valid_fractions() {
        for (inner, outer, index, value, expected) in [
            (5.0, 80.0, 0, 80.0, [79.0, 80.0]),
            (5.0, 80.0, 0, 95.0, [79.0, 80.0]),
            (5.0, 80.0, 1, 5.0, [5.0, 6.0]),
            (5.0, 80.0, 1, 0.0, [5.0, 6.0]),
            (0.0, 100.0, 0, 100.0, [99.0, 100.0]),
            (0.0, 100.0, 1, 0.0, [0.0, 1.0]),
            (0.0, 100.0, 0, -10.0, [0.0, 100.0]),
            (0.0, 100.0, 1, 110.0, [0.0, 100.0]),
            (0.0, 0.5, 0, 1.0, [0.0, 0.5]),
            (99.5, 100.0, 1, 99.0, [99.5, 100.0]),
            (12.5, 12.75, 0, 12.625, [12.625, 12.75]),
            (12.5, 12.75, 1, 12.625, [12.5, 12.625]),
            (12.5, 12.75, 0, 12.75, [11.75, 12.75]),
            (12.5, 12.75, 1, 12.5, [12.5, 13.5]),
            (12.5, 12.75, 0, f32::NAN, [12.5, 12.75]),
            (12.5, 12.75, 1, f32::NAN, [12.5, 12.75]),
            (12.5, 12.75, 0, f32::INFINITY, [12.5, 12.75]),
            (12.5, 12.75, 1, f32::INFINITY, [12.5, 12.75]),
            (12.5, 12.75, 0, f32::NEG_INFINITY, [12.5, 12.75]),
            (12.5, 12.75, 1, f32::NEG_INFINITY, [12.5, 12.75]),
        ] {
            let mut stick = StickConfig {
                inner_deadzone: inner,
                outer_deadzone: outer,
                ..StickConfig::default()
            };
            let mut trigger = TriggerConfig {
                inner_deadzone: inner,
                outer_deadzone: outer,
                ..TriggerConfig::default()
            };
            StickConfig::NUMBER_PARAMETERS[index].edit(&mut stick, value);
            TriggerConfig::NUMBER_PARAMETERS[index].edit(&mut trigger, value);
            assert_eq!([stick.inner_deadzone, stick.outer_deadzone], expected);
            assert_eq!([trigger.inner_deadzone, trigger.outer_deadzone], expected);
            assert!(stick.validate().is_ok());
            assert!(trigger.validate().is_ok());
        }
    }

    #[test]
    fn numeric_edits_preserve_sensitivity_precision_and_optional_actuation() {
        let sensitivity = StickConfig::NUMBER_PARAMETERS[2];
        let mut stick = StickConfig {
            inner_deadzone: 12.5,
            outer_deadzone: 12.75,
            sensitivity: 3.125,
            ..StickConfig::default()
        };
        assert_eq!((sensitivity.value)(&stick), Some(3.125));
        assert_eq!(*((sensitivity.range)(&stick)).end(), 3.125);
        sensitivity.edit(&mut stick, 1.236);
        assert_eq!(stick.sensitivity, 1.24);
        assert_eq!((sensitivity.display)(stick.sensitivity), "1.24×");
        sensitivity.edit(&mut stick, 0.0);
        assert_eq!(stick.sensitivity, 0.01);
        for invalid in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            sensitivity.edit(&mut stick, invalid);
            assert_eq!(stick.sensitivity, 0.01);
        }
        assert_eq!([stick.inner_deadzone, stick.outer_deadzone], [12.5, 12.75]);
        assert!(stick.validate().is_ok());

        let actuation = TriggerConfig::NUMBER_PARAMETERS[2];
        let mut trigger = TriggerConfig::default();
        assert_eq!((actuation.value)(&trigger), None);
        actuation.edit(&mut trigger, 30.5);
        assert_eq!(trigger.actuation, None);
        trigger.actuation = Some(15.0);
        actuation.edit(&mut trigger, 30.5);
        assert_eq!(trigger.actuation, Some(30.5));
        assert_eq!((actuation.display)(30.5), "30.5%");
        for (value, expected) in [(-1.0, 0.0), (101.0, 100.0), (12.625, 12.625)] {
            actuation.edit(&mut trigger, value);
            assert_eq!(trigger.actuation, Some(expected));
            assert!(trigger.validate().is_ok());
        }
    }

    #[test]
    fn response_curve_includes_stick_sensitivity_and_saturation() {
        for sensitivity in [0.5_f64, 1.0, 2.0] {
            let config = StickConfig {
                inner_deadzone: 20.0,
                outer_deadzone: 80.0,
                curve: Curve::EaseIn,
                sensitivity,
                ..StickConfig::default()
            };
            let points = config.response_curve();
            assert_eq!(points.len(), 256);
            assert_eq!(points[0], [0.0, 0.0]);
            assert_eq!(points[255], [1.0, sensitivity.min(1.0)]);
            assert_eq!(points[51][1], 0.0);
            // 饱和平台仍经过浮点向量缩放，允许机器精度内的舍入差异。
            assert!(
                points
                    .windows(2)
                    .all(|pair| pair[0][1] <= pair[1][1] + f64::EPSILON)
            );
            if sensitivity == 2.0 {
                assert!((points[180][1] - 1.0).abs() <= f64::EPSILON);
            }
        }
    }

    #[test]
    fn response_curve_preserves_trigger_activation_source_and_processed_threshold() {
        let native = TriggerConfig {
            output_mode: TriggerOutput::Digital,
            ..TriggerConfig::default()
        };
        assert!(native.response_curve(None).is_none());
        assert!(TriggerConfig::default().response_curve(None).is_some());

        let threshold = crate::mapping::xbox::Button::TRIGGER_THRESHOLD;
        let points = native.response_curve(Some(threshold)).unwrap();
        assert_eq!(points[usize::from(threshold)][1], 0.0);
        assert_eq!(points[usize::from(threshold) + 1][1], 1.0);

        let custom = TriggerConfig {
            inner_deadzone: 20.0,
            outer_deadzone: 80.0,
            curve: Curve::EaseIn,
            actuation: Some(25.0),
            quick_trigger: true,
            ..native
        };
        let points = custom.response_curve(None).unwrap();
        assert_eq!(points[127][1], 0.0);
        assert_eq!(points[128][1], 1.0);
        assert_eq!(points[255], [1.0, 1.0]);
    }

    #[test]
    fn default_preserves_every_stick_and_trigger_value_and_original_button_bit() {
        let stick = StickConfig::default();
        let trigger = TriggerConfig::default();
        let mut state = TriggerState::default();
        for x in 0..=255 {
            for y in 0..=255 {
                assert_eq!(stick.apply_u8([x, y]), [x, y]);
            }
            for pressed in [false, true] {
                assert_eq!(state.process(&trigger, x, pressed), (x, pressed));
            }
        }
    }

    #[test]
    fn deadzones_saturate_and_curve_presets_have_distinct_midpoints() {
        let stick = StickConfig {
            inner_deadzone: 20.0,
            outer_deadzone: 80.0,
            ..StickConfig::default()
        };
        assert_eq!(stick.apply_u8([140, 110]), [128, 128]);
        assert_eq!(stick.apply_u8([255, 0]), [255, 0]);
        let trigger = TriggerConfig {
            inner_deadzone: 20.0,
            outer_deadzone: 80.0,
            ..TriggerConfig::default()
        };
        let mut state = TriggerState::default();
        assert_eq!(state.process(&trigger, 51, true), (0, false));
        assert_eq!(state.process(&trigger, 204, true), (255, true));
        let linear = state.process(&trigger, 128, true).0;
        let slow = state
            .process(
                &TriggerConfig {
                    curve: Curve::EaseIn,
                    ..trigger
                },
                128,
                true,
            )
            .0;
        let fast = state
            .process(
                &TriggerConfig {
                    curve: Curve::EaseOut,
                    ..trigger
                },
                128,
                true,
            )
            .0;
        assert!((127..=129).contains(&linear));
        assert!(slow < linear && linear < fast);
    }

    #[test]
    fn radial_curves_preserve_direction_and_equal_distance_response() {
        for curve in [Curve::Linear, Curve::EaseIn, Curve::EaseOut] {
            for inner_deadzone in [0.0, 50.0, 75.0] {
                let config = StickConfig {
                    curve,
                    inner_deadzone,
                    ..StickConfig::default()
                };
                // 60² + 80² = 100²：轴向和斜向有完全相同的输入半径。
                let [axis, _] = config.apply_u8([228, 128]).map(decode_stick);
                let [x, y] = config.apply_u8([188, 208]).map(decode_stick);
                assert!(
                    (axis - x.hypot(y)).abs() < 0.01,
                    "{config:?}: {axis} != [{x}, {y}]"
                );
                // 只允许最终8位舍入的误差，方向不能随曲线或死区偏向某条轴。
                assert!((0.8 * x - 0.6 * y).abs() < 0.006, "{config:?}: [{x}, {y}]");
            }
        }
    }

    #[test]
    fn radial_deadzone_keeps_small_axis_components_outside_the_center() {
        let config = StickConfig {
            inner_deadzone: 50.0,
            ..StickConfig::default()
        };
        assert_eq!(config.apply_u8([168, 168]), [128, 128]);
        // 两个分量各自不足50%，但合成半径已超出死区，应一起开始输出。
        assert_ne!(config.apply_u8([178, 178]), [128, 128]);
        let [x, y] = config.apply_u8([148, 228]).map(decode_stick);
        assert!(x > 0.0 && y > 0.0);
        assert!((x - 0.2 * y).abs() < 0.005);
        assert!(config.apply_u8([129, 228])[0] > 128);
    }

    #[test]
    fn stick_sensitivity_inversion_and_circle_are_opt_in() {
        let tuned = StickConfig {
            sensitivity: 2.0,
            invert_y: true,
            ..StickConfig::default()
        };
        assert_eq!(tuned.apply_u8([160, 128]), [192, 128]);
        assert_eq!(tuned.apply_u8([160, 255]), [160, 0]);
        assert_eq!(StickConfig::default().apply_u8([255, 255]), [255, 255]);
        let circular = StickConfig {
            circular: true,
            ..StickConfig::default()
        };
        for corner in [[0, 0], [0, 255], [255, 0], [255, 255]] {
            let [x, y] = circular.apply_u8(corner).map(decode_stick);
            assert!(x.hypot(y) <= 1.0);
        }
        assert_eq!(circular.apply_u8([128, 0]), [128, 0]);
        assert_eq!(circular.apply_u8([128, 128]), [128, 128]);
        assert_eq!(circular.apply_u8([159, 128]), [159, 128]);
    }

    #[test]
    fn replacement_quantization_is_independent_of_physical_stick_position() {
        for circular in [false, true] {
            let config = StickConfig {
                circular,
                ..Default::default()
            };
            let fixed = StickContribution {
                position: [0.25, -0.125],
                mix: StickMix::Replace,
            };
            assert_eq!(config.apply_u8_with_plugin([128, 128], fixed), [160, 144]);
            assert_eq!(config.apply_i16_with_plugin([0, 0], fixed), [8192, -4096]);
            for position in [[0.25, -0.125], [1.0, 0.0], [0.707, 0.707], [2.0, 1.0]] {
                let contribution = StickContribution {
                    position,
                    mix: StickMix::Replace,
                };
                let ds = config.apply_u8_with_plugin([128, 128], contribution);
                let xbox = config.apply_i16_with_plugin([0, 0], contribution);
                for input in [[0, 0], [0, 255], [255, 0], [255, 255], [160, 144]] {
                    assert_eq!(
                        config.apply_u8_with_plugin(input, contribution),
                        ds,
                        "DS替换输出不得继承实体输入的量化方式：{input:?}, {position:?}"
                    );
                }
                for input in [
                    [i16::MIN, i16::MIN],
                    [i16::MIN, i16::MAX],
                    [i16::MAX, i16::MIN],
                    [i16::MAX, i16::MAX],
                ] {
                    assert_eq!(
                        config.apply_i16_with_plugin(input, contribution),
                        xbox,
                        "Xbox替换输出不得继承实体输入的量化方式：{input:?}, {position:?}"
                    );
                }
                if circular {
                    let [x, y] = ds.map(decode_stick);
                    assert!(x.hypot(y) <= 1.0);
                    let [x, y] = xbox.map(decode_i16);
                    assert!(x.hypot(y) <= 1.0);
                }
            }
        }
    }

    #[test]
    fn circular_bound_survives_quantization_for_every_input() {
        for curve in [Curve::Linear, Curve::EaseIn, Curve::EaseOut] {
            for sensitivity in [0.8, 1.0, 1.25] {
                for (inner_deadzone, outer_deadzone) in [(0.0, 100.0), (12.5, 80.0)] {
                    let config = StickConfig {
                        curve,
                        sensitivity,
                        inner_deadzone,
                        outer_deadzone,
                        invert_y: true,
                        circular: true,
                        plugin: None,
                    };
                    for x in 0..=255 {
                        for y in 0..=255 {
                            let output = config.apply_u8([x, y]);
                            let [dx, dy] = output.map(|value| i64::from(value) - 128);
                            let sx = if dx < 0 { 128 } else { 127 };
                            let sy = if dy < 0 { 128 } else { 127 };
                            // 用整数验证最终报告的圆形边界，避免浮点容差掩盖越界。
                            assert!(
                                dx * dx * sy * sy + dy * dy * sx * sx <= sx * sx * sy * sy,
                                "{config:?}: [{x}, {y}] -> {output:?}"
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn quick_trigger_releases_on_retreat_and_rearms_on_increase() {
        let config = TriggerConfig {
            actuation: Some(50.0),
            quick_trigger: true,
            ..TriggerConfig::default()
        };
        let mut state = TriggerState::default();
        for (value, expected) in [
            (100, false),
            (160, true),
            (160, true),
            (150, false),
            (151, true),
            (0, false),
            (100, false),
        ] {
            assert_eq!(state.process(&config, value, false), (value, expected));
        }
        assert!(state.process(&config, 160, false).1);
        state = TriggerState::default();
        assert!(!state.process(&config, 100, false).1);
    }

    #[test]
    fn digital_trigger_uses_actuation_and_deadzones() {
        let config = TriggerConfig {
            inner_deadzone: 20.0,
            outer_deadzone: 80.0,
            actuation: Some(50.0),
            output_mode: TriggerOutput::Digital,
            ..TriggerConfig::default()
        };
        let mut state = TriggerState::default();
        assert_eq!(state.process(&config, 51, true), (0, false));
        assert_eq!(state.process(&config, 127, true), (0, false));
        assert_eq!(state.process(&config, 128, false), (255, true));
        assert_eq!(state.process(&config, 204, false), (255, true));
    }

    #[test]
    fn invalid_deadzone_and_non_finite_parameters_are_rejected() {
        for (inner, outer) in [
            (20.0, 20.0),
            (-1.0, 100.0),
            (0.0, 101.0),
            (f64::NAN, 100.0),
            (0.0, f64::INFINITY),
        ] {
            assert!(
                StickConfig {
                    inner_deadzone: inner,
                    outer_deadzone: outer,
                    ..StickConfig::default()
                }
                .validate()
                .is_err()
            );
            assert!(
                TriggerConfig {
                    inner_deadzone: inner,
                    outer_deadzone: outer,
                    ..TriggerConfig::default()
                }
                .validate()
                .is_err()
            );
        }
        assert!(
            StickConfig {
                sensitivity: f64::NAN,
                ..StickConfig::default()
            }
            .validate()
            .is_err()
        );
        assert!(
            TriggerConfig {
                actuation: Some(f64::INFINITY),
                ..TriggerConfig::default()
            }
            .validate()
            .is_err()
        );
        // 极小但有效的区间不能在百分比换算时下溢为 0/0，导致中心跳变。
        let narrow = StickConfig {
            outer_deadzone: f64::from_bits(1),
            ..StickConfig::default()
        };
        assert!(narrow.validate().is_ok());
        assert_eq!(narrow.apply_u8([128, 128]), [128, 128]);
    }
}
