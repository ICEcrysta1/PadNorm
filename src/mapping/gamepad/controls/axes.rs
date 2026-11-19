//! 手柄摇杆与扳机的死区、曲线及触发状态，保留各协议坐标精度。

use std::{io, time::Duration};

use padnorm_plugin_api::{
    Processor, Quantization, StickBoundary, StickContribution, StickInput, StickMix, StickOutput,
};
use serde::{Deserialize, Serialize};

use crate::mapping::gamepad::NumberParameter;

pub(crate) const CURVE_STRENGTH: std::ops::RangeInclusive<f64> = 0.01..=4.0;
pub(crate) const CURVE_POINT_COUNT: std::ops::RangeInclusive<usize> = 3..=9;
const POINT_STEP: f64 = 0.01;
const DEFAULT_POINTS: [[f64; 2]; 3] = [[25.0, 25.0], [50.0, 50.0], [75.0, 75.0]];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Curve {
    #[default]
    Linear,
    EaseIn,
    EaseOut,
    Custom,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct CurveParameters {
    pub strength: f64,
    points: Vec<[f64; 2]>,
}

impl Default for CurveParameters {
    fn default() -> Self {
        Self {
            strength: 1.0,
            points: DEFAULT_POINTS.to_vec(),
        }
    }
}

impl CurveParameters {
    fn is_default(&self) -> bool {
        self.strength == 1.0 && self.points == DEFAULT_POINTS
    }

    pub(crate) fn points(&self) -> &[[f64; 2]] {
        &self.points
    }

    pub(crate) fn point_x_range(&self, index: usize) -> std::ops::RangeInclusive<f64> {
        let x = self.points[index][0];
        let left = self.points[..index].last().map_or(0.0, |point| point[0]);
        let right = self.points.get(index + 1).map_or(100.0, |point| point[0]);
        (left + POINT_STEP).min(x)..=(right - POINT_STEP).max(x)
    }

    pub(crate) fn set_point(&mut self, index: usize, axis: usize, value: f32) {
        let range = if axis == 0 {
            self.point_x_range(index)
        } else {
            0.0..=100.0
        };
        self.points[index][axis] =
            round_coordinate(f64::from(value)).clamp(*range.start(), *range.end());
    }

    pub(crate) fn set_point_count(&mut self, count: usize) {
        let count = count.clamp(*CURVE_POINT_COUNT.start(), *CURVE_POINT_COUNT.end());
        while self.points.len() < count {
            let (index, [left, right]) = self
                .segments()
                .enumerate()
                .max_by(|(_, [left, right]), (_, [other_left, other_right])| {
                    (right[0] - left[0]).total_cmp(&(other_right[0] - other_left[0]))
                })
                .expect("曲线有固定端点");
            let x = round_coordinate((left[0] + right[0]) / 2.0);
            self.points.insert(index, [x, interpolate(left, right, x)]);
        }
        while self.points.len() > count {
            let index = self
                .segments()
                .zip(self.segments().skip(1))
                .enumerate()
                .min_by(
                    |(_, ([left, point], [_, right])),
                     (_, ([other_left, other], [_, other_right]))| {
                        (point[1] - interpolate(*left, *right, point[0]))
                            .abs()
                            .total_cmp(
                                &(other[1] - interpolate(*other_left, *other_right, other[0]))
                                    .abs(),
                            )
                    },
                )
                .expect("曲线有可删除的控制点")
                .0;
            self.points.remove(index);
        }
    }

    fn segments(&self) -> impl Iterator<Item = [[f64; 2]; 2]> + '_ {
        let points = std::iter::once([0.0, 0.0])
            .chain(self.points.iter().copied())
            .chain(std::iter::once([100.0, 100.0]));
        points
            .clone()
            .zip(points.skip(1))
            .map(|(left, right)| [left, right])
    }

    fn validate(&self) -> io::Result<()> {
        if !CURVE_STRENGTH.contains(&self.strength) {
            return Err(invalid(i18n!(err_mapping_curve_strength)));
        }
        if !CURVE_POINT_COUNT.contains(&self.points.len())
            || self
                .points
                .iter()
                .any(|&[x, y]| !(0.0 < x && x < 100.0 && (0.0..=100.0).contains(&y)))
            || self.points.windows(2).any(|pair| pair[0][0] >= pair[1][0])
        {
            return Err(invalid(i18n!(err_mapping_curve_points)));
        }
        Ok(())
    }

    fn apply(&self, curve: Curve, value: f64) -> f64 {
        match curve {
            Curve::Linear if self.strength == 1.0 => value,
            Curve::EaseIn if self.strength == 1.0 => value * value,
            Curve::EaseOut if self.strength == 1.0 => value.sqrt(),
            Curve::Linear => value.powf(self.strength),
            Curve::EaseIn => value.powf(1.0 + self.strength),
            Curve::EaseOut => value.powf(1.0 / (1.0 + self.strength)),
            Curve::Custom => {
                let x = value * 100.0;
                let next = self.points.partition_point(|point| point[0] < x);
                let left = self.points[..next].last().copied().unwrap_or([0.0, 0.0]);
                let right = self.points.get(next).copied().unwrap_or([100.0, 100.0]);
                interpolate(left, right, x) / 100.0
            }
        }
    }
}

