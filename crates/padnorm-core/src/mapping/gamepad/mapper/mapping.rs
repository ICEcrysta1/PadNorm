//! 逐帧处理抽象输入、Shift 层和映射输出。

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::Duration;
use std::time::Instant;

use padnorm_plugin_api::AxisOutput;
use padnorm_plugin_api::ButtonState;
use padnorm_plugin_api::OutputFrame;
use padnorm_plugin_api::Processor;
use padnorm_plugin_api::StickOutput;

use super::contributions::LayerPlugins;
use super::contributions::Output;
use super::contributions::PluginOwners;
use crate::mapping::gamepad::Axis;
use crate::mapping::gamepad::AxisConfig;
use crate::mapping::gamepad::AxisInput;
use crate::mapping::gamepad::ButtonBinding;
use crate::mapping::gamepad::GamepadButton;
use crate::mapping::gamepad::PressSource;
use crate::mapping::gamepad::PressTable;
use crate::mapping::gamepad::Target;
use crate::mapping::gamepad::TouchpadAction;
use crate::mapping::gamepad::TouchpadSide;
use crate::mapping::gamepad::controls::axes;
use crate::mapping::gamepad::controls::axes::AxisTable;
use crate::mapping::gamepad::controls::buttons::ButtonBehavior;
use crate::mapping::gamepad::controls::touchpad;
use crate::mapping::gamepad::device::models::InputCapabilities;
use crate::mapping::gamepad::inputs::Input;
use crate::mapping::gamepad::inputs::RawInput;
use crate::mapping::keyboard::State as KeyboardState;
use crate::mapping::mouse::State as MouseState;
use crate::mapping::system;
use crate::plugins::Registry;
use crate::settings::profile::Layer;
use crate::settings::profile::Profile;

#[derive(PartialEq)]
pub(crate) struct GamepadOutput {
    buttons: PressTable<ButtonState>,
    axes: AxisTable<AxisOutput>,
    pub(crate) suppress_touch: [bool; 2],
}

const NEUTRAL_STICK: StickOutput = StickOutput {
    position: [0.0; 2],
    boundary: padnorm_plugin_api::StickBoundary::Square,
    quantization: padnorm_plugin_api::Quantization::Nearest,
};

impl Default for GamepadOutput {
    fn default() -> Self {
        Self {
            buttons: PressTable::default(),
            axes: AxisTable::from_fn(|axis| match axis.kind() {
                padnorm_plugin_api::AxisKind::Stick => AxisOutput::Stick(NEUTRAL_STICK),
                padnorm_plugin_api::AxisKind::Trigger => {
                    AxisOutput::Trigger(ButtonState::default())
                }
            }),
            suppress_touch: [false; 2],
        }
    }
}

impl GamepadOutput {
    pub(crate) fn button(&self, button: GamepadButton) -> ButtonState {
        if let Some(axis) = button.trigger_axis()
            && let AxisOutput::Trigger(state) = self.axis(axis)
        {
            return state;
        }
        self.buttons[button.into()]
    }

    pub(crate) fn axis(&self, axis: Axis) -> AxisOutput {
        self.axes[axis]
    }

    pub(crate) fn stick(&self, axis: Axis) -> StickOutput {
        if let AxisOutput::Stick(state) = self.axis(axis) {
            return state;
        }
        NEUTRAL_STICK
    }
}

#[derive(Default)]
struct TriggerRuntime {
    input: axes::TriggerState,
    output: axes::TriggerState,
    baseline: axes::TriggerState,
    travel: ButtonState,
    direct: Option<ButtonState>,
}

#[derive(Default)]
struct LayerState {
    behavior: PressTable<ButtonBehavior>,
    triggers: AxisTable<TriggerRuntime>,
    prepared: PressTable<ButtonState>,
    states: PressTable<ButtonState>,
}

