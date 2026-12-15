//! 映射页面的编辑事件与后台任务结果。

use padnorm_core::files::catalog::Snapshot;
use padnorm_core::mapping::ButtonBinding;
use padnorm_core::mapping::Curve;
use padnorm_core::mapping::NumberParameter;
use padnorm_core::mapping::StickConfig;
use padnorm_core::mapping::Target;
use padnorm_core::mapping::TouchpadAction;
use padnorm_core::mapping::TouchpadId;
use padnorm_core::mapping::TouchpadRegion;
use padnorm_core::mapping::TriggerConfig;
use padnorm_core::mapping::TriggerOutput;
use padnorm_core::mapping::gamepad::CURVE_STRENGTH;
use padnorm_core::mapping::gamepad::CurveParameters;
use padnorm_core::mapping::gamepad::PressSource;
use padnorm_core::mapping::gamepad::models::OutputKind;
use padnorm_core::plugins::PluginItemRef;
use padnorm_core::settings::profile::PluginSlot;
use padnorm_message::Text;
use padnorm_plugin_api::ConfigValue;

use super::super::view::diagram;
use super::Selection;

#[derive(Debug, Clone)]
pub(in crate::ui) enum Message {
    DiagramRequested(Box<diagram::Request>),
    DiagramReady(Result<std::sync::Arc<diagram::Prepared>, Text>),
    Select(Selection),
    Layer(usize),
    OutputModel(Option<OutputKind>),
    TouchpadSplit(TouchpadId, bool),
    Binding(PressSource, BindingEdit),
    TouchpadEnabled(TouchpadRegion, TouchpadAction, bool),
    Curve(CurveEdit),
    StickNumber(NumberParameter<StickConfig>, f32),
    TriggerNumber(NumberParameter<TriggerConfig>, f32),
    InvertY(bool),
    Circular(bool),
    StickPlugin(Option<padnorm_core::plugins::StickTarget>),
    TriggerPlugin(Option<padnorm_core::plugins::TriggerTarget>),
    PluginConfig(usize, PluginSlot, PluginItemRef, String, ConfigValue),
    TriggerOutput(TriggerOutput),
    DefaultActuation(bool),
    QuickTrigger(bool),
    ResetSelected,
    Discard,
    Save,
    /// 保存完成结果；配置操作的 Written/Exported/Imported 已迁去 Catalog。
    Saved(Result<Box<Snapshot>, Text>),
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
    pub(super) fn apply(self, binding: &mut ButtonBinding, output: OutputKind, layer: usize) {
        match self {
            Self::Target(target)
                if target.is_supported_by(output)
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
