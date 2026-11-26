//! 逐帧处理抽象输入、Shift 层和映射输出。

mod contributions;

use std::time::Duration;
use std::time::Instant;

use padnorm_plugin_api::ButtonState;
use padnorm_plugin_api::Control;
use padnorm_plugin_api::InputState;
use padnorm_plugin_api::OutputFrame;
use padnorm_plugin_api::Processor;
use padnorm_plugin_api::Stick;
use padnorm_plugin_api::StickInput;
use padnorm_plugin_api::StickOutput;

use super::super::keyboard::State as KeyboardState;
use super::super::mouse::State as MouseState;
use super::super::system;
use super::ButtonBinding;
use super::GamepadButton;
use super::Target;
use super::controls::axes;
use super::controls::buttons::ButtonBehavior;
use super::controls::touchpad;
use crate::settings::profile::Layer;
use crate::settings::profile::Profile;
use contributions::LayerPlugins;
use contributions::Output;
use contributions::PluginOwners;

// 共享源容量覆盖当前最多的23个实体按键与4个触摸板分区动作。
pub(in crate::mapping) const SOURCE_COUNT: usize = GamepadButton::COUNT + 4;
const TRIGGERS: [GamepadButton; 2] = [GamepadButton::LeftTrigger, GamepadButton::RightTrigger];

/// 所有协议按固定物理源索引提供快照；只有活动层会生成输出。
pub(in crate::mapping) struct Sources {
    pub(in crate::mapping) bindings: [Option<ButtonBinding>; SOURCE_COUNT],
    pub(in crate::mapping) down: [bool; SOURCE_COUNT],
}

/// 实体控件集合编译期固定，用定长数组承载；None 表示设备不支持该控件。
/// 扳机与普通按键共用按键数组，按 GamepadButton 索引区分。
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct RawInput {
    pub(crate) buttons: [Option<ButtonState>; GamepadButton::COUNT],
    pub(crate) sticks: [Option<StickInput>; 2],
}

/// 插件边界仍使用映射表快照；不支持的控件不出现在表中。
impl From<RawInput> for InputState {
    fn from(raw: RawInput) -> Self {
        let mut state = Self::default();
        for (index, button) in GamepadButton::ALL.into_iter().enumerate() {
            let Some(value) = raw.buttons[index] else {
                continue;
            };
            match button.control() {
                Control::Button(button) => {
                    state.buttons.insert(button, value);
                }
                Control::Trigger(trigger) => {
                    state.triggers.insert(trigger, value);
                }
                Control::Stick(_) => unreachable!("绑定来源只能是按键或扳机"),
            }
        }
        for (index, stick) in [Stick::Left, Stick::Right].into_iter().enumerate() {
            if let Some(value) = raw.sticks[index] {
                state.sticks.insert(stick, value);
            }
        }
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
    pub(crate) buttons: [ButtonState; GamepadButton::COUNT],
    pub(crate) sticks: [StickOutput; 2],
    pub(crate) suppress_touch: [bool; 2],
}

impl GamepadOutput {
    pub(crate) fn button(&self, button: GamepadButton) -> ButtonState {
        self.buttons[button.index()]
    }
}

#[derive(Default)]
struct LayerState {
    buttons: [ButtonBehavior; SOURCE_COUNT],
    triggers: [axes::TriggerState; 2],
    trigger_outputs: [axes::TriggerState; 2],
    trigger_baseline: [axes::TriggerState; 2],
    trigger_travel: [ButtonState; 2],
    prepared: [ButtonState; SOURCE_COUNT],
    states: [ButtonState; SOURCE_COUNT],
}

impl LayerState {
    fn prepare(
        &mut self,
        profile: &Layer,
        physical: &[ButtonState; SOURCE_COUNT],
        bindings: &[Option<ButtonBinding>; SOURCE_COUNT],
    ) -> Sources {
        self.prepared = *physical;
        for (index, config) in [&profile.left_trigger, &profile.right_trigger]
            .into_iter()
            .enumerate()
        {
            let state = &mut self.prepared[TRIGGERS[index].index()];
            (state.value, state.pressed) =
                self.triggers[index].process(config, state.value, state.pressed);
        }
        Sources {
            bindings: *bindings,
            down: self.prepared.map(|state| state.pressed),
        }
    }

