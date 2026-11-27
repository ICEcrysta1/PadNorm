//! 逐帧处理抽象输入、Shift 层和映射输出。

mod contributions;

use std::time::Duration;
use std::time::Instant;

use padnorm_plugin_api::Control;
use padnorm_plugin_api::InputState;
use padnorm_plugin_api::OutputFrame;
use padnorm_plugin_api::Processor;
use padnorm_plugin_api::StickOutput;
use padnorm_plugin_api::{AxisOutput, ButtonState};

use super::super::keyboard::State as KeyboardState;
use super::super::mouse::State as MouseState;
use super::super::system;
use super::AxisInput;
use super::ButtonBinding;
use super::GamepadButton;
use super::Target;
use super::controls::axes;
use super::controls::axes::AxisTable;
use super::controls::buttons::ButtonBehavior;
use super::controls::touchpad;
use super::device::models::InputCapabilities;
use super::{Axis, AxisConfig, PressSource, PressTable, TouchpadAction, TouchpadSide};
use crate::settings::profile::Layer;
use crate::settings::profile::Profile;
use contributions::LayerPlugins;
use contributions::Output;
use contributions::PluginOwners;

/// 所有协议按固定物理源索引提供快照；只有活动层会生成输出。
pub(in crate::mapping) struct Sources {
    pub(in crate::mapping) bindings: PressTable<Option<ButtonBinding>>,
    pub(in crate::mapping) down: PressTable<bool>,
}

/// 实体控件集合编译期固定，用定长数组承载；None 表示设备不支持该控件。
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct RawInput {
    buttons: PressTable<Option<ButtonState>>,
    axes: AxisTable<Option<AxisInput>>,
}

impl RawInput {
    #[cfg(windows)]
    pub(in crate::mapping::gamepad) fn capabilities(
        &self,
        touchpad: bool,
    ) -> super::device::models::InputCapabilities {
        super::device::models::InputCapabilities::new(
            GamepadButton::ALL
                .into_iter()
                .filter(|&button| self.control(button).is_some()),
            Axis::ALL
                .into_iter()
                .filter(|&axis| self.control(axis).is_some()),
            touchpad,
        )
    }

    #[expect(clippy::disallowed_methods, reason = "这里是统一的实体控件读取入口。")]
    pub(in crate::mapping::gamepad) fn control<K: InputKey>(&self, key: K) -> Option<K::State> {
        key.read_sample(self)
    }

    #[expect(
        clippy::disallowed_methods,
        reason = "这里是设备适配层写入抽象控件的统一入口。"
    )]
    pub(in crate::mapping::gamepad) fn set_control<K: InputKey>(
        &mut self,
        key: K,
        state: K::State,
    ) {
        key.write_sample(self, state);
    }
}

/// 控件身份决定状态类型，后端和映射器通过 RawInput 的同一个入口读写。
pub(in crate::mapping::gamepad) trait InputKey {
    type State;
    fn read_sample(self, input: &RawInput) -> Option<Self::State>;
    fn write_sample(self, input: &mut RawInput, state: Self::State);
}

impl InputKey for Axis {
    type State = AxisInput;

    fn read_sample(self, input: &RawInput) -> Option<AxisInput> {
        input.axes[self]
    }

    fn write_sample(self, input: &mut RawInput, state: AxisInput) {
        debug_assert_eq!(self.kind(), state.kind());
        input.axes[self] = Some(state);
    }
}

impl InputKey for GamepadButton {
    type State = ButtonState;

    fn read_sample(self, input: &RawInput) -> Option<ButtonState> {
        if let Some(axis) = self.trigger_axis() {
            input.control(axis).and_then(AxisInput::trigger)
        } else {
            input.buttons[self.into()]
        }
    }

    fn write_sample(self, input: &mut RawInput, state: ButtonState) {
        if let Some(axis) = self.trigger_axis() {
            input.set_control(axis, AxisInput::Trigger(state));
        } else {
            input.buttons[self.into()] = Some(state);
        }
    }
}

/// 插件边界仍使用映射表快照；不支持的控件不出现在表中。
impl From<RawInput> for InputState {
    fn from(raw: RawInput) -> Self {
        let mut state = Self::default();
        for button in GamepadButton::ALL {
            if let (Control::Button(button), Some(value)) = (button.control(), raw.control(button))
            {
                state.buttons.insert(button, value);
            }
        }
        state.axes.extend(
            Axis::ALL
                .into_iter()
                .filter_map(|axis| raw.control(axis).map(|value| (axis, value))),
        );
        state
    }
}

/// 实体输入与触摸分区只在读入时生成一次，插件共享同一份原始控件快照。
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Input {
    pub(crate) raw: RawInput,
    pub(crate) touched: [bool; 2],
}