impl LayerState {
    fn prepare(&mut self, profile: &Layer, physical: &PressTable<ButtonState>) -> PressTable<bool> {
        self.prepared = *physical;
        for (axis, config) in profile.axes() {
            if let (Some(button), AxisConfig::Trigger(config)) =
                (GamepadButton::for_axis(axis), config)
            {
                let state = &mut self.prepared[button.into()];
                (state.value, state.pressed) =
                    self.triggers[axis]
                        .input
                        .process(config, state.value, state.pressed);
            }
        }
        PressTable::from_fn(|source| self.prepared[source].pressed)
    }

    fn reset(&mut self, previous: &PressTable<bool>) {
        for axis in Axis::ALL {
            let trigger = &mut self.triggers[axis];
            trigger.output = trigger.input;
        }
        for source in PressSource::all() {
            self.behavior[source].reset(ButtonState {
                pressed: previous[source],
                value: 0,
            });
        }
    }

    fn process(
        &mut self,
        bindings: &PressTable<Option<ButtonBinding>>,
        consumed: &PressTable<bool>,
        raw: &RawInput,
        now: Duration,
    ) {
        // 同一次映射中，异步回填从同一个快速触发基线重算。
        for axis in Axis::ALL {
            let trigger = &mut self.triggers[axis];
            trigger.baseline = trigger.output;
            trigger.travel = ButtonState::default();
        }
        for source in PressSource::all() {
            let state = self.prepared[source];
            self.states[source] =
                if let Some(binding) = bindings[source].as_ref().filter(|_| !consumed[source]) {
                    let trigger = source.output_button().trigger_axis();
                    let raw = trigger
                        .and_then(|axis| raw.control(axis))
                        .and_then(AxisInput::trigger);
                    let (mapped, travel) = self.behavior[source].process_with_travel(
                        state,
                        raw.map_or(state.value, |state| state.value),
                        binding,
                        now,
                    );
                    if let (Some(axis), Some(raw)) = (trigger, raw) {
                        let pressed = if binding.toggle || binding.turbo {
                            mapped.pressed
                        } else {
                            raw.pressed
                        };
                        self.triggers[axis].travel = ButtonState {
                            pressed,
                            value: travel,
                        };
                    }
                    mapped
                } else {
                    self.behavior[source].reset(state);
                    ButtonState::default()
                };
        }
    }
}

/// 配置替换时重置的映射状态，与设备会话及输入基线独立。
pub(super) struct MappingState {
    layers: [LayerState; 4],
    pub(super) shifts: system::State,
    started: Instant,
    consumed: PressTable<bool>,
    pub(super) invalidated_plugins: BTreeSet<usize>,
    pub(super) plugin_owners: PluginOwners,
}

impl Default for MappingState {
    fn default() -> Self {
        Self {
            layers: Default::default(),
            shifts: Default::default(),
            started: Instant::now(),
            consumed: Default::default(),
            invalidated_plugins: BTreeSet::new(),
            plugin_owners: Default::default(),
        }
    }
}

pub(crate) struct Mapper {
    pub(super) state: MappingState,
    pub(super) last_input: Option<Input>,
    touchpad: touchpad::TouchpadState,
    touchpad_split: bool,
    pub(super) output: Output,
    pub(super) profiles: [Layer; 4],
    pub(super) capabilities: InputCapabilities,
    /// 绑定与直通判定预先解析，逐帧共享。
    pub(super) bindings: [PressTable<Option<ButtonBinding>>; 4],
    identity: [bool; 4],
    /// 插件绑定的身份、来源、曲线与局部配置随配置或注册表快照预计算。
    pub(super) plugin_bindings: [LayerPlugins; 4],
}

