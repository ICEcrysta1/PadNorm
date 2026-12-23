//! 逐帧处理抽象输入、Shift 层和映射输出。

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::Duration;
use std::time::Instant;

use padnorm_gamepad::AxisOutput;
use padnorm_gamepad::GamepadOutput;
use padnorm_gamepad::inputs::RawInput;
use padnorm_gamepad::models::InputCapabilities;
use padnorm_plugin_api::ButtonState;
use padnorm_plugin_api::OutputFrame;

use super::contributions::LayerPlugins;
use super::contributions::Output;
use super::contributions::PluginOwners;
use super::contributions::merge_button;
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
use crate::mapping::gamepad::Touchpads;
use crate::mapping::gamepad::controls::axes;
use crate::mapping::gamepad::controls::axes::AxisTable;
use crate::mapping::gamepad::controls::buttons::ButtonBehavior;
use crate::mapping::keyboard::State as KeyboardState;
use crate::mapping::mouse::State as MouseState;
use crate::mapping::system;
use crate::plugins::Registry;
use crate::settings::profile::Layer;
use crate::settings::profile::Profile;

const LAYER_COUNT: usize = system::Button::ALL.len();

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
                (state.value, state.pressed) = self.triggers[axis].input.process(
                    config,
                    f64::from(state.value),
                    state.pressed,
                );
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
            self.behavior[source].reset(previous[source]);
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
                    let (mapped, travel) = self.behavior[source].process(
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
                    self.behavior[source].reset(state.pressed);
                    ButtonState::default()
                };
        }
    }
}

/// 同一设备会话内，未改变的绑定沿用原有按压状态和连发时钟。
pub(super) struct MappingState {
    layers: [LayerState; LAYER_COUNT],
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
    pub(super) last_input: RawInput,
    touchpad_split: Touchpads<bool>,
    pub(super) output: Output,
    pub(super) profiles: [Layer; LAYER_COUNT],
    pub(super) capabilities: InputCapabilities,
    pub(super) bindings: [PressTable<Option<ButtonBinding>>; LAYER_COUNT],
    /// 仅在绑定重建时计算，挂接失败或端点断开不会消耗需求。
    #[cfg(all(padnorm_desktop, not(padnorm_uinput)))]
    pub(in crate::mapping::gamepad) input_devices: (bool, bool),
    /// 插件绑定的身份、来源、曲线与局部配置随配置或注册表快照预计算。
    pub(super) plugin_bindings: [LayerPlugins; LAYER_COUNT],
}

impl Mapper {
    pub(crate) fn new(
        profile: Profile,
        capabilities: InputCapabilities,
        registry: Arc<Registry>,
    ) -> Self {
        let touchpad_split = profile.touchpad_split;
        let mut mapper = Self {
            profiles: profile.layers,
            capabilities,
            state: MappingState::default(),
            last_input: RawInput::default(),
            touchpad_split,
            output: Output::new(registry),
            bindings: Default::default(),
            #[cfg(all(padnorm_desktop, not(padnorm_uinput)))]
            input_devices: (false, false),
            plugin_bindings: Default::default(),
        };
        mapper.prepare_bindings();
        mapper
    }

    fn prepare_bindings(&mut self) {
        let split = self.touchpad_split;
        #[cfg(all(padnorm_desktop, not(padnorm_uinput)))]
        let (mut keyboard, mut mouse) = (false, false);
        self.bindings = self.profiles.each_ref().map(|layer| {
            PressTable::from_fn(|source| {
                if !self.capabilities.supports(source) {
                    return None;
                }
                let binding = layer.binding(source);
                match source {
                    PressSource::Touchpad(region, _) if !region.is_active(split) => None,
                    PressSource::Touchpad(_, TouchpadAction::Press) if binding.is_none() => {
                        Some(ButtonBinding::identity(GamepadButton::Touchpad))
                    }
                    _ => {
                        let binding = binding?;
                        #[cfg(all(padnorm_desktop, not(padnorm_uinput)))]
                        match binding.target {
                            Target::Keyboard { .. } => keyboard = true,
                            Target::Mouse { .. } => mouse = true,
                            _ => {}
                        }
                        Some(binding.clone())
                    }
                }
            })
        });
        #[cfg(all(padnorm_desktop, not(padnorm_uinput)))]
        {
            self.input_devices = (keyboard, mouse);
        }
        self.prepare_plugin_bindings();
    }

