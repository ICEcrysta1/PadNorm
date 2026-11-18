//! 共享绑定、触发行为与跨设备映射协调；各设备模块只维护自身状态与编码。

pub(crate) mod axes;
mod config;
pub(crate) mod dualsense;
pub(crate) mod keyboard;
pub(crate) mod mouse;
mod profile;
pub(crate) mod system;
pub(crate) mod xbox;

use std::{
    collections::BTreeMap,
    hash::{BuildHasher, RandomState},
    io,
    ops::RangeInclusive,
    time::Duration,
};

use padnorm_plugin_api::{ButtonState, Processor};
use serde::{Deserialize, Serialize};

use crate::devices::gamepad::{DeviceDefinition, InputReport};
pub(crate) use axes::{Curve, StickConfig, TriggerConfig, TriggerOutput};
use dualsense::{Button as DualSenseButton, Mapper as DualSenseMapper};
use keyboard::{Key as KeyboardKey, State as KeyboardState};
use mouse::{Action as MouseAction, State as MouseState};
pub(crate) use profile::{Layer, PluginOverrides, PluginSlot, Profile};
use system::Button as SystemButton;
use xbox::{Button as XboxButton, Mapper as XboxMapper};

pub(crate) use config::{DeviceProfile, Snapshot, Update, watch};

/// 编辑界面的按键身份；两个协议的编码和按键集合仍由各自模块维护。
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub(crate) enum GamepadButton {
    DualSense(DualSenseButton),
    Xbox(XboxButton),
}

impl GamepadButton {
    pub(crate) fn plugin_slot(self) -> PluginSlot {
        PluginSlot::Button(match self {
            Self::DualSense(button) => button.index(),
            Self::Xbox(button) => button.index(),
        })
    }

    /// 在协议所属处解释物理身份，注册层不维护任何品牌分支。
    pub(crate) fn control(self) -> padnorm_plugin_api::Control {
        match self {
            Self::DualSense(button) => button.control(),
            Self::Xbox(button) => button.control(),
        }
    }

    pub(crate) fn trigger_index(self) -> Option<usize> {
        match self {
            Self::DualSense(DualSenseButton::L2) | Self::Xbox(XboxButton::Lt) => Some(0),
            Self::DualSense(DualSenseButton::R2) | Self::Xbox(XboxButton::Rt) => Some(1),
            _ => None,
        }
    }
}

impl From<DualSenseButton> for GamepadButton {
    fn from(button: DualSenseButton) -> Self {
        Self::DualSense(button)
    }
}

impl From<XboxButton> for GamepadButton {
    fn from(button: XboxButton) -> Self {
        Self::Xbox(button)
    }
}

impl From<GamepadButton> for Target {
    fn from(button: GamepadButton) -> Self {
        match button {
            GamepadButton::DualSense(dualsense) => Self::DualSense { dualsense },
            GamepadButton::Xbox(xbox) => Self::Xbox { xbox },
        }
    }
}

