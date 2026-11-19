//! 共享绑定、触发行为与跨设备映射协调；各设备模块只维护自身状态与编码。

pub(crate) mod controls;
pub(crate) mod device;
#[cfg(windows)]
mod discovery;
pub(crate) mod inputs;
pub(crate) mod outputs;
mod profile;
pub(crate) mod reports;

#[cfg(windows)]
pub(crate) use device::{Command, DeviceStatus, Phase, Status, run};
#[cfg(windows)]
pub use device::{DualSensePassthrough, run_guardian_if_requested};

use std::{
    collections::BTreeMap,
    hash::{BuildHasher, RandomState},
    io,
    ops::RangeInclusive,
    time::{Duration, Instant},
};

use padnorm_plugin_api::{
    Button, ButtonState, Control, InputState, Processor, Stick, StickOutput, Trigger,
};
use serde::{Deserialize, Serialize};

use super::keyboard::{Key as KeyboardKey, State as KeyboardState};
use super::mouse::{Action as MouseAction, State as MouseState};
use super::system::{self, Button as SystemButton};
use controls::{axes, touchpad};
pub(crate) use controls::{
    axes::{Curve, StickConfig, TriggerConfig, TriggerOutput},
    config::{DeviceProfile, Snapshot, Update, watch},
    touchpad::{TouchpadAction, TouchpadSide},
};
use device::models::DeviceDefinition;
pub(crate) use profile::{Layer, PluginSlot, Profile};

/// 可用作按键绑定的抽象输入，包含可同时传递行程的扳机。
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum GamepadButton {
    South,
    East,
    West,
    North,
    DpadUp,
    DpadRight,
    DpadDown,
    DpadLeft,
    LeftShoulder,
    RightShoulder,
    LeftTrigger,
    RightTrigger,
    LeftStick,
    RightStick,
    Select,
    Start,
    Home,
    Microphone,
    TouchpadClick,
    LeftFunction,
    RightFunction,
    LeftPaddle,
    RightPaddle,
}

impl GamepadButton {
    pub(crate) const COUNT: usize = Self::RightPaddle as usize + 1;
    pub(crate) const ALL: [Self; Self::COUNT] = [
        Self::South,
        Self::East,
        Self::West,
        Self::North,
        Self::DpadUp,
        Self::DpadRight,
        Self::DpadDown,
        Self::DpadLeft,
        Self::LeftShoulder,
        Self::RightShoulder,
        Self::LeftTrigger,
        Self::RightTrigger,
        Self::LeftStick,
        Self::RightStick,
        Self::Select,
        Self::Start,
        Self::Home,
        Self::Microphone,
        Self::TouchpadClick,
        Self::LeftFunction,
        Self::RightFunction,
        Self::LeftPaddle,
        Self::RightPaddle,
    ];

    pub(crate) const fn index(self) -> usize {
        self as usize
    }