impl Mapper {
    pub(crate) fn new(
        profile: Profile,
        capabilities: InputCapabilities,
        registry: Arc<Registry>,
    ) -> Self {
        let touchpad_split = profile.touchpad_split();
        let mut mapper = Self {
            profiles: profile.layers,
            capabilities,
            state: MappingState::default(),
            last_input: None,
            touchpad: touchpad::TouchpadState::default(),
            touchpad_split,
            output: Output::new(registry),
            bindings: Default::default(),
            identity: Default::default(),
            plugin_bindings: Default::default(),
        };
        mapper.prepare_bindings();
        mapper
    }

    fn prepare_bindings(&mut self) {
        let split = self.touchpad_split;
        self.identity = self
            .profiles
            .each_ref()
            .map(|layer| Self::layer_identity(layer, split));
        self.bindings = self.profiles.each_ref().map(|layer| {
            PressTable::from_fn(|source| {
                if !self.capabilities.supports(source) {
                    return None;
                }
                layer.source_binding(source).filter(|binding| match source {
                    PressSource::Touchpad(side, _) => side.accepts_binding(split, binding),
                    PressSource::Button(_) => true,
                })
            })
        });
        self.prepare_plugin_bindings();
    }

    /// 直通只取决于配置：所有绑定指向自身且无切换/连发，触摸板无绑定。
    fn layer_identity(layer: &Layer, split: bool) -> bool {
        layer.buttons.iter().all(|(&button, binding)| {
            binding.target == button.into() && !binding.toggle && !binding.turbo
        }) && layer.touchpad.as_ref().is_none_or(|touchpad| {
            !TouchpadSide::ALL.into_iter().any(|side| {
                TouchpadAction::ALL.into_iter().any(|action| {
                    touchpad.region(side)[action]
                        .as_ref()
                        .is_some_and(|binding| side.accepts_binding(split, binding))
                })
            })
        })
    }

    pub(crate) fn set_input_capabilities(&mut self, capabilities: InputCapabilities) {
        if self.capabilities != capabilities {
            self.capabilities = capabilities;
            self.prepare_bindings();
            self.invalidate_layer_plugins(&[self.state.shifts.layer]);
        }
    }

    pub(crate) fn replace(&mut self, profile: Profile) {
        let split = profile.touchpad_split();
        let mode_changed = self.touchpad_split != split;
        let changed = mode_changed || self.profiles != profile.layers;
        if mode_changed {
            self.invalidate_layer_plugins(&[0, 1, 2, 3]);
        }
        self.touchpad_split = split;
        self.profiles = profile.layers;
        self.prepare_bindings();
        self.state = MappingState {
            invalidated_plugins: std::mem::take(&mut self.state.invalidated_plugins),
            ..MappingState::default()
        };
        self.output.prepare();
        self.output.button_owners.clear();
        if changed {
            self.invalidate_layer_plugins(&[0, 1, 2, 3]);
        }
        if let Some(input) = self.last_input {
            self.state.shifts.previous = self.prepare(&input);
            self.state.layers[0].reset(&self.state.shifts.previous[0]);
        }
    }

    #[cfg(padnorm_desktop)]
    pub(in crate::mapping::gamepad) fn replace_if_changed(&mut self, profile: Profile) {
        if self.profiles != profile.layers || self.touchpad_split != profile.touchpad_split() {
            self.replace(profile);
        }
    }

    fn prepare(&mut self, input: &Input) -> [PressTable<bool>; 4] {
        let click = input
            .raw
            .control(GamepadButton::TouchpadClick)
            .unwrap_or_default()
            .pressed;
        let (regions, fallback) = self.touchpad.process(
            input.touchpad.map(|contact| contact.is_some()),
            click,
            self.touchpad_split,
        );
        let native_click = fallback
            || click
                && !self.capabilities.supports(PressSource::Touchpad(
                    TouchpadSide::Whole,
                    TouchpadAction::Press,
                ));
        let physical = PressTable::from_fn(|source| {
            if !self.capabilities.supports(source) {
                return ButtonState::default();
            }
            let pressed = match source {
                PressSource::Button(GamepadButton::TouchpadClick) => native_click,
                PressSource::Button(button) => {
                    return input.raw.control(button).unwrap_or_default();
                }
                PressSource::Touchpad(side, action) => regions[side.index()][action.index()],
            };
            ButtonState {
                pressed,
                value: if pressed { 255 } else { 0 },
            }
        });
        std::array::from_fn(|index| {
            self.state.layers[index].prepare(&self.profiles[index], &physical)
        })
    }