/// 所有映射目标统一使用所属协议或设备类别作为唯一字段。
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(untagged)]
pub(crate) enum Target {
    DualSense {
        dualsense: DualSenseButton,
    },
    Xbox {
        xbox: XboxButton,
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

impl From<DualSenseButton> for Target {
    fn from(dualsense: DualSenseButton) -> Self {
        Self::DualSense { dualsense }
    }
}

impl From<XboxButton> for Target {
    fn from(xbox: XboxButton) -> Self {
        Self::Xbox { xbox }
    }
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
                    "dualsense" => Target::DualSense {
                        dualsense: map.next_value()?,
                    },
                    "xbox" => Target::Xbox {
                        xbox: map.next_value()?,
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
                        return Err(serde::de::Error::unknown_field(
                            &field,
                            &["dualsense", "xbox", "keyboard", "mouse", "system", "plugin"],
                        ));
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
        let button = match self {
            Self::DualSense { dualsense } => Some(GamepadButton::DualSense(dualsense)),
            Self::Xbox { xbox } => Some(GamepadButton::Xbox(xbox)),
            _ => None,
        };
        if let Some(button) = button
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
const SOURCE_COUNT: usize = 27;

/// 跨设备目标的期望输出只由共享映射层归并和持有。
pub(in crate::mapping) struct Output {
    registry: std::sync::Arc<crate::plugins::Registry>,
    keyboard: KeyboardState,
    mouse: MouseState,
    plugins: BTreeMap<crate::plugins::ButtonTarget, ButtonState>,
    plugin_sources: [Option<(crate::plugins::ButtonTarget, ButtonState, bool)>; SOURCE_COUNT],
    button_owners: BTreeMap<crate::plugins::ButtonTarget, usize>,
    trigger_owners: BTreeMap<crate::plugins::TriggerTarget, usize>,
    contributions: Vec<padnorm_plugin_api::OutputFrame>,
    triggers: [(u8, bool); 2],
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
            trigger_owners: BTreeMap::new(),
            contributions: Vec::new(),
            triggers: [(0, false); 2],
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
        self.plugin_sources[index] = Some((target, state, held));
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
                        !self.local_config(plugin)
                            || self.trigger_owners.get(&target) == Some(&index)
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
            Target::DualSense { .. } | Target::Xbox { .. } => {
                unreachable!("手柄目标必须由所属协议处理")
            }
        }
    }
}

/// 所有协议按固定物理源索引提供快照；只有活动层会生成输出。
pub(in crate::mapping) struct Sources {
    bindings: [Option<ButtonBinding>; SOURCE_COUNT],
    down: [bool; SOURCE_COUNT],
}

enum LayerMapper {
    DualSense(Box<DualSenseMapper>),
    Xbox(Box<XboxMapper>),
}

impl LayerMapper {
    fn new(profile: Layer) -> Self {
        match profile {
            Layer::DualSense(profile) => Self::DualSense(Box::new(DualSenseMapper::new(profile))),
            Layer::Xbox(profile) => Self::Xbox(Box::new(XboxMapper::new(profile))),
        }
    }

    fn replace(&mut self, profile: Layer) {
        match (self, profile) {
            (Self::DualSense(mapper), Layer::DualSense(profile)) => mapper.replace(profile),
            (Self::Xbox(mapper), Layer::Xbox(profile)) => mapper.replace(profile),
            (mapper, profile) => *mapper = Self::new(profile),
        }
    }

    fn prepare(&mut self, input: &InputReport) -> Sources {
        match (self, input) {
            (Self::DualSense(mapper), InputReport::DualSense(input)) => mapper.prepare(input),
            (Self::Xbox(mapper), InputReport::Xbox(input)) => mapper.prepare(input),
            _ => unreachable!("输入报告与映射配置的协议必须一致"),
        }
    }

    fn reset(&mut self, previous: &[bool; SOURCE_COUNT]) {
        match self {
            Self::DualSense(mapper) => mapper.reset(previous),
            Self::Xbox(mapper) => mapper.reset(previous),
        }
    }

    fn apply(
        &mut self,
        input: &InputReport,
        consumed: &[bool; SOURCE_COUNT],
        output: &mut Output,
    ) -> InputReport {
        match (self, input) {
            (Self::DualSense(mapper), InputReport::DualSense(input)) => {
                InputReport::DualSense(mapper.apply_prepared(input, consumed, output))
            }
            (Self::Xbox(mapper), InputReport::Xbox(input)) => {
                InputReport::Xbox(mapper.apply_prepared(input, consumed, output))
            }
            _ => unreachable!("输入报告与映射配置的协议必须一致"),
        }
    }

    fn merge_prepared(
        &self,
        input: &InputReport,
        consumed: &[bool; SOURCE_COUNT],
        output: &mut Output,
    ) -> InputReport {
        match (self, input) {
            (Self::DualSense(mapper), InputReport::DualSense(input)) => {
                InputReport::DualSense(mapper.merge_prepared(input, consumed, output))
            }
            (Self::Xbox(mapper), InputReport::Xbox(input)) => {
                InputReport::Xbox(mapper.merge_prepared(input, consumed, output))
            }
            _ => unreachable!("输入报告与映射配置的协议必须一致"),
        }
    }
}

pub(crate) struct Mapper {
    layers: [LayerMapper; 4],
    shifts: system::State,
    last_input: Option<InputReport>,
    consumed: [bool; SOURCE_COUNT],
    output: Output,
    profiles: [Layer; 4],
    plugin_reset: bool,
    plugin_owners: PluginOwners,
}

struct PluginOwners {
    held_since: [Option<u64>; SOURCE_COUNT + 2],
    report: u64,
    sticks: BTreeMap<crate::plugins::StickTarget, usize>,
}

impl Default for PluginOwners {
    fn default() -> Self {
        Self {
            held_since: [None; SOURCE_COUNT + 2],
            report: 0,
            sticks: BTreeMap::new(),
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

fn select_stick_config(current: Option<usize>, magnitude: [f64; 2]) -> usize {
    const HYSTERESIS: f64 = 0.05;
    let strongest = usize::from(magnitude[1] > magnitude[0]);
    current
        .filter(|&index| {
            magnitude[index] > 0.0 && magnitude[strongest] < magnitude[index] + HYSTERESIS
        })
        .unwrap_or(strongest)
}

impl Mapper {
    pub(crate) fn new(profile: Profile) -> Self {
        Self {
            profiles: profile.layers.clone(),
            layers: profile.layers.map(LayerMapper::new),
            shifts: system::State::default(),
            last_input: None,
            consumed: [false; SOURCE_COUNT],
            output: Output::default(),
            plugin_reset: true,
            plugin_owners: PluginOwners::default(),
        }
    }

    pub(crate) fn replace(&mut self, profile: Profile) {
        self.profiles = profile.layers.clone();
        self.plugin_reset = true;
        self.output = Output::default();
        self.plugin_owners = PluginOwners::default();
        for (mapper, layer) in self.layers.iter_mut().zip(profile.layers) {
            mapper.replace(layer);
        }
        self.shifts = system::State::default();
        if let Some(input) = self.last_input {
            let sources = self.layers.each_mut().map(|mapper| mapper.prepare(&input));
            self.shifts.previous = sources.map(|source| source.down);
            self.layers[0].reset(&self.shifts.previous[0]);
        }
    }

    pub(crate) fn apply(&mut self, input: &InputReport) -> InputReport {
        let sources = self.layers.each_mut().map(|mapper| mapper.prepare(input));
        let previous = self.shifts.layer;
        let baseline = self.shifts.previous;
        let consumed = self.shifts.update(&sources);
        self.consumed = consumed;
        if previous != self.shifts.layer {
            self.plugin_reset = true;
            self.output.contributions.clear();
            self.output.button_owners.clear();
            self.output.trigger_owners.clear();
            self.plugin_owners = PluginOwners::default();
            self.layers[self.shifts.layer].reset(&baseline[self.shifts.layer]);
        }
        self.last_input = Some(*input);
        self.output.prepare();
        self.layers[self.shifts.layer].apply(input, &consumed, &mut self.output)
    }

    /// 复用本报告的源状态、行为结果和消费标记，仅重新合并插件贡献。
    pub(crate) fn remix(&mut self) -> InputReport {
        let input = self.last_input.expect("合并插件贡献前已有有效报告");
        self.output.prepare();
        self.layers[self.shifts.layer].merge_prepared(&input, &self.consumed, &mut self.output)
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
        raw: padnorm_plugin_api::InputState,
        registry: &crate::plugins::Registry,
    ) -> Vec<padnorm_plugin_api::InputFrame> {
        use padnorm_plugin_api::{InputFrame, Stick};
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
                let position = &mut frames[plugin]
                    .controls
                    .sticks
                    .entry(key.id.clone())
                    .or_default()
                    .position;
                for (position, value) in position.iter_mut().zip(input) {
                    *position += value;
                }
                if local[plugin] && !frames[plugin].binding_config.contains_key(&key.id) {
                    let owner = if sticks[1 - index].plugin == Some(target) {
                        let magnitude =
                            raw_sticks.map(|state| state.position[0].hypot(state.position[1]));
                        select_stick_config(
                            self.plugin_owners.sticks.get(&target).copied(),
                            magnitude,
                        )
                    } else {
                        index
                    };
                    self.plugin_owners.sticks.insert(target, owner);
                    frames[plugin].binding_config.insert(
                        key.id.clone(),
                        profile.binding_config(PluginSlot::Stick(owner), &key, registry),
                    );
                }
            }
        }
        let mut trigger_owners = BTreeMap::new();
        for (index, config) in [profile.left_trigger(), profile.right_trigger()]
            .into_iter()
            .enumerate()
        {
            let (value, pressed) = self.output.triggers[index];
            let held = self
                .plugin_owners
                .held_since(SOURCE_COUNT + index, pressed || value != 0);
            if let Some(target) = config.plugin
                && let Some(plugin) = target.plugin(registry)
            {
                let state = ButtonState { value, pressed };
                let current = frames[plugin]
                    .controls
                    .triggers
                    .entry(target.key(registry).id)
                    .or_default();
                if local[plugin] {
                    if let Some(since) = held {
                        let candidate = (since, index, state);
                        let owner = trigger_owners.entry(target).or_insert(candidate);
                        if (since, index) < (owner.0, owner.1) {
                            *owner = candidate;
                        }
                    }
                } else {
                    current.pressed |= state.pressed;
                    current.value = current.value.max(state.value);
                }
            }
        }
        self.output.trigger_owners.clear();
        for (target, (_, index, state)) in trigger_owners {
            let plugin = target.plugin(registry).expect("已解析插件控件");
            let key = target.key(registry);
            let config = profile.binding_config(PluginSlot::Trigger(index), &key, registry);
            frames[plugin].binding_config.insert(key.id.clone(), config);
            frames[plugin].controls.triggers.insert(key.id, state);
            self.output.trigger_owners.insert(target, index);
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
            label: || i18n!(turbo_period),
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
            label: || i18n!(turbo_jitter),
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
#[path = "../../tests/src/mapping/mod_test.rs"]
mod tests;