fn round_coordinate(value: f64) -> f64 {
    (value * 100.0).round() / 100.0
}

fn interpolate(left: [f64; 2], right: [f64; 2], x: f64) -> f64 {
    let portion = (x - left[0]) / (right[0] - left[0]);
    left[1] + (right[1] - left[1]) * portion
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct StickConfig {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plugin: Option<crate::plugins::StickTarget>,
    /// 摇杆离中心的径向距离百分比；死区内两个轴一起归零。
    pub inner_deadzone: f64,
    /// 达到满幅输出所需的行程百分比，并非裁掉的百分比。
    pub outer_deadzone: f64,
    pub curve: Curve,
    #[serde(skip_serializing_if = "CurveParameters::is_default")]
    pub curve_parameters: CurveParameters,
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
            curve_parameters: CurveParameters::default(),
            sensitivity: 1.0,
            invert_y: false,
            circular: false,
        }
    }
}

impl StickConfig {
    pub(crate) const NUMBER_PARAMETERS: [NumberParameter<Self>; 3] = [
        NumberParameter {
            label: || i18n!(mapping_inner_deadzone),
            step: 1.0,
            display: percent,
            value: |config| Some(config.inner_deadzone),
            range: |_| 0.0..=100.0,
            write: |config, value| {
                config.inner_deadzone = edit_deadzone(value, config.outer_deadzone, true);
            },
        },
        NumberParameter {
            label: || i18n!(mapping_outer_deadzone),
            step: 1.0,
            display: percent,
            value: |config| Some(config.outer_deadzone),
            range: |_| 0.0..=100.0,
            write: |config, value| {
                config.outer_deadzone = edit_deadzone(value, config.inner_deadzone, false);
            },
        },
        NumberParameter {
            label: || i18n!(mapping_sensitivity),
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

    pub(in crate::mapping::gamepad) fn with_plugin(
        &self,
        input: StickInput,
        contribution: StickContribution,
    ) -> StickOutput {
        let mut output = match contribution.mix {
            StickMix::Add => {
                let mut output = BuiltinStick.process(input, self, Duration::ZERO);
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
        output
    }
}

/// 内置摇杆与第三方处理器使用相同的归一化坐标。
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
        config.curve_parameters.validate()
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
            &config.curve_parameters,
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

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct TriggerConfig {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plugin: Option<crate::plugins::TriggerTarget>,
    pub inner_deadzone: f64,
    pub outer_deadzone: f64,
    pub curve: Curve,
    #[serde(skip_serializing_if = "CurveParameters::is_default")]
    pub curve_parameters: CurveParameters,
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
            curve_parameters: CurveParameters::default(),
            actuation: None,
            quick_trigger: false,
            output_mode: TriggerOutput::Analog,
        }
    }
}

impl TriggerConfig {
    pub(crate) const NUMBER_PARAMETERS: [NumberParameter<Self>; 3] = [
        NumberParameter {
            label: || i18n!(mapping_start_deadzone),
            step: 1.0,
            display: percent,
            value: |config| Some(config.inner_deadzone),
            range: |_| 0.0..=100.0,
            write: |config, value| {
                config.inner_deadzone = edit_deadzone(value, config.outer_deadzone, true);
            },
        },
        NumberParameter {
            label: || i18n!(mapping_end_range),
            step: 1.0,
            display: percent,
            value: |config| Some(config.outer_deadzone),
            range: |_| 0.0..=100.0,
            write: |config, value| {
                config.outer_deadzone = edit_deadzone(value, config.inner_deadzone, false);
            },
        },
        NumberParameter {
            label: || i18n!(mapping_actuation),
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
        self.curve_parameters.validate()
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
            &config.curve_parameters,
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

fn response(value: f64, inner: f64, outer: f64, curve: Curve, parameters: &CurveParameters) -> f64 {
    parameters.apply(
        curve,
        ((value * 100.0 - inner) / (outer - inner)).clamp(0.0, 1.0),
    )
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
#[path = "../../../../tests/src/mapping/gamepad/controls/axes_test.rs"]
mod tests;