    pub(crate) const fn name(self) -> &'static str {
        match self {
            Self::South => "south",
            Self::East => "east",
            Self::West => "west",
            Self::North => "north",
            Self::DpadUp => "dpad_up",
            Self::DpadRight => "dpad_right",
            Self::DpadDown => "dpad_down",
            Self::DpadLeft => "dpad_left",
            Self::LeftShoulder => "left_shoulder",
            Self::RightShoulder => "right_shoulder",
            Self::LeftTrigger => "left_trigger",
            Self::RightTrigger => "right_trigger",
            Self::LeftStick => "left_stick",
            Self::RightStick => "right_stick",
            Self::Select => "select",
            Self::Start => "start",
            Self::Home => "home",
            Self::Microphone => "microphone",
            Self::TouchpadClick => "touchpad_click",
            Self::LeftFunction => "left_function",
            Self::RightFunction => "right_function",
            Self::LeftPaddle => "left_paddle",
            Self::RightPaddle => "right_paddle",
        }
    }

    pub(crate) fn plugin_slot(self) -> PluginSlot {
        PluginSlot::Button(self.index())
    }

    pub(crate) fn control(self) -> Control {
        Control::Button(match self {
            Self::South => Button::South,
            Self::East => Button::East,
            Self::West => Button::West,
            Self::North => Button::North,
            Self::DpadUp => Button::DpadUp,
            Self::DpadRight => Button::DpadRight,
            Self::DpadDown => Button::DpadDown,
            Self::DpadLeft => Button::DpadLeft,
            Self::LeftShoulder => Button::LeftShoulder,
            Self::RightShoulder => Button::RightShoulder,
            Self::LeftTrigger => return Control::Trigger(Trigger::Left),
            Self::RightTrigger => return Control::Trigger(Trigger::Right),
            Self::LeftStick => Button::LeftStick,
            Self::RightStick => Button::RightStick,
            Self::Select => Button::Select,
            Self::Start => Button::Start,
            Self::Home => Button::Home,
            Self::Microphone => Button::Microphone,
            Self::TouchpadClick => Button::TouchpadClick,
            Self::LeftFunction => Button::LeftFunction,
            Self::RightFunction => Button::RightFunction,
            Self::LeftPaddle => Button::LeftPaddle,
            Self::RightPaddle => Button::RightPaddle,
        })
    }

    pub(crate) fn trigger_index(self) -> Option<usize> {
        match self {
            Self::LeftTrigger => Some(0),
            Self::RightTrigger => Some(1),
            _ => None,
        }
    }

    fn state(self, input: &InputState) -> ButtonState {
        match self.control() {
            Control::Button(button) => input.buttons.get(&button),
            Control::Trigger(trigger) => input.triggers.get(&trigger),
            Control::Stick(_) => unreachable!("绑定来源只能是按键或扳机"),
        }
        .copied()
        .unwrap_or_default()
    }

    pub(crate) fn insert(self, input: &mut InputState, state: ButtonState) {
        match self.control() {
            Control::Button(button) => {
                input.buttons.insert(button, state);
            }
            Control::Trigger(trigger) => {
                input.triggers.insert(trigger, state);
            }
            Control::Stick(_) => unreachable!("绑定来源只能是按键或扳机"),
        }
    }
}

impl std::fmt::Display for GamepadButton {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.name())
    }
}

impl From<GamepadButton> for Target {
    fn from(gamepad: GamepadButton) -> Self {
        Self::Gamepad { gamepad }
    }
}

/// 所有映射目标统一使用所属协议或设备类别作为唯一字段。
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(untagged)]
pub(crate) enum Target {
    Gamepad {
        gamepad: GamepadButton,
    },
    Keyboard {
        keyboard: KeyboardKey,
    },
    Mouse {
        mouse: MouseAction,
    },
    System {
        system: SystemButton,
    },
    Plugin {
        plugin: crate::plugins::ButtonTarget,
    },
}

impl<'de> Deserialize<'de> for Target {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct TargetVisitor;

        impl<'de> serde::de::Visitor<'de> for TargetVisitor {
            type Value = Target;

            fn expecting(&self, formatter: &mut std::fmt::Formatter) -> std::fmt::Result {
                formatter.write_str(i18n!(err_mapping_target_syntax))
            }

            fn visit_map<A: serde::de::MapAccess<'de>>(
                self,
                mut map: A,
            ) -> Result<Target, A::Error> {
                let Some(field) = map.next_key::<String>()? else {
                    return Err(serde::de::Error::custom(i18n!(err_mapping_empty_target)));
                };
                // 直接读取具体枚举，保留键名n等值的类型提示，避免untagged缓存转换。
                let target = match field.as_str() {
                    "gamepad" => Target::Gamepad {
                        gamepad: map.next_value()?,
                    },
                    "keyboard" => Target::Keyboard {
                        keyboard: map.next_value()?,
                    },
                    "mouse" => Target::Mouse {
                        mouse: map.next_value()?,
                    },
                    "system" => Target::System {
                        system: map.next_value()?,
                    },
                    "plugin" => Target::Plugin {
                        plugin: map.next_value()?,
                    },
                    _ => {
                        return Err(serde::de::Error::custom(i18n!(
                            err_mapping_unknown_target,
                            field = field,
                            expected = i18n!(err_mapping_target_syntax)
                        )));
                    }
                };
                if map.next_key::<serde::de::IgnoredAny>()?.is_some() {
                    return Err(serde::de::Error::custom(i18n!(err_mapping_single_target)));
                }
                Ok(target)
            }
        }

        deserializer.deserialize_map(TargetVisitor)
    }
}