    pub(crate) fn set_input_capabilities(&mut self, capabilities: InputCapabilities) {
        if self.capabilities != capabilities {
            self.invalidate_layer_plugins([self.state.shifts.layer]);
            self.capabilities = capabilities;
            self.prepare_bindings();
            self.invalidate_layer_plugins([self.state.shifts.layer]);
        }
    }

    pub(crate) fn replace(&mut self, profile: Profile) {
        let split_changed = self.touchpad_split != profile.touchpad_split;
        if !split_changed && self.profiles == profile.layers {
            return;
        }
        let active = self.state.shifts.layer;
        let active_changed = split_changed || self.profiles[active] != profile.layers[active];
        if active_changed {
            self.invalidate_layer_plugins([active]);
        }
        let old = std::mem::take(&mut self.bindings);
        self.touchpad_split = profile.touchpad_split;
        self.profiles = profile.layers;
        self.prepare_bindings();
        // 用同一份实体采样重算按压基线，阈值变化本身不能产生按下沿。
        let baseline = self.prepare();
        for (index, bindings) in old.iter().enumerate() {
            for source in PressSource::all() {
                let pressed = baseline[index][source];
                let behavior = &mut self.state.layers[index].behavior[source];
                if bindings[source] == self.bindings[index][source] {
                    behavior.rebase(pressed);
                } else {
                    behavior.reset(pressed);
                    self.state.shifts.unbind(index, source);
                }
            }
        }
        self.state.shifts.previous = baseline;
        if self.state.shifts.layer != active {
            self.enter_layer(active, &baseline);
        } else if active_changed {
            self.state.plugin_owners = PluginOwners::default();
            self.invalidate_layer_plugins([active]);
        }
    }

    fn enter_layer(&mut self, previous: usize, baseline: &[PressTable<bool>; LAYER_COUNT]) {
        let layer = self.state.shifts.layer;
        self.invalidate_layer_plugins([previous, layer]);
        self.state.plugin_owners = PluginOwners::default();
        self.state.layers[layer].reset(&baseline[layer]);
    }

    fn prepare(&mut self) -> [PressTable<bool>; LAYER_COUNT] {
        let physical = self
            .last_input
            .press_states(self.capabilities, self.touchpad_split);
        std::array::from_fn(|index| {
            self.state.layers[index].prepare(&self.profiles[index], &physical)
        })
    }

    pub(crate) fn apply(
        &mut self,
        input: RawInput,
        contributions: &[OutputFrame],
    ) -> GamepadOutput {
        self.last_input = input;
        self.reapply(contributions)
    }

    pub(crate) fn reapply(&mut self, contributions: &[OutputFrame]) -> GamepadOutput {
        self.apply_at(self.state.started.elapsed(), contributions)
    }

    fn apply_at(&mut self, now: Duration, contributions: &[OutputFrame]) -> GamepadOutput {
        let sources = self.prepare();
        let previous = self.state.shifts.layer;
        let baseline = self.state.shifts.previous;
        self.state.consumed = self.state.shifts.update(&sources, &self.bindings);
        let layer = self.state.shifts.layer;
        let switched = previous != layer;
        if switched {
            self.enter_layer(previous, &baseline);
        }
        self.state.layers[layer].process(
            &self.bindings[layer],
            &self.state.consumed,
            &self.last_input,
            now,
        );
        // 切层当帧撤销旧层贡献；新层结果由后续归并从运行时取得。
        self.remix(if switched { &[] } else { contributions })
    }

    /// 插件读取当前层已经过连发和切换处理的状态，按住期间的脉冲间隔仍保留归属。
    pub(super) fn plugin_button_input(&self, source: PressSource) -> (ButtonState, bool) {
        let index = self.state.shifts.layer;
        let layer = &self.state.layers[index];
        let state = layer.states[source];
        let held = !self.state.consumed[source]
            && self.bindings[index][source]
                .as_ref()
                .is_some_and(|binding| layer.behavior[source].held(binding) || state.value != 0);
        (state, held)
    }

