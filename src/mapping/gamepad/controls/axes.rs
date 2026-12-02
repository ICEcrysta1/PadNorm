//! 手柄摇杆与扳机的死区、曲线及触发状态，保留各协议坐标精度。

use std::fmt;
use std::io;
use std::time::Duration;

use padnorm_i18n::message;
use padnorm_plugin_api::Axis;
use padnorm_plugin_api::AxisKind;
use padnorm_plugin_api::Processor;
use padnorm_plugin_api::Quantization;
use padnorm_plugin_api::StickBoundary;
use padnorm_plugin_api::StickContribution;
use padnorm_plugin_api::StickInput;
use padnorm_plugin_api::StickMix;
use padnorm_plugin_api::StickOutput;
use serde::Deserialize;
use serde::Serialize;

use crate::mapping::ValidationError;
use crate::mapping::gamepad::NumberParameter;

/// 数组位置是内部细节，读取和写入统一使用轴身份。
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(in crate::mapping::gamepad) struct AxisTable<T>([T; Axis::ALL.len()]);

impl<T> AxisTable<T> {
    pub(in crate::mapping::gamepad) fn from_fn(build: impl FnMut(Axis) -> T) -> Self {
        Self(Axis::ALL.map(build))
    }
}

impl<T> std::ops::Index<Axis> for AxisTable<T> {
    type Output = T;

    fn index(&self, axis: Axis) -> &T {
        &self.0[axis as usize]
    }
}