impl Target {
    /// 共享层检查输出能力；设备配置无需判断其它设备的目标类型。
    pub(crate) fn validate_for_device(
        self,
        device: &DeviceDefinition,
        role: &str,
    ) -> io::Result<()> {
        if let Self::Gamepad { gamepad: button } = self
            && !device.buttons.contains(&button)
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                i18n!(
                    err_mapping_unsupported_target,
                    device.name,
                    role = role,
                    button = button
                ),
            ));
        }
        Ok(())
    }
}

/// 连发、切换和按下沿只维护一份行为实现，不依赖报告协议。
#[derive(Default)]
pub(in crate::mapping) struct ButtonBehavior {
    previous: bool,
    latched: bool,
    latched_value: u8,
    turbo_cycle: Option<(Duration, Duration)>,
    random: RandomState,
}

impl Processor for ButtonBehavior {
    const ID: &'static str = "builtin_button";
    const NAME: &'static str = "内置按键";

    type Config = ButtonBinding;
    type Input = ButtonState;
    type Output = ButtonState;

    fn validate_config(binding: &ButtonBinding) -> io::Result<()> {
        if binding.turbo_interval_ms < 2 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                i18n!(err_mapping_turbo_interval),
            ));
        }
        if binding.turbo_jitter_ms > binding.max_turbo_jitter() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                i18n!(err_mapping_turbo_jitter),
            ));
        }
        Ok(())
    }

    fn reset(&mut self, baseline: ButtonState) {
        self.previous = baseline.pressed;
        self.latched = false;
        self.latched_value = 0;
        self.turbo_cycle = None;
    }

    fn process(
        &mut self,
        input: ButtonState,
        binding: &ButtonBinding,
        now: std::time::Duration,
    ) -> ButtonState {
        let ButtonState {
            pressed: down,
            value: source_value,
        } = input;
        if binding.toggle && down && !self.previous {
            self.latched = !self.latched;
            self.latched_value = source_value;
        }
        let active = if binding.toggle { self.latched } else { down };
        let pulse = if binding.turbo && active {
            let sample = |started| {
                let jitter = u64::from(binding.turbo_jitter_ms);
                let interval = u64::from(binding.turbo_interval_ms);
                let millis = if jitter == 0 {
                    interval
                } else {
                    interval - jitter + self.random.hash_one(started) % (2 * jitter + 1)
                };
                Duration::from_millis(millis)
            };
            let (started, period) = self.turbo_cycle.get_or_insert_with(|| (now, sample(now)));
            if binding.turbo_jitter_ms != 0 && now.saturating_sub(*started) >= *period {
                *started += *period;
                *period = sample(*started);
                // 长暂停不补发错过的脉冲，也不逐周期循环追赶。
                if now.saturating_sub(*started) >= *period {
                    *started = now;
                    *period = sample(now);
                }
            }
            let period = period.as_nanos();
            now.saturating_sub(*started).as_nanos() % period < period / 2
        } else {
            self.turbo_cycle = None;
            active
        };
        let value = if binding.toggle {
            if pulse { self.latched_value } else { 0 }
        } else if binding.turbo && !pulse {
            0
        } else {
            source_value
        };
        self.previous = down;
        ButtonState {
            pressed: pulse,
            value,
        }
    }
}

impl ButtonBehavior {
    fn held(&self, binding: &ButtonBinding) -> bool {
        if binding.toggle {
            self.latched
        } else {
            self.previous
        }
    }
}