    fn reset(&mut self, previous: &[bool; SOURCE_COUNT]) {
        self.trigger_outputs = self.triggers;
        for (behavior, &pressed) in self.buttons.iter_mut().zip(previous) {
            behavior.reset(ButtonState { pressed, value: 0 });
        }
    }

    fn process(
        &mut self,
        sources: &Sources,
        consumed: &[bool; SOURCE_COUNT],
        raw: &RawInput,
        now: Duration,
    ) {
        // 同一次映射中，异步回填从同一个快速触发基线重算。
        self.trigger_baseline = self.trigger_outputs;
        self.trigger_travel.fill(ButtonState::default());
        for (index, binding) in sources.bindings.iter().enumerate() {
            let state = self.prepared[index];
            self.states[index] = if let Some(binding) = binding.filter(|_| !consumed[index]) {
                if let Some(trigger) = GamepadButton::ALL
                    .get(index)
                    .and_then(|button| button.trigger_index())
                {
                    let raw = TRIGGERS[trigger].state(raw);
                    let (mapped, value) =
                        self.buttons[index].process_with_travel(state, raw.value, &binding, now);
                    let pressed = if binding.toggle || binding.turbo {
                        mapped.pressed
                    } else {
                        raw.pressed
                    };
                    self.trigger_travel[trigger] = ButtonState { pressed, value };
                    mapped
                } else {
                    self.buttons[index].process(state, &binding, now)
                }
            } else {
                self.buttons[index].reset(state);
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
    consumed: [bool; SOURCE_COUNT],
    output: Output,
    profiles: [Layer; 4],
    /// 绑定与直通判定只随配置变化，替换时解析一次，逐帧共享。
    bindings: [[Option<ButtonBinding>; SOURCE_COUNT]; 4],
    identity: [bool; 4],
    /// 插件绑定的身份、来源、曲线与局部配置随配置或注册表快照预计算。
    plugin_bindings: [LayerPlugins; 4],
    invalidated_plugins: std::collections::BTreeSet<usize>,
    plugin_owners: PluginOwners,
}

impl Mapper {
    pub(crate) fn new(profile: Profile) -> Self {
        let bindings = profile
            .layers
            .each_ref()
            .map(|layer| std::array::from_fn(|index| layer.source_binding(index)));
        let identity = profile.layers.each_ref().map(Self::layer_identity);
        let mut mapper = Self {
            profiles: profile.layers,
            layers: std::array::from_fn(|_| LayerState::default()),
            shifts: system::State::default(),
            last_input: None,
            touchpad: touchpad::TouchpadState::default(),
            started: Instant::now(),
            consumed: [false; SOURCE_COUNT],
            output: Output::default(),
            bindings,
            identity,
            plugin_bindings: Default::default(),
            invalidated_plugins: std::collections::BTreeSet::new(),
            plugin_owners: PluginOwners::default(),
        };
        mapper.prepare_plugin_bindings();
        mapper
    }

    /// 直通只取决于配置：所有绑定指向自身且无切换/连发，触摸板无绑定。
    fn layer_identity(layer: &Layer) -> bool {
        layer.buttons.iter().all(|(&button, binding)| {
            binding.target == button.into() && !binding.toggle && !binding.turbo
        }) && layer.touchpad.as_ref().is_none_or(|touchpad| {
            touchpad
                .bindings()
                .into_iter()
                .all(|binding| binding.is_none())
        })
    }

    pub(crate) fn replace(&mut self, profile: Profile) {
        let changed = self.profiles != profile.layers;
        let registry = self.output.registry.clone();
        let input = self.last_input.take();
        let touchpad = std::mem::take(&mut self.touchpad);
        *self = Self::new(profile);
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
            GamepadButton::TouchpadClick.state(&input.raw).pressed,
        );
        let physical = std::array::from_fn(|index| {
            let pressed = match GamepadButton::ALL.get(index) {
                Some(GamepadButton::TouchpadClick) => fallback,
                Some(button) => return input.raw.buttons[button.index()].unwrap_or_default(),
                None => regions[index - GamepadButton::COUNT],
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
        let mut direct_triggers = [None; 2];
        for (index, state) in layer.states.iter().copied().enumerate() {
            let Some(binding) = bindings[index].filter(|_| !self.consumed[index]) else {
                continue;
            };
            let source = GamepadButton::ALL
                .get(index)
                .copied()
                .unwrap_or(GamepadButton::TouchpadClick);
            let (target, contribution) = if let Target::Plugin { plugin } = binding.target {
                output.record_plugin_button(
                    index,
                    plugin,
                    state,
                    layer.buttons[index].held(&binding),
                );
                (
                    source.into(),
                    output.plugin_button(plugin, index, contributions),
                )
            } else {
                (binding.target, ButtonState::default())
            };
            let state =
                if let Some(trigger) = source.trigger_index().filter(|_| target == source.into()) {
                    direct_triggers[trigger] = Some(state);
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

        for (index, (button, config)) in TRIGGERS
            .into_iter()
            .zip([&profile.left_trigger, &profile.right_trigger])
            .enumerate()
        {
            let slot = button.index();
            // 附加插件无结果时，保留实体映射和实体快速触发状态。
            layer.trigger_outputs[index] = layer.triggers[index];
            if self.consumed[slot] {
                continue;
            }
            let source = button.state(&input.raw);
            output.triggers[index] = (source.value, source.pressed);
            let mut mapped = direct_triggers[index].unwrap_or_default();
            if let Some(contribution) = output.trigger_contribution(index, config, contributions) {
                // 其他映射来源已经校准，只对本轴的原始行程叠加附加插件贡献。
                let base = direct_triggers[index]
                    .map_or(ButtonState::default(), |_| layer.trigger_travel[index]);
                let travel = f64::from(base.value.max(contribution.value)) + contribution.delta;
                let mut processor = layer.trigger_baseline[index];
                (mapped.value, mapped.pressed) =
                    processor.process_travel(config, travel, base.pressed);
                layer.trigger_outputs[index] = processor;
                mapped.pressed |= contribution.pressed;
            }
            output.merge(button.into(), mapped);
        }

        // 直通时保留实体的方向组合；参与映射时，相反方向互相抵消。
        let identity =
            !self.consumed.iter().any(|blocked| *blocked) && self.identity[self.shifts.layer];
        if !identity {
            for [a, b] in [
                [GamepadButton::DpadUp, GamepadButton::DpadDown],
                [GamepadButton::DpadLeft, GamepadButton::DpadRight],
            ] {
                if output.buttons[a.index()].pressed && output.buttons[b.index()].pressed {
                    output.buttons[a.index()] = ButtonState::default();
                    output.buttons[b.index()] = ButtonState::default();
                }
            }
        }

        GamepadOutput {
            buttons: output.buttons,
            sticks: [(0, &profile.left_stick), (1, &profile.right_stick)].map(|(index, config)| {
                config.with_plugin(
                    input.raw.sticks[index].unwrap_or_default(),
                    output.stick_contribution(config, contributions),
                )
            }),
            suppress_touch: [0, 2].map(|offset| {
                !GamepadButton::TouchpadClick.state(&input.raw).pressed
                    && (self.consumed[GamepadButton::COUNT + offset]
                        || bindings[GamepadButton::COUNT + offset].is_some())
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