    pub(crate) fn apply(&mut self, input: Input, contributions: &[OutputFrame]) -> GamepadOutput {
        self.apply_at(input, self.state.started.elapsed(), contributions)
    }

    pub(crate) fn reapply(&mut self, contributions: &[OutputFrame]) -> Option<GamepadOutput> {
        let input = self.last_input?;
        Some(self.apply_at(input, self.state.started.elapsed(), contributions))
    }

    fn apply_at(
        &mut self,
        input: Input,
        now: Duration,
        contributions: &[OutputFrame],
    ) -> GamepadOutput {
        self.last_input = Some(input);
        let sources = self.prepare(&input);
        let previous = self.state.shifts.layer;
        let baseline = self.state.shifts.previous;
        self.state.consumed = self.state.shifts.update(&sources, &self.bindings);
        if !self.touchpad_split {
            // 整板 Shift 捕获的动作也不能从同一次输入进入半区插件。
            for action in TouchpadAction::ALL {
                if self.state.consumed[PressSource::Touchpad(TouchpadSide::Whole, action)] {
                    for half in TouchpadSide::HALVES {
                        self.state.consumed[PressSource::Touchpad(half, action)] = true;
                    }
                }
            }
        }
        let layer = self.state.shifts.layer;
        let switched = previous != layer;
        if switched {
            self.invalidate_layer_plugins(&[previous, layer]);
            self.output.button_owners.clear();
            self.state.plugin_owners = PluginOwners::default();
            self.state.layers[layer].reset(&baseline[layer]);
        }
        self.state.layers[layer].process(
            &self.bindings[layer],
            &self.state.consumed,
            &input.raw,
            now,
        );
        // 切层当帧撤销旧层贡献；新层结果由后续归并从运行时取得。
        self.remix(if switched { &[] } else { contributions })
    }