// 共享源容量覆盖当前最多的23个实体按键与4个触摸板分区动作。
pub(super) const SOURCE_COUNT: usize = GamepadButton::COUNT + 4;
const TRIGGERS: [GamepadButton; 2] = [GamepadButton::LeftTrigger, GamepadButton::RightTrigger];

/// 跨设备目标的期望输出只由共享映射层归并和持有。
pub(in crate::mapping) struct Output {
    registry: std::sync::Arc<crate::plugins::Registry>,
    keyboard: KeyboardState,
    mouse: MouseState,
    plugins: BTreeMap<crate::plugins::ButtonTarget, ButtonState>,
    plugin_sources: [Option<(crate::plugins::ButtonTarget, ButtonState, bool)>; SOURCE_COUNT],
    button_owners: BTreeMap<crate::plugins::ButtonTarget, usize>,
    contributions: Vec<padnorm_plugin_api::OutputFrame>,
    triggers: [(u8, bool); 2],
    buttons: [ButtonState; GamepadButton::COUNT],
}

impl Default for Output {
    fn default() -> Self {
        Self {
            registry: crate::plugins::registry().expect("配置加载前已读取插件注册表"),
            keyboard: KeyboardState::default(),
            mouse: MouseState::default(),
            plugins: BTreeMap::new(),
            plugin_sources: [None; SOURCE_COUNT],
            button_owners: BTreeMap::new(),
            contributions: Vec::new(),
            triggers: [(0, false); 2],
            buttons: [ButtonState::default(); GamepadButton::COUNT],
        }
    }
}

impl Output {
    fn prepare(&mut self) {
        self.keyboard = KeyboardState::default();
        self.mouse = MouseState::default();
        self.plugins.clear();
        self.plugin_sources = [None; SOURCE_COUNT];
        self.triggers = [(0, false); 2];
        self.buttons.fill(ButtonState::default());
    }

    fn local_config(&self, plugin: usize) -> bool {
        self.registry
            .local_fields(&self.registry.manifests()[plugin].guid)
            .next()
            .is_some()
    }

    fn record_plugin_button(
        &mut self,
        index: usize,
        target: crate::plugins::ButtonTarget,
        state: ButtonState,
        held: bool,
    ) {
        self.plugin_sources[index] = Some((target, state, held || state.value != 0));
        self.merge(Target::Plugin { plugin: target }, state);
    }

    fn plugin_button(&self, target: crate::plugins::ButtonTarget, source: usize) -> ButtonState {
        target
            .plugin(&self.registry)
            .filter(|&plugin| {
                !self.local_config(plugin) || self.button_owners.get(&target) == Some(&source)
            })
            .and_then(|plugin| self.contributions.get(plugin))
            .and_then(|output| output.buttons.get(&target.key(&self.registry).id))
            .copied()
            .unwrap_or_default()
    }

    fn stick_contribution(&self, config: &StickConfig) -> padnorm_plugin_api::StickContribution {
        config
            .plugin
            .and_then(|target| {
                target
                    .plugin(&self.registry)
                    .and_then(|plugin| self.contributions.get(plugin))
                    .and_then(|output| output.sticks.get(&target.key(&self.registry).id))
            })
            .copied()
            .unwrap_or_default()
    }

    fn trigger(
        &self,
        index: usize,
        config: &TriggerConfig,
        (value, pressed): (u8, bool),
    ) -> (u8, bool) {
        let contribution = config
            .plugin
            .and_then(|target| {
                target
                    .plugin(&self.registry)
                    .filter(|&plugin| {
                        let (value, pressed) = self.triggers[index];
                        !self.local_config(plugin) || pressed || value != 0
                    })
                    .and_then(|plugin| self.contributions.get(plugin))
                    .and_then(|output| output.triggers.get(&target.key(&self.registry).id))
            })
            .copied()
            .unwrap_or_default();
        let value = f64::from(value.max(contribution.value)) + contribution.delta;
        (
            if value.is_finite() {
                value.round().clamp(0.0, 255.0) as u8
            } else {
                0
            },
            pressed || contribution.pressed,
        )
    }