impl<T> std::ops::IndexMut<Axis> for AxisTable<T> {
    fn index_mut(&mut self, axis: Axis) -> &mut T {
        &mut self.0[axis as usize]
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(crate) enum AxisConfig {
    Stick(StickConfig),
    Trigger(TriggerConfig),
}

impl AxisConfig {
    pub(crate) fn for_axis(axis: Axis) -> Self {
        match axis.kind() {
            AxisKind::Stick => Self::Stick(StickConfig::default()),
            AxisKind::Trigger => Self::Trigger(TriggerConfig::default()),
        }
    }

    #[cfg(test)]
    pub(crate) fn stick(&self) -> &StickConfig {
        let Self::Stick(config) = self else {
            panic!("预期摇杆配置")
        };
        config
    }

    #[cfg(test)]
    pub(crate) fn stick_mut(&mut self) -> &mut StickConfig {
        let Self::Stick(config) = self else {
            panic!("预期摇杆配置")
        };
        config
    }

    #[cfg(test)]
    pub(crate) fn trigger(&self) -> &TriggerConfig {
        let Self::Trigger(config) = self else {
            panic!("预期扳机配置")
        };
        config
    }

    #[cfg(test)]
    pub(crate) fn trigger_mut(&mut self) -> &mut TriggerConfig {
        let Self::Trigger(config) = self else {
            panic!("预期扳机配置")
        };
        config
    }

    pub(crate) fn validate(&self, axis: Axis) -> io::Result<()> {
        match self {
            Self::Stick(config) if axis.kind() == AxisKind::Stick => config.validate(),
            Self::Trigger(config) if axis.kind() == AxisKind::Trigger => config.validate(),
            _ => Err(ValidationError::AxisKind(axis).into()),
        }
    }
}

pub(crate) const CURVE_STRENGTH: std::ops::RangeInclusive<f64> = 0.01..=4.0;
pub(crate) const CURVE_POINT_COUNT: std::ops::RangeInclusive<usize> = 1..=5;
const DEFAULT_POINTS: [[f64; 2]; 1] = [[50.0, 50.0]];
type CurveMarkers = Vec<(usize, [f64; 2])>;

fn point_order() -> [usize; 5] {
    std::array::from_fn(|index| index)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Curve {
    #[default]
    Linear,
    EaseIn,
    EaseOut,
    Custom,
}

impl fmt::Display for Curve {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Linear => message::mapping_curve_linear(),
            Self::EaseIn => message::mapping_curve_ease_in(),
            Self::EaseOut => message::mapping_curve_ease_out(),
            Self::Custom => message::mapping_curve_custom(),
        })
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct CurveParameters {
    pub strength: f64,
    points: Vec<[f64; 2]>,
    /// 控制点在一次编辑中保持固定身份，配置只保存排序后的坐标。
    #[serde(skip, default = "point_order")]
    order: [usize; 5],
    /// 段切线只随控制点变化，编辑时失效，采样时按需重建。
    #[serde(skip)]
    prepared: std::sync::OnceLock<PreparedCurve>,
}

impl Default for CurveParameters {
    fn default() -> Self {
        Self {
            strength: 1.0,
            points: DEFAULT_POINTS.to_vec(),
            order: point_order(),
            prepared: std::sync::OnceLock::new(),
        }
    }
}

impl PartialEq for CurveParameters {
    fn eq(&self, other: &Self) -> bool {
        self.strength == other.strength && self.points == other.points
    }
}

impl CurveParameters {
    fn is_default(&self) -> bool {
        self.strength == 1.0 && self.points == DEFAULT_POINTS
    }

    pub(crate) fn points(&self) -> &[[f64; 2]] {
        &self.points
    }

    pub(crate) fn point_ids(&self) -> &[usize] {
        &self.order[..self.points.len()]
    }

    pub(crate) fn set_point(&mut self, id: usize, [x, y]: [Option<f64>; 2], step: f64) {
        let Some(index) = self.point_ids().iter().position(|&key| key == id) else {
            return;
        };
        self.prepared.take();
        if let Some(y) = y {
            self.points[index][1] = round_coordinate(y).clamp(0.0, 100.0);
        }
        let Some(x) = x else { return };
        let x = round_coordinate(x).clamp(0.0, 100.0);
        let point = self.points.remove(index);
        // 同一个 X 只能有一个输出。光标到达重合刻度时先停在原来一侧，继续拖动即可越过。
        let side = if x > point[0] { -step } else { step };
        let free = |offset: f64| {
            (0..=self.points.len())
                .map(|i| round_coordinate(x + i as f64 * offset))
                .find(|x| {
                    (0.0..=100.0).contains(x) && self.points.iter().all(|point| point[0] != *x)
                })
        };
        let x = free(side).or_else(|| free(-side)).unwrap_or(point[0]);
        let sorted = self.points.partition_point(|point| point[0] < x);
        self.points.insert(sorted, [x, point[1]]);
        if sorted > index {
            self.order[index..=sorted].rotate_left(1);
        } else {
            self.order[sorted..=index].rotate_right(1);
        }
    }

    /// 最后一个点删除时恢复自定义曲线的默认点，由调用方退出自定义模式。
    pub(crate) fn remove_point(&mut self, id: usize) -> bool {
        let Some(index) = self.point_ids().iter().position(|&key| key == id) else {
            return false;
        };
        if self.points.len() == 1 {
            self.points[0] = DEFAULT_POINTS[0];
            self.prepared.take();
            return true;
        }
        self.remove_at(index);
        false
    }

    fn remove_at(&mut self, index: usize) {
        self.order[index..self.points.len()].rotate_left(1);
        self.points.remove(index);
        self.prepared.take();
    }

    pub(crate) fn set_point_count(&mut self, count: usize) {
        let count = count.clamp(*CURVE_POINT_COUNT.start(), *CURVE_POINT_COUNT.end());
        while self.points.len() < count {
            let span = |i| self.edit_knot(i + 1)[0] - self.edit_knot(i)[0];
            #[expect(clippy::expect_used, reason = "候选区间至少包含首尾锚点之间的一段")]
            let index = (0..=self.points.len())
                .max_by(|&i, &j| span(i).total_cmp(&span(j)))
                .expect("曲线有起点和终点");
            let x =
                round_coordinate(self.edit_knot(index)[0].midpoint(self.edit_knot(index + 1)[0]));
            self.order[index..=self.points.len()].rotate_right(1);
            self.points.insert(index, [x, self.interpolate(x)]);
            self.prepared.take();
        }
        while self.points.len() > count {
            let error = |i| {
                removal_error(
                    self.edit_knot(i),
                    self.edit_knot(i + 1),
                    self.edit_knot(i + 2),
                )
            };
            #[expect(clippy::expect_used, reason = "进入循环时控制点数量已超过最小点数")]
            let index = (0..self.points.len())
                .min_by(|&i, &j| error(i).total_cmp(&error(j)))
                .expect("曲线有可删除的控制点");
            self.remove_at(index);
        }
    }

    fn edit_knot(&self, index: usize) -> [f64; 2] {
        if index == 0 {
            [0.0, 0.0]
        } else {
            self.points
                .get(index - 1)
                .copied()
                .unwrap_or([100.0, 100.0])
        }
    }

    fn interpolate(&self, x: f64) -> f64 {
        let prepared = self.prepared();
        let index = prepared.interior[..prepared.len].partition_point(|&point| point < x);
        let segment = &prepared.segments[index];
        segment.output((x - segment.left[0]) / segment.span)
    }

    /// 控制点数量上限固定，预计算结果按值复制，克隆配置不引入堆分配。
    fn prepared(&self) -> &PreparedCurve {
        self.prepared.get_or_init(|| {
            let knots = self.knots();
            let len = knots.interior.len();
            let mut interior = [0.0; 5];
            for (slot, point) in interior.iter_mut().zip(knots.interior) {
                *slot = point[0];
            }
            PreparedCurve {
                interior,
                len,
                segments: std::array::from_fn(|index| {
                    if index <= len {
                        knots.segment(index)
                    } else {
                        CurveSegment::default()
                    }
                }),
            }
        })
    }

    fn knots(&self) -> CurveKnots<'_> {
        let mut interior = self.points.as_slice();
        let start = if let Some((start, remaining)) = interior.split_first()
            && start[0] == 0.0
        {
            interior = remaining;
            *start
        } else {
            [0.0, 0.0]
        };
        let end = if let Some((end, remaining)) = interior.split_last()
            && end[0] == 100.0
        {
            interior = remaining;
            *end
        } else {
            [100.0, 100.0]
        };
        CurveKnots {
            start,
            interior,
            end,
        }
    }

    /// 按经过死区和增益的坐标采样，并把每个控制点精确放在曲线上。
    pub(crate) fn preview(
        &self,
        [inner, outer]: [f64; 2],
        gain: f64,
        evaluate: impl Fn(f64) -> f64,
    ) -> (Vec<[f64; 2]>, CurveMarkers) {
        let position = |x: f64| inner + (outer - inner) * (x / 100.0);
        let project = |[x, y]: [f64; 2]| [position(x), (y / 100.0 * gain).min(1.0)];
        let sample = |x| [x, evaluate(x)];
        let markers = self
            .point_ids()
            .iter()
            .copied()
            .zip(self.points.iter().copied().map(project))
            .collect();
        let prepared = self.prepared();
        let mut samples = vec![sample(0.0), sample(inner)];
        for segment in &prepared.segments[..=prepared.len] {
            // 短区间也保留足够的采样，避免相邻控制点靠近时丢掉弯曲细节。
            let steps = (segment.span * 2.55).ceil().max(32.0) as u32;
            for step in 0..steps {
                let t = f64::from(step) / f64::from(steps);
                samples.push(sample(position(segment.left[0] + segment.span * t)));
            }
        }
        samples.extend([sample(outer), sample(1.0)]);
        (samples, markers)
    }

    fn validate(&self) -> io::Result<()> {
        if !CURVE_STRENGTH.contains(&self.strength) {
            return Err(ValidationError::CurveStrength.into());
        }
        if !CURVE_POINT_COUNT.contains(&self.points.len())
            || self
                .points
                .iter()
                .flatten()
                .any(|value| !(0.0..=100.0).contains(value))
            || self.points.windows(2).any(|pair| pair[0][0] >= pair[1][0])
        {
            return Err(ValidationError::CurvePoints.into());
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
            Curve::Custom => self.interpolate(value * 100.0) / 100.0,
        }
    }
}

fn round_coordinate(value: f64) -> f64 {
    (value * 100.0).round() / 100.0
}

fn removal_error(left: [f64; 2], point: [f64; 2], right: [f64; 2]) -> f64 {
    let portion = (point[0] - left[0]) / (right[0] - left[0]);
    (point[1] - (left[1] + (right[1] - left[1]) * portion)).abs()
}

struct CurveKnots<'a> {
    start: [f64; 2],
    interior: &'a [[f64; 2]],
    end: [f64; 2],
}