    /// 异步插件结果只重做归并，不重复执行切换或连发。
    pub(crate) fn remix(&mut self, contributions: &[OutputFrame]) -> GamepadOutput {
        #[expect(
            clippy::expect_used,
            reason = "归并只在完成至少一次实体映射后执行，并沿用缓存的输入"
        )]
        let input = self.last_input.as_ref().expect("映射前已收到输入");
        let active_layer = self.state.shifts.layer;
        let profile = &self.profiles[active_layer];
        let bindings = &self.bindings[active_layer];
        let layer = &mut self.state.layers[active_layer];
        let output = &mut self.output;
        output.prepare();
        for axis in Axis::ALL {
            layer.triggers[axis].direct = None;
        }
        for source in PressSource::all() {
            let Some(binding) = bindings[source]
                .as_ref()
                .filter(|_| !self.state.consumed[source])
            else {
                continue;
            };
            let mut state = layer.states[source];
            let button = source.output_button();
            let (target, contribution) = if let Target::Plugin { plugin } = &binding.target {
                output.record_plugin_button(
                    source,
                    plugin.clone(),
                    state,
                    layer.behavior[source].held(binding),
                );
                if matches!(source, PressSource::Touchpad(_, TouchpadAction::Touch)) {
                    // 轻触提供插件输入，只有插件显式贡献才会产生按键输出。
                    state = ButtonState::default();
                }
                (
                    button.into(),
                    output.plugin_button(plugin, source, contributions),
                )
            } else {
                (binding.target.clone(), ButtonState::default())
            };
            let state =
                if let Some(trigger) = button.trigger_axis().filter(|_| target == button.into()) {
                    layer.triggers[trigger].direct = Some(state);
                    ButtonState::default()
                } else {
                    state
                };
            output.merge(
                target,
                ButtonState {
                    pressed: state.pressed || contribution.pressed,
                    value: state.value.max(contribution.value),
                },
            );
        }

        let axes = AxisTable::from_fn(|axis| match profile.axis(axis) {
            AxisConfig::Stick(config) => {
                let state = input
                    .raw
                    .control(axis)
                    .and_then(AxisInput::stick)
                    .unwrap_or_default();
                let contribution = if self.capabilities.has_axis(axis) {
                    output.stick_contribution(config, contributions)
                } else {
                    Default::default()
                };
                AxisOutput::Stick(config.with_plugin(state, contribution))
            }
            AxisConfig::Trigger(config) => {
                #[expect(clippy::expect_used, reason = "已验证的扳机配置只能绑定到扳机轴")]
                let button = GamepadButton::for_axis(axis).expect("扳机提供按压映射身份");
                let trigger = &mut layer.triggers[axis];
                // 附加插件无结果时，保留实体映射和实体快速触发状态。
                trigger.output = trigger.input;
                let source = button.into();
                if !self.state.consumed[source] && self.capabilities.has_axis(axis) {
                    output.triggers[axis] = input
                        .raw
                        .control(axis)
                        .and_then(AxisInput::trigger)
                        .unwrap_or_default();
                    let mut mapped = trigger.direct.unwrap_or_default();
                    if let Some(contribution) =
                        output.trigger_contribution(axis, config, contributions)
                    {
                        // 其他映射来源已经校准，只处理本轴的原始行程与贡献。
                        let base = trigger
                            .direct
                            .map_or(ButtonState::default(), |_| trigger.travel);
                        let travel =
                            f64::from(base.value.max(contribution.value)) + contribution.delta;
                        let mut processor = trigger.baseline;
                        (mapped.value, mapped.pressed) =
                            processor.process_travel(config, travel, base.pressed);
                        trigger.output = processor;
                        mapped.pressed |= contribution.pressed;
                    }
                    output.merge(button.into(), mapped);
                }
                AxisOutput::Trigger(std::mem::take(&mut output.buttons[source]))
            }
        });

        // 直通时保留实体的方向组合；参与映射时，相反方向互相抵消。
        let identity = !PressSource::all().any(|source| self.state.consumed[source])
            && self.identity[active_layer];
        if !identity {
            for [a, b] in [
                [GamepadButton::DpadUp, GamepadButton::DpadDown],
                [GamepadButton::DpadLeft, GamepadButton::DpadRight],
            ] {
                if output.buttons[a.into()].pressed && output.buttons[b.into()].pressed {
                    output.buttons[a.into()] = ButtonState::default();
                    output.buttons[b.into()] = ButtonState::default();
                }
            }
        }

        let touch_mapped = |side| {
            let source = PressSource::Touchpad(side, TouchpadAction::Touch);
            self.state.consumed[source] || bindings[source].is_some()
        };
        let whole_mapped = touch_mapped(TouchpadSide::Whole);
        let clicked = input
            .raw
            .control(GamepadButton::TouchpadClick)
            .unwrap_or_default()
            .pressed;
        GamepadOutput {
            buttons: output.buttons,
            axes,
            suppress_touch: TouchpadSide::HALVES
                .map(|half| !clicked && (whole_mapped || touch_mapped(half))),
        }
    }

    pub(crate) fn keyboard_state(&self) -> KeyboardState {
        self.output.keyboard
    }

    pub(crate) fn mouse_state(&self) -> MouseState {
        self.output.mouse
    }

    #[cfg(padnorm_desktop)]
    pub(in crate::mapping::gamepad) fn clear_output(&mut self) {
        self.output.prepare();
    }
}

#[cfg(test)]
#[path = "../../../../tests/src/mapping/gamepad/mapper/mapping_test.rs"]
mod tests;