    fn merge(&mut self, target: Target, state: ButtonState) {
        match target {
            Target::Keyboard { keyboard } if state.pressed => self.keyboard.press(keyboard),
            Target::Mouse { mouse } if state.pressed => self.mouse.press(mouse),
            Target::Plugin { plugin } => {
                let target = self.plugins.entry(plugin).or_default();
                target.pressed |= state.pressed;
                target.value = target.value.max(state.value);
            }
            Target::Keyboard { .. } | Target::Mouse { .. } | Target::System { .. } => {}
            Target::Gamepad { gamepad } => {
                let target = &mut self.buttons[gamepad.index()];
                target.pressed |= state.pressed;
                target.value = target.value.max(state.value);
            }
        }
    }
}

/// 所有协议按固定物理源索引提供快照；只有活动层会生成输出。
pub(in crate::mapping) struct Sources {
    pub(super) bindings: [Option<ButtonBinding>; SOURCE_COUNT],
    pub(super) down: [bool; SOURCE_COUNT],
}

/// 实体输入与触摸分区只在读入时生成一次，插件共享同一份原始控件快照。
pub(crate) struct Input {
    pub(crate) raw: InputState,
    pub(crate) touched: [bool; 2],
}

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
    prepared: [ButtonState; SOURCE_COUNT],
    states: [ButtonState; SOURCE_COUNT],
}

