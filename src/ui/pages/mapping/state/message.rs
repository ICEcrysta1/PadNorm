//! 映射页面的编辑事件与后台任务结果。

use padnorm_plugin_api::ConfigValue;
use padnorm_plugin_api::ControlId;

use super::super::view::diagram;
use super::Selection;
use crate::files::catalog::Snapshot;
use crate::mapping::ButtonBinding;
use crate::mapping::Curve;
use crate::mapping::NumberParameter;
use crate::mapping::StickConfig;
use crate::mapping::Target;
use crate::mapping::TouchpadAction;
use crate::mapping::TouchpadSide;
use crate::mapping::TriggerConfig;
use crate::mapping::TriggerOutput;
use crate::mapping::gamepad::PressSource;
use crate::mapping::gamepad::controls::axes::CURVE_STRENGTH;
use crate::mapping::gamepad::controls::axes::CurveParameters;
use crate::mapping::gamepad::device::models::DeviceDefinition;
use crate::mapping::gamepad::device::models::DeviceKind;
use crate::settings::profile::PluginSlot;

#[derive(Debug, Clone)]
pub(in crate::ui) enum Message {
    DiagramRequested(Box<diagram::Request>),
    DiagramReady(Result<std::sync::Arc<diagram::Prepared>, String>),
    Select(Selection),
    Layer(usize),
    OutputModel(Option<DeviceKind>),
    Binding(PressSource, BindingEdit),
    TouchpadEnabled(TouchpadSide, TouchpadAction, bool),
    Curve(CurveEdit),
    StickNumber(NumberParameter<StickConfig>, f32),
    TriggerNumber(NumberParameter<TriggerConfig>, f32),
    InvertY(bool),
    Circular(bool),
    StickPlugin(Option<crate::plugins::StickTarget>),
    TriggerPlugin(Option<crate::plugins::TriggerTarget>),
    PluginConfig(usize, PluginSlot, ControlId, String, ConfigValue),
    TriggerOutput(TriggerOutput),
    DefaultActuation(bool),
    QuickTrigger(bool),
    ResetSelected,
    Discard,
    Save,
    /// 保存完成结果；配置操作的 Written/Exported/Imported 已迁去 Catalog。
    Saved(Result<Box<Snapshot>, String>),
}

#[derive(Debug, Clone, Copy)]
pub(in crate::ui) enum CurveEdit {
    Kind(Curve),
    Strength(f32),
    PointCount(f32),
    Point {
        id: usize,
        coordinates: [Option<f64>; 2],
        step: f64,
    },
    RemovePoint(usize),
}

impl CurveEdit {
    pub(in crate::ui::pages::mapping) fn apply(
        self,
        kind: &mut Curve,
        parameters: &mut CurveParameters,
    ) {
        match self {
            Self::Kind(value) => *kind = value,
            Self::Strength(value) => {
                parameters.strength = ((f64::from(value) * 100.0).round() / 100.0)
                    .clamp(*CURVE_STRENGTH.start(), *CURVE_STRENGTH.end());
            }
            Self::PointCount(value) => parameters.set_point_count(value.round() as usize),
            Self::Point {
                id,
                coordinates,
                step,
            } => parameters.set_point(id, coordinates, step),
            Self::RemovePoint(id) => {
                if parameters.remove_point(id) {
                    *kind = Curve::Linear;
                }
            }
        }
    }
}

#[derive(Debug, Clone)]
pub(in crate::ui) enum BindingEdit {
    Target(Target),
    Turbo(bool),
    PassThroughShift(bool),
    Number(NumberParameter<ButtonBinding>, f32),
    Toggle(bool),
}

impl BindingEdit {
    pub(super) fn apply(
        self,
        binding: &mut ButtonBinding,
        device: &DeviceDefinition,
        layer: usize,
    ) {
        match self {
            Self::Target(target)
                if target.is_supported_by(device)
                    && !matches!(target, Target::System { system } if system.layer() == layer) =>
            {
                binding.target = target;
                if !matches!(binding.target, Target::System { .. }) {
                    binding.pass_through_shift = false;
                }
                if matches!(binding.target, Target::System { .. }) {
                    binding.turbo = false;
                }
            }
            Self::Turbo(value) if !matches!(binding.target, Target::System { .. }) => {
                binding.turbo = value
            }
            Self::PassThroughShift(value) if matches!(binding.target, Target::System { .. }) => {
                binding.pass_through_shift = value
            }
            Self::Number(parameter, value) => parameter.edit(binding, value),
            Self::Toggle(value) => binding.toggle = value,
            _ => {}
        }
    }
}