impl CurveKnots<'_> {
    fn knot(&self, index: usize) -> [f64; 2] {
        if index == 0 {
            self.start
        } else {
            self.interior.get(index - 1).copied().unwrap_or(self.end)
        }
    }

    fn segment(&self, index: usize) -> CurveSegment {
        let left = self.knot(index);
        let right = self.knot(index + 1);
        let [x0, y0] = left;
        let [x1, y1] = right;
        let span = x1 - x0;
        let delta = y1 - y0;
        let outgoing = || {
            let [x, y] = self.knot(index + 2);
            limited_tangent(delta, y - y1, span, x - x1)
        };
        // 用内侧切线求出使外端二阶导数为零的切线，避免首尾段反弯。
        let boundary_tangent = |interior| delta + (delta - interior) * 0.5;
        let (start, end) = if self.interior.is_empty() {
            (delta, delta)
        } else if index == 0 {
            let end = outgoing();
            (boundary_tangent(end), end)
        } else {
            let [x, y] = self.knot(index - 1);
            let start = limited_tangent(delta, y0 - y, span, x0 - x);
            let end = if index == self.interior.len() {
                boundary_tangent(start)
            } else {
                outgoing()
            };
            (start, end)
        };
        CurveSegment {
            left,
            right,
            span,
            start,
            end,
        }
    }
}