impl LayerState {
    fn prepare(&mut self, profile: &Layer, physical: &[ButtonState; SOURCE_COUNT]) -> Sources {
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
            bindings: std::array::from_fn(|index| profile.source_binding(index)),
            down: self.prepared.map(|state| state.pressed),
        }
    }

    fn reset(&mut self, previous: &[bool; SOURCE_COUNT]) {
        for (behavior, &pressed) in self.buttons.iter_mut().zip(previous) {
            behavior.reset(ButtonState { pressed, value: 0 });
        }
    }

    fn process(&mut self, sources: &Sources, consumed: &[bool; SOURCE_COUNT], now: Duration) {
        for (index, binding) in sources.bindings.iter().enumerate() {
            let state = self.prepared[index];
            self.states[index] = if let Some(binding) = binding.filter(|_| !consumed[index]) {
                self.buttons[index].process(state, &binding, now)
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
    plugin_reset: bool,
    plugin_owners: PluginOwners,
}

struct PluginOwners {
    held_since: [Option<u64>; SOURCE_COUNT],
    report: u64,
}

impl Default for PluginOwners {
    fn default() -> Self {
        Self {
            held_since: [None; SOURCE_COUNT],
            report: 0,
        }
    }
}

impl PluginOwners {
    fn held_since(&mut self, index: usize, held: bool) -> Option<u64> {
        let since = &mut self.held_since[index];
        if held {
            Some(*since.get_or_insert(self.report))
        } else {
            *since = None;
            None
        }
    }
}

impl Mapper {
    pub(crate) fn new(profile: Profile) -> Self {
        Self {
            profiles: profile.layers,
            layers: std::array::from_fn(|_| LayerState::default()),
            shifts: system::State::default(),
            last_input: None,
            touchpad: touchpad::TouchpadState::default(),
            started: Instant::now(),
            consumed: [false; SOURCE_COUNT],
            output: Output::default(),
            plugin_reset: true,
            plugin_owners: PluginOwners::default(),
        }
    }

    pub(crate) fn replace(&mut self, profile: Profile) {
        let input = self.last_input.take();
        let touchpad = std::mem::take(&mut self.touchpad);
        *self = Self::new(profile);
        self.touchpad = touchpad;
        self.last_input = input;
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
                Some(button) => return button.state(&input.raw),
                None => regions[index - GamepadButton::COUNT],
            };
            ButtonState {
                pressed,
                value: if pressed { 255 } else { 0 },
            }
        });
        Some(std::array::from_fn(|index| {
            self.layers[index].prepare(&self.profiles[index], &physical)
        }))
    }

    pub(crate) fn apply(&mut self, input: Input) -> GamepadOutput {
        self.last_input = Some(input);
        self.reapply().expect("映射前已收到输入")
    }

    pub(crate) fn reapply(&mut self) -> Option<GamepadOutput> {
        self.apply_at(self.started.elapsed())
    }

    fn apply_at(&mut self, now: Duration) -> Option<GamepadOutput> {
        let sources = self.prepare()?;
        let previous = self.shifts.layer;
        let baseline = self.shifts.previous;
        self.consumed = self.shifts.update(&sources);
        let layer = self.shifts.layer;
        if previous != layer {
            self.plugin_reset = true;
            self.output.contributions.clear();
            self.output.button_owners.clear();
            self.plugin_owners = PluginOwners::default();
            self.layers[layer].reset(&baseline[layer]);
        }
        self.layers[layer].process(&sources[layer], &self.consumed, now);
        Some(self.remix())
    }

    /// 异步插件结果只重做归并，不重复执行切换或连发。
    pub(crate) fn remix(&mut self) -> GamepadOutput {
        let input = self.last_input.as_ref().expect("映射前已收到输入");
        let profile = &self.profiles[self.shifts.layer];
        let layer = &self.layers[self.shifts.layer];
        let output = &mut self.output;
        output.prepare();
        for (index, state) in layer.states.iter().copied().enumerate() {
            let Some(binding) = profile
                .source_binding(index)
                .filter(|_| !self.consumed[index])
            else {
                continue;
            };
            if let Target::Plugin { plugin } = binding.target {
                output.record_plugin_button(
                    index,
                    plugin,
                    state,
                    layer.buttons[index].held(&binding),
                );
                let result = output.plugin_button(plugin, index);
                let source = GamepadButton::ALL
                    .get(index)
                    .copied()
                    .unwrap_or(GamepadButton::TouchpadClick);
                output.merge(
                    source.into(),
                    ButtonState {
                        pressed: state.pressed || result.pressed,
                        value: state.value.max(result.value),
                    },
                );
            } else {
                output.merge(binding.target, state);
            }
        }

        for (index, (button, config)) in TRIGGERS
            .into_iter()
            .zip([&profile.left_trigger, &profile.right_trigger])
            .enumerate()
        {
            let slot = button.index();
            if !self.consumed[slot] {
                let source = layer.prepared[slot];
                output.triggers[index] = (source.value, source.pressed);
                let target = output.buttons[slot];
                let (value, pressed) =
                    output.trigger(index, config, (target.value, target.pressed));
                output.buttons[slot] = ButtonState { pressed, value };
            }
        }

        // 直通时保留实体的方向组合；参与映射时，相反方向互相抵消。
        let identity = !self.consumed.iter().any(|blocked| *blocked)
            && profile.buttons.iter().all(|(&button, binding)| {
                binding.target == button.into() && !binding.toggle && !binding.turbo
            })
            && profile.touchpad.as_ref().is_none_or(|touchpad| {
                touchpad
                    .bindings()
                    .into_iter()
                    .all(|binding| binding.is_none())
            });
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
            sticks: [
                (Stick::Left, &profile.left_stick),
                (Stick::Right, &profile.right_stick),
            ]
            .map(|(stick, config)| {
                config.with_plugin(
                    input.raw.sticks.get(&stick).copied().unwrap_or_default(),
                    output.stick_contribution(config),
                )
            }),
            suppress_touch: [0, 2].map(|offset| {
                !GamepadButton::TouchpadClick.state(&input.raw).pressed
                    && (self.consumed[GamepadButton::COUNT + offset]
                        || profile
                            .source_binding(GamepadButton::COUNT + offset)
                            .is_some())
            }),
        }
    }

    pub(crate) fn keyboard_state(&self) -> KeyboardState {
        self.output.keyboard
    }

    pub(crate) fn mouse_state(&self) -> MouseState {
        self.output.mouse
    }

    pub(crate) fn plugin_registry(&self) -> &std::sync::Arc<crate::plugins::Registry> {
        &self.output.registry
    }

    pub(crate) fn set_plugin_registry(
        &mut self,
        registry: std::sync::Arc<crate::plugins::Registry>,
    ) {
        self.output.registry = registry;
    }

    pub(crate) fn set_plugin_outputs(&mut self, outputs: Vec<padnorm_plugin_api::OutputFrame>) {
        self.output.contributions = outputs;
    }

    pub(crate) fn take_plugin_reset(&mut self) -> bool {
        std::mem::take(&mut self.plugin_reset)
    }

    pub(crate) fn needs_plugin_reset(&self) -> bool {
        self.plugin_reset
    }

    pub(crate) fn plugin_inputs(
        &mut self,
        registry: &crate::plugins::Registry,
    ) -> Vec<padnorm_plugin_api::InputFrame> {
        use padnorm_plugin_api::InputFrame;
        let raw = &self
            .last_input
            .as_ref()
            .expect("插件输入前已收到实体状态")
            .raw;
        let local: Vec<_> = registry
            .manifests()
            .iter()
            .map(|manifest| registry.local_fields(&manifest.guid).next().is_some())
            .collect();
        let mut frames: Vec<_> = registry
            .manifests()
            .iter()
            .map(|manifest| {
                let mut frame = InputFrame {
                    raw: raw.clone(),
                    ..InputFrame::default()
                };
                frame.controls.buttons.extend(
                    manifest
                        .buttons
                        .iter()
                        .map(|item| (item.id.clone(), ButtonState::default())),
                );
                frame
            })
            .collect();
        for (target, state) in &self.output.plugins {
            if let Some(plugin) = target.plugin(registry)
                && !local[plugin]
            {
                frames[plugin]
                    .controls
                    .buttons
                    .insert(target.key(registry).id, *state);
            }
        }
        let profile = &self.profiles[self.shifts.layer];
        self.plugin_owners.report += 1;
        let mut button_owners = BTreeMap::new();
        for (index, source) in self.output.plugin_sources.iter().copied().enumerate() {
            let held = self
                .plugin_owners
                .held_since(index, source.is_some_and(|(_, _, held)| held));
            if let (Some((target, state, _)), Some(since)) = (source, held)
                && let Some(plugin) = target.plugin(registry)
                && local[plugin]
            {
                let candidate = (since, index, state);
                let owner = button_owners.entry(target).or_insert(candidate);
                if (since, index) < (owner.0, owner.1) {
                    *owner = candidate;
                }
            }
        }
        self.output.button_owners.clear();
        for (target, (_, index, state)) in button_owners {
            let plugin = target.plugin(registry).expect("已解析插件控件");
            let key = target.key(registry);
            let config = profile.binding_config(PluginSlot::Button(index), &key, registry);
            frames[plugin].binding_config.insert(key.id.clone(), config);
            frames[plugin].controls.buttons.insert(key.id, state);
            self.output.button_owners.insert(target, index);
        }

        let sticks = [profile.left_stick(), profile.right_stick()];
        let raw_sticks = [Stick::Left, Stick::Right]
            .map(|source| raw.sticks.get(&source).copied().unwrap_or_default());
        for (index, config) in sticks.into_iter().enumerate() {
            if let Some(target) = config.plugin
                && let Some(plugin) = target.plugin(registry)
            {
                let input = if local[plugin] {
                    raw_sticks[index].position
                } else {
                    axes::BuiltinStick
                        .process(raw_sticks[index], config, Duration::ZERO)
                        .position
                };
                let key = target.key(registry);
                if local[plugin] {
                    frames[plugin].binding_config.insert(
                        key.id.clone(),
                        profile.binding_config(PluginSlot::Stick(index), &key, registry),
                    );
                }
                frames[plugin]
                    .controls
                    .sticks
                    .insert(key.id, padnorm_plugin_api::StickInput { position: input });
            }
        }
        for (index, config) in [profile.left_trigger(), profile.right_trigger()]
            .into_iter()
            .enumerate()
        {
            if let Some(target) = config.plugin
                && let Some(plugin) = target.plugin(registry)
            {
                let (value, pressed) = self.output.triggers[index];
                let state = ButtonState { value, pressed };
                let key = target.key(registry);
                if local[plugin] && (pressed || value != 0) {
                    frames[plugin].binding_config.insert(
                        key.id.clone(),
                        profile.binding_config(PluginSlot::Trigger(index), &key, registry),
                    );
                }
                frames[plugin].controls.triggers.insert(key.id, state);
            }
        }
        frames
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ButtonBinding {
    pub(crate) target: Target,
    #[serde(default)]
    pub(crate) turbo: bool,
    /// 一个按下加松开的完整周期；默认 100ms，即每秒 10 次，按下占一半。
    #[serde(default = "default_turbo_interval_ms")]
    pub(crate) turbo_interval_ms: u32,
    /// 每个完整周期独立采样的正负偏移；0 保持固定周期。
    #[serde(default)]
    pub(crate) turbo_jitter_ms: u32,
    #[serde(default)]
    pub(crate) toggle: bool,
    /// Shift 激活期间，将触发它的输入继续交给目标层映射。
    #[serde(default)]
    pub(crate) pass_through_shift: bool,
}

/// 数值参数在配置归属处声明，界面统一读取范围、显示及写回，不逐字段分派消息。
#[derive(Clone, Copy, Debug)]
pub(crate) struct NumberParameter<Config> {
    pub(crate) label: fn() -> &'static str,
    pub(crate) step: f32,
    pub(crate) display: fn(f64) -> String,
    /// 无值时不显示或编辑，例如使用默认触发行程的扳机。
    pub(crate) value: fn(&Config) -> Option<f64>,
    pub(crate) range: fn(&Config) -> RangeInclusive<f64>,
    write: fn(&mut Config, f64),
}

impl<Config> NumberParameter<Config> {
    pub(crate) fn edit(&self, config: &mut Config, value: f32) {
        if value.is_finite() && (self.value)(config).is_some() {
            let range = (self.range)(config);
            (self.write)(config, f64::from(value).clamp(*range.start(), *range.end()));
        }
    }
}

const fn default_turbo_interval_ms() -> u32 {
    100
}

impl ButtonBinding {
    pub(crate) const TURBO_PARAMETERS: [NumberParameter<Self>; 2] = [
        NumberParameter {
            label: || i18n!(mapping_turbo_period),
            step: 1.0,
            display: |value| format!("{value} ms"),
            value: |binding| Some(f64::from(binding.turbo_interval_ms)),
            range: |binding| 2.0..=f64::from(binding.turbo_interval_ms.max(1000)),
            write: |binding, value| {
                binding.turbo_interval_ms = value.round() as u32;
                binding.turbo_jitter_ms = binding.turbo_jitter_ms.min(binding.max_turbo_jitter());
            },
        },
        NumberParameter {
            label: || i18n!(mapping_turbo_jitter),
            step: 1.0,
            display: |value| format!("{value} ms"),
            value: |binding| Some(f64::from(binding.turbo_jitter_ms)),
            range: |binding| 0.0..=f64::from(binding.max_turbo_jitter()),
            write: |binding, value| binding.turbo_jitter_ms = value.round() as u32,
        },
    ];

    pub(crate) fn identity(target: impl Into<Target>) -> Self {
        Self {
            target: target.into(),
            turbo: false,
            turbo_interval_ms: default_turbo_interval_ms(),
            turbo_jitter_ms: 0,
            toggle: false,
            pass_through_shift: false,
        }
    }

    fn max_turbo_jitter(&self) -> u32 {
        self.turbo_interval_ms
            .saturating_sub(2)
            .min(u32::MAX - self.turbo_interval_ms)
    }

    pub(crate) fn validate(&self) -> io::Result<()> {
        if matches!(self.target, Target::System { .. }) && self.turbo {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                i18n!(err_mapping_shift_turbo),
            ));
        }
        ButtonBehavior::validate_config(self)
    }
}

#[cfg(test)]
#[path = "../../../tests/src/mapping/gamepad/mod_test.rs"]
pub(crate) mod tests;