#[derive(PartialEq)]
pub(crate) struct GamepadOutput {
    buttons: PressTable<ButtonState>,
    axes: AxisTable<AxisOutput>,
    pub(crate) suppress_touch: [bool; 2],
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
        StickOutput {
            position: [0.0; 2],
            boundary: padnorm_plugin_api::StickBoundary::Square,
            quantization: padnorm_plugin_api::Quantization::Nearest,
        }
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
    fn prepare(
        &mut self,
        profile: &Layer,
        physical: &PressTable<ButtonState>,
        bindings: &PressTable<Option<ButtonBinding>>,
    ) -> Sources {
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
        Sources {
            bindings: *bindings,
            down: PressTable::from_fn(|source| self.prepared[source].pressed),
        }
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
        sources: &Sources,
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
                if let Some(binding) = sources.bindings[source].filter(|_| !consumed[source]) {
                    let trigger = source.output_button().trigger_axis();
                    let raw = trigger
                        .and_then(|axis| raw.control(axis))
                        .and_then(AxisInput::trigger);
                    let (mapped, travel) = self.behavior[source].process_with_travel(
                        state,
                        raw.map_or(state.value, |state| state.value),
                        &binding,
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

pub(crate) struct Mapper {
    layers: [LayerState; 4],
    shifts: system::State,
    last_input: Option<Input>,
    touchpad: touchpad::TouchpadState,
    started: Instant,
    consumed: PressTable<bool>,
    output: Output,
    profiles: [Layer; 4],
    capabilities: Option<InputCapabilities>,
    /// 绑定与直通判定只随配置变化，替换时解析一次，逐帧共享。
    bindings: [PressTable<Option<ButtonBinding>>; 4],
    identity: [bool; 4],
    /// 插件绑定的身份、来源、曲线与局部配置随配置或注册表快照预计算。
    plugin_bindings: [LayerPlugins; 4],
    invalidated_plugins: std::collections::BTreeSet<usize>,
    plugin_owners: PluginOwners,
}

impl Mapper {
    pub(crate) fn new(profile: Profile) -> Self {
        let identity = profile.layers.each_ref().map(Self::layer_identity);
        let mut mapper = Self {
            profiles: profile.layers,
            capabilities: None,
            layers: std::array::from_fn(|_| LayerState::default()),
            shifts: system::State::default(),
            last_input: None,
            touchpad: touchpad::TouchpadState::default(),
            started: Instant::now(),
            consumed: PressTable::default(),
            output: Output::default(),
            bindings: Default::default(),
            identity,
            plugin_bindings: Default::default(),
            invalidated_plugins: std::collections::BTreeSet::new(),
            plugin_owners: PluginOwners::default(),
        };
        mapper.prepare_source_bindings();
        mapper.prepare_plugin_bindings();
        mapper
    }

    fn prepare_source_bindings(&mut self) {
        self.bindings = self.profiles.each_ref().map(|layer| {
            PressTable::from_fn(|source| {
                if self
                    .capabilities
                    .is_none_or(|capabilities| capabilities.supports(source))
                {
                    layer.source_binding(source)
                } else {
                    None
                }
            })
        });
    }

    /// 直通只取决于配置：所有绑定指向自身且无切换/连发，触摸板无绑定。
    fn layer_identity(layer: &Layer) -> bool {
        layer.buttons.iter().all(|(&button, binding)| {
            binding.target == button.into() && !binding.toggle && !binding.turbo
        }) && layer
            .touchpad
            .as_ref()
            .is_none_or(|touchpad| touchpad.bindings().next().is_none())
    }

    pub(crate) fn set_input_capabilities(&mut self, capabilities: InputCapabilities) {
        if self.capabilities != Some(capabilities) {
            self.capabilities = Some(capabilities);
            self.prepare_source_bindings();
            self.prepare_plugin_bindings();
            self.invalidate_layer_plugins(&[self.shifts.layer]);
        }
    }

    pub(crate) fn replace(&mut self, profile: Profile) {
        let changed = self.profiles != profile.layers;
        let registry = self.output.registry.clone();
        let input = self.last_input.take();
        let touchpad = std::mem::take(&mut self.touchpad);
        let capabilities = self.capabilities;
        *self = Self::new(profile);
        self.capabilities = capabilities;
        self.prepare_source_bindings();
        self.set_plugin_registry(registry);
        self.touchpad = touchpad;
        self.last_input = input;
        if changed {
            self.invalidated_plugins.clear();
            self.invalidate_layer_plugins(&[0, 1, 2, 3]);
        }
        if let Some(sources) = self.prepare() {
            self.shifts.previous = sources.map(|source| source.down);
            self.layers[0].reset(&self.shifts.previous[0]);
        }
    }

    fn prepare(&mut self) -> Option<[Sources; 4]> {
        let input = self.last_input.as_ref()?;
        let (regions, fallback) = self.touchpad.process(
            input.touched,
            input
                .raw
                .control(GamepadButton::TouchpadClick)
                .unwrap_or_default()
                .pressed,
        );
        let physical = PressTable::from_fn(|source| {
            if self
                .capabilities
                .is_some_and(|capabilities| !capabilities.supports(source))
            {
                return ButtonState::default();
            }
            let pressed = match source {
                PressSource::Button(GamepadButton::TouchpadClick) => fallback,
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
        Some(std::array::from_fn(|index| {
            self.layers[index].prepare(&self.profiles[index], &physical, &self.bindings[index])
        }))
    }

    pub(crate) fn apply(&mut self, input: Input, contributions: &[OutputFrame]) -> GamepadOutput {
        self.last_input = Some(input);
        self.reapply(contributions).expect("映射前已收到输入")
    }

    pub(crate) fn reapply(&mut self, contributions: &[OutputFrame]) -> Option<GamepadOutput> {
        self.apply_at(self.started.elapsed(), contributions)
    }

    fn apply_at(&mut self, now: Duration, contributions: &[OutputFrame]) -> Option<GamepadOutput> {
        let sources = self.prepare()?;
        let previous = self.shifts.layer;
        let baseline = self.shifts.previous;
        self.consumed = self.shifts.update(&sources);
        let layer = self.shifts.layer;
        let switched = previous != layer;
        if switched {
            self.invalidate_layer_plugins(&[previous, layer]);
            self.output.button_owners.clear();
            self.plugin_owners = PluginOwners::default();
            self.layers[layer].reset(&baseline[layer]);
        }
        let raw = &self.last_input.as_ref().expect("映射前已收到输入").raw;
        self.layers[layer].process(&sources[layer], &self.consumed, raw, now);
        // 切层当帧撤销旧层贡献；新层结果由后续归并从运行时取得。
        Some(self.remix(if switched { &[] } else { contributions }))
    }

    /// 异步插件结果只重做归并，不重复执行切换或连发。
    pub(crate) fn remix(&mut self, contributions: &[OutputFrame]) -> GamepadOutput {
        let input = self.last_input.as_ref().expect("映射前已收到输入");
        let profile = &self.profiles[self.shifts.layer];
        let bindings = &self.bindings[self.shifts.layer];
        let layer = &mut self.layers[self.shifts.layer];
        let output = &mut self.output;
        output.prepare();
        for axis in Axis::ALL {
            layer.triggers[axis].direct = None;
        }
        for source in PressSource::all() {
            let Some(binding) = bindings[source].filter(|_| !self.consumed[source]) else {
                continue;
            };
            let state = layer.states[source];
            let button = source.output_button();
            let (target, contribution) = if let Target::Plugin { plugin } = binding.target {
                output.record_plugin_button(
                    source,
                    plugin,
                    state,
                    layer.behavior[source].held(&binding),
                );
                (
                    button.into(),
                    output.plugin_button(plugin, source, contributions),
                )
            } else {
                (binding.target, ButtonState::default())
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
                let contribution = if self
                    .capabilities
                    .is_none_or(|capabilities| capabilities.has_axis(axis))
                {
                    output.stick_contribution(config, contributions)
                } else {
                    Default::default()
                };
                AxisOutput::Stick(config.with_plugin(state, contribution))
            }
            AxisConfig::Trigger(config) => {
                let button = GamepadButton::for_axis(axis).expect("扳机提供按压映射身份");
                let trigger = &mut layer.triggers[axis];
                // 附加插件无结果时，保留实体映射和实体快速触发状态。
                trigger.output = trigger.input;
                let source = button.into();
                if !self.consumed[source]
                    && self
                        .capabilities
                        .is_none_or(|capabilities| capabilities.has_axis(axis))
                {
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
        let identity = !PressSource::all().any(|source| self.consumed[source])
            && self.identity[self.shifts.layer];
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

        GamepadOutput {
            buttons: output.buttons,
            axes,
            suppress_touch: TouchpadSide::ALL.map(|side| {
                let source = PressSource::Touchpad(side, TouchpadAction::Touch);
                !input
                    .raw
                    .control(GamepadButton::TouchpadClick)
                    .unwrap_or_default()
                    .pressed
                    && (self.consumed[source] || bindings[source].is_some())
            }),
        }
    }

    pub(crate) fn keyboard_state(&self) -> KeyboardState {
        self.output.keyboard
    }

    pub(crate) fn mouse_state(&self) -> MouseState {
        self.output.mouse
    }
}

#[cfg(test)]
#[path = "../../../../tests/src/mapping/gamepad/mapper/mod_test.rs"]
mod tests;