    /// 异步插件结果只重做归并，不重复执行切换或连发。
    pub(crate) fn remix(&mut self, contributions: &[OutputFrame]) -> GamepadOutput {
        let input = &self.last_input;
        let active_layer = self.state.shifts.layer;
        let profile = &self.profiles[active_layer];
        let bindings = &self.bindings[active_layer];
        let plugins = &self.plugin_bindings[active_layer];
        let layer = &mut self.state.layers[active_layer];
        let output = &mut self.output;
        output.prepare();
        if input.unlocated_press(self.capabilities, self.touchpad_split) {
            output.buttons[GamepadButton::Touchpad.into()] = ButtonState {
                pressed: true,
                value: 255,
            };
        }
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
            let state = layer.states[source];
            let button = source.output_button();
            let gamepad = match binding.target {
                Target::Keyboard { keyboard } if state.pressed => {
                    output.keyboard.press(keyboard);
                    continue;
                }
                Target::Mouse { mouse } if state.pressed => {
                    output.mouse.press(mouse);
                    continue;
                }
                Target::Keyboard { .. } | Target::Mouse { .. } | Target::System { .. } => continue,
                Target::Gamepad { gamepad } => gamepad,
                Target::Plugin { .. } => {
                    if let Some(contribution) = plugins.button_contribution(
                        source,
                        &self.state.plugin_owners,
                        contributions,
                    ) {
                        merge_button(&mut output.buttons[button.into()], contribution);
                    }
                    // 轻触只提交插件输入，按键输出必须来自插件的显式贡献。
                    if matches!(source, PressSource::Touchpad(_, TouchpadAction::Touch)) {
                        continue;
                    }
                    button
                }
            };
            if gamepad == button
                && let Some(axis) = button.trigger_axis()
            {
                layer.triggers[axis].direct = Some(state);
            } else {
                merge_button(&mut output.buttons[gamepad.into()], state);
            }
        }

        let axes = AxisTable::from_fn(|axis| match profile.axis(axis) {
            AxisConfig::Stick(config) => {
                let (state, contribution) = if self.capabilities.has_axis(axis) {
                    let state = input
                        .control(axis)
                        .and_then(AxisInput::stick)
                        .unwrap_or_default();
                    (
                        state,
                        plugins
                            .stick_contribution(axis, contributions)
                            .unwrap_or_default(),
                    )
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
                        .control(axis)
                        .and_then(AxisInput::trigger)
                        .unwrap_or_default();
                    let mut mapped = trigger.direct.unwrap_or_default();
                    if let Some(contribution) =
                        plugins.trigger_contribution(axis, output.triggers[axis], contributions)
                    {
                        // 其他映射来源已经校准，只处理本轴的原始行程与贡献。
                        let base = trigger
                            .direct
                            .map_or(ButtonState::default(), |_| trigger.travel);
                        let travel =
                            f64::from(base.value.max(contribution.value)) + contribution.delta;
                        let mut processor = trigger.baseline;
                        (mapped.value, mapped.pressed) =
                            processor.process(config, travel, base.pressed);
                        trigger.output = processor;
                        mapped.pressed |= contribution.pressed;
                    }
                    merge_button(&mut output.buttons[source], mapped);
                }
                AxisOutput::Trigger(std::mem::take(&mut output.buttons[source]))
            }
        });

        let touchpads = Touchpads::from_fn(|id| {
            if self.capabilities.touchpad(id).fingers == 0 {
                return None;
            }
            Some(input.touchpads[id].contacts.map(|slot| {
                slot.filter(|contact| {
                    let side = if self.touchpad_split[id] {
                        TouchpadSide::half_at(contact.x)
                    } else {
                        TouchpadSide::Whole
                    };
                    let source = PressSource::Touchpad(id.region(side), TouchpadAction::Touch);
                    // 按压与轻触互斥，只有当前有效的轻触映射可以占用坐标。
                    if !layer.prepared[source].pressed {
                        return true;
                    }
                    let mapped = match bindings[source].as_ref().map(|binding| &binding.target) {
                        Some(Target::Plugin { .. }) => plugins.buttons[source].is_some(),
                        target => target.is_some(),
                    };
                    !self.state.consumed[source] && !mapped
                })
            }))
        });
        GamepadOutput {
            buttons: output.buttons,
            axes,
            touchpads,
            gyro: input.gyro.unwrap_or_default(),
            accel: input.accel.unwrap_or_default(),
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