/// 预计算的段切线与内部节点横坐标；段数至多为控制点上限加一。
#[derive(Clone, Copy, Debug)]
struct PreparedCurve {
    interior: [f64; 5],
    len: usize,
    segments: [CurveSegment; 6],
}

#[derive(Clone, Copy, Debug, Default)]
struct CurveSegment {
    left: [f64; 2],
    right: [f64; 2],
    span: f64,
    start: f64,
    end: f64,
}

impl CurveSegment {
    fn output(&self, t: f64) -> f64 {
        let [y0, y1] = [self.left[1], self.right[1]];
        let delta = y1 - y0;
        let [start, end] = [self.start, self.end];
        (y0 + t * (start + t * (3.0 * delta - 2.0 * start - end + t * (start + end - 2.0 * delta))))
            .clamp(y0.min(y1), y0.max(y1))
    }
}

fn limited_tangent(delta: f64, adjacent: f64, span: f64, adjacent_span: f64) -> f64 {
    if delta == 0.0 || adjacent == 0.0 || delta.is_sign_positive() != adjacent.is_sign_positive() {
        return 0.0;
    }
    let a = delta.abs();
    let b = adjacent.abs() * (span / adjacent_span);
    let smaller = a.min(b);
    (2.0 * smaller / (1.0 + smaller / a.max(b))).copysign(delta)
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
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
    pub(crate) const INNER_DEADZONE: NumberParameter<Self> = NumberParameter {
        value: |config| Some(config.inner_deadzone),
        range: |_| 0.0..=100.0,
        write: |config, value| {
            config.inner_deadzone = edit_deadzone(value, config.outer_deadzone, true);
        },
    };

    pub(crate) const OUTER_DEADZONE: NumberParameter<Self> = NumberParameter {
        value: |config| Some(config.outer_deadzone),
        range: |_| 0.0..=100.0,
        write: |config, value| {
            config.outer_deadzone = edit_deadzone(value, config.inner_deadzone, false);
        },
    };

    pub(crate) const SENSITIVITY: NumberParameter<Self> = NumberParameter {
        value: |config| Some(config.sensitivity),
        range: |_| 0.0..=f64::MAX,
        write: |config, value| {
            config.sensitivity = (value.max(0.01) * 100.0).round() / 100.0;
        },
    };

    pub fn validate(&self) -> io::Result<()> {
        BuiltinStick::validate_config(self)
    }

    /// 预览图与插件查询 X 轴正向的摇杆强度，保留协议编码前的精度。
    pub(crate) fn response_at(&self, strength: f64) -> f64 {
        BuiltinStick
            .process(
                StickInput {
                    position: [strength, 0.0],
                },
                self,
                Duration::ZERO,
            )
            .position[0]
    }

    pub(crate) fn response_curve(&self) -> Vec<[f64; 2]> {
        sample_response(|strength| self.response_at(strength))
    }

    pub(in crate::mapping::gamepad) fn with_plugin(
        &self,
        input: StickInput,
        contribution: StickContribution,
    ) -> StickOutput {
        let position = match contribution.mix {
            StickMix::Add => {
                std::array::from_fn(|index| input.position[index] + contribution.position[index])
            }
            StickMix::Replace => contribution.position,
        };
        let position = position.map(|value| if value.is_finite() { value } else { 0.0 });
        BuiltinStick.process(StickInput { position }, self, Duration::ZERO)
    }
}

/// 内置摇杆与第三方处理器使用相同的归一化坐标。
#[derive(Default)]
pub(crate) struct BuiltinStick;

impl Processor for BuiltinStick {
    const ID: &'static str = "builtin_stick";

