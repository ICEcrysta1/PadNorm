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
            return Err(invalid(i18n!(err_mapping_sensitivity)));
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
            return Err(invalid(i18n!(err_mapping_actuation)));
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
        return Err(invalid(i18n!(err_mapping_deadzone)));
    }
    Ok(())
}

fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

#[cfg(test)]
#[path = "../../tests/src/mapping/axes_test.rs"]
mod tests;