    type Config = StickConfig;
    type Input = StickInput;
    type Output = StickOutput;

    fn validate_config(config: &StickConfig) -> io::Result<()> {
        validate_deadzones(config.inner_deadzone, config.outer_deadzone)?;
        if !config.sensitivity.is_finite() || config.sensitivity <= 0.0 {
            return Err(ValidationError::Sensitivity.into());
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

impl fmt::Display for TriggerOutput {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Analog => message::mapping_analog_trigger(),
            Self::Digital => message::mapping_digital_trigger(),
        })
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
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
    pub(crate) const INNER_DEADZONE: NumberParameter<Self> = NumberParameter {
        value: |config| Some(config.inner_deadzone),
        range: |_| 0.0..=100.0,
        write: |config, value| {
            config.inner_deadzone = edit_deadzone(value, config.outer_deadzone, true);
        },
    };

    pub(crate) const OUTER_DEADZONE: NumberParameter<Self> = NumberParameter {
        value: |config| Some(config.outer_deadzone),
        range: |_| 0.0..=100.0,
        write: |config, value| {
            config.outer_deadzone = edit_deadzone(value, config.inner_deadzone, false);
        },
    };

    pub(crate) const ACTUATION: NumberParameter<Self> = NumberParameter {
        value: |config| config.actuation,
        range: |_| 0.0..=100.0,
        write: |config, value| config.actuation = Some(value),
    };

    pub fn validate(&self) -> io::Result<()> {
        validate_deadzones(self.inner_deadzone, self.outer_deadzone)?;
        if let Some(actuation) = self.actuation
            && (!actuation.is_finite() || !(0.0..=100.0).contains(&actuation))
        {
            return Err(ValidationError::Actuation.into());
        }
        self.curve_parameters.validate()
    }

    /// 模拟行程的连续响应，供实际处理、预览与插件查询共用。
    pub(crate) fn response_at(&self, strength: f64) -> f64 {
        response(
            strength,
            self.inner_deadzone,
            self.outer_deadzone,
            self.curve,
            &self.curve_parameters,
        )
    }

    /// 从释放到压下依次采样数字输出；原生按下位未知时不推测数字响应。
    pub(crate) fn response_curve(&self, native_threshold: Option<u8>) -> Option<Vec<[f64; 2]>> {
        if self.output_mode == TriggerOutput::Analog {
            return Some(sample_response(|strength| self.response_at(strength)));
        }
        if self.actuation.is_none() && native_threshold.is_none() {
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
    previous: f64,
    tracking: bool,
    pressed: bool,
}

impl TriggerState {
    pub fn process(&mut self, config: &TriggerConfig, value: u8, pressed: bool) -> (u8, bool) {
        self.process_travel(config, f64::from(value), pressed)
    }

    pub(in crate::mapping::gamepad) fn process_travel(
        &mut self,
        config: &TriggerConfig,
        value: f64,
        pressed: bool,
    ) -> (u8, bool) {
        let value = if value.is_finite() {
            value.clamp(0.0, 255.0)
        } else {
            0.0
        };
        let position = value / 255.0;
        let adjusted = config.response_at(position);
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
    let travel = value * 100.0;
    if travel <= inner {
        return 0.0;
    }
    parameters.apply(curve, ((travel - inner) / (outer - inner)).min(1.0))
}

fn sample_response(evaluate: impl Fn(f64) -> f64) -> Vec<[f64; 2]> {
    (0..=u8::MAX)
        .map(|value| {
            let strength = f64::from(value) / 255.0;
            [strength, evaluate(strength)]
        })
        .collect()
}

fn edit_deadzone(value: f64, boundary: f64, inner: bool) -> f64 {
    // 仅在编辑越界时留出 1% 的间隔，合法小数和较小的间隔原样保留。
    if inner && value >= boundary {
        (boundary - 1.0).max(0.0)
    } else if !inner && value <= boundary {
        (boundary + 1.0).min(100.0)
    } else {
        value
    }
}

pub(crate) fn validate_deadzones(inner: f64, outer: f64) -> io::Result<()> {
    if !inner.is_finite() || !outer.is_finite() || inner < 0.0 || inner >= outer || outer > 100.0 {
        return Err(ValidationError::Deadzone.into());
    }
    Ok(())
}

#[cfg(test)]
#[path = "../../../../tests/src/mapping/gamepad/controls/axes_test.rs"]
mod tests;
