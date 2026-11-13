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
pub(crate) use profile::{Layer, Profile};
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

// 共享源容量覆盖当前最多的23个实体按键与4个触摸板分区动作。
const SOURCE_COUNT: usize = 27;

/// 跨设备目标的期望输出只由共享映射层归并和持有。
pub(in crate::mapping) struct Output {
    registry: std::sync::Arc<crate::plugins::Registry>,
    keyboard: KeyboardState,
    mouse: MouseState,
    plugins: BTreeMap<crate::plugins::ButtonTarget, ButtonState>,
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
        self.triggers = [(0, false); 2];
    }

    fn plugin_button(&self, target: crate::plugins::ButtonTarget) -> ButtonState {
        target
            .plugin(&self.registry)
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

    fn trigger(&self, config: &TriggerConfig, (value, pressed): (u8, bool)) -> (u8, bool) {
        let contribution = config
            .plugin
            .and_then(|target| {
                target
                    .plugin(&self.registry)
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
        }
    }

    pub(crate) fn replace(&mut self, profile: Profile) {
        self.profiles = profile.layers.clone();
        self.plugin_reset = true;
        self.output = Output::default();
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

    pub(crate) fn plugin_registry(&self) -> &crate::plugins::Registry {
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
        &self,
        raw: padnorm_plugin_api::InputState,
        registry: &crate::plugins::Registry,
    ) -> Vec<padnorm_plugin_api::InputFrame> {
        use padnorm_plugin_api::{InputFrame, Stick};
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
            if let Some(plugin) = target.plugin(registry) {
                frames[plugin]
                    .controls
                    .buttons
                    .insert(target.key(registry).id, *state);
            }
        }
        let profile = &self.profiles[self.shifts.layer];
        for (config, source) in [
            (profile.left_stick(), Stick::Left),
            (profile.right_stick(), Stick::Right),
        ] {
            if let Some(target) = config.plugin
                && let Some(plugin) = target.plugin(registry)
            {
                let state = axes::BuiltinStick.process(
                    raw.sticks.get(&source).copied().unwrap_or_default(),
                    config,
                    Duration::ZERO,
                );
                let position = &mut frames[plugin]
                    .controls
                    .sticks
                    .entry(target.key(registry).id)
                    .or_default()
                    .position;
                for (position, value) in position.iter_mut().zip(state.position) {
                    *position += value;
                }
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
                let current = frames[plugin]
                    .controls
                    .triggers
                    .entry(target.key(registry).id)
                    .or_default();
                current.pressed |= state.pressed;
                current.value = current.value.max(state.value);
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
mod tests {
    use super::*;

    #[test]
    fn unavailable_plugin_bindings_leave_other_mappings_and_plugins_running() {
        use crate::plugins::{InputAdapter, Registry};
        use padnorm_plugin_api::{
            Button, InputState, OutputFrame, Stick, StickContribution, Trigger, TriggerContribution,
        };
        let mut registry = Registry::default();
        registry.register(serde_saphyr::from_str("id: healthy\nguid: 019b6bae-8fc4-49c9-aef2-2e392d022e7e\nname: {en: 正常插件}\nbuttons: [{id: action, name: {en: 动作}}]\nsticks: [{id: assist, name: {en: 摇杆}}]\ntriggers: [{id: trigger, name: {en: 扳机}}]\n").unwrap()).unwrap();
        let registry = Box::leak(Box::new(registry));
        let missing: Target =
            serde_saphyr::from_str("{plugin: {plugin: __failed_plugin__, id: button}}").unwrap();
        let missing_stick =
            serde_saphyr::from_str("{plugin: __failed_plugin__, id: axis}").unwrap();
        let missing_trigger =
            serde_saphyr::from_str("{plugin: __failed_plugin__, id: trigger}").unwrap();
        for device in crate::devices::gamepad::DEVICES {
            let mut profile = Profile::for_device(device);
            let (south, east) = if device.is_xbox() {
                (
                    GamepadButton::Xbox(XboxButton::A),
                    GamepadButton::Xbox(XboxButton::B),
                )
            } else {
                (
                    GamepadButton::DualSense(DualSenseButton::Cross),
                    GamepadButton::DualSense(DualSenseButton::Circle),
                )
            };
            let layer = &mut profile.layers[0];
            layer.binding_mut(south).unwrap().target = missing;
            layer.binding_mut(east).unwrap().target = Target::Plugin {
                plugin: registry.button_targets()[0],
            };
            layer.left_stick_mut().plugin = Some(missing_stick);
            layer.left_trigger_mut().plugin = Some(missing_trigger);
            layer.right_stick_mut().plugin = Some(registry.sticks()[0]);
            layer.right_trigger_mut().plugin = Some(registry.triggers()[0]);
            let input = if device.is_xbox() {
                InputReport::Xbox(crate::devices::gamepad::xbox::InputReport {
                    buttons: 0x5000,
                    left_stick: [1000, -2000],
                    left_trigger: 50,
                    ..Default::default()
                })
            } else {
                let mut bytes = [0; 64];
                bytes[0] = 1;
                bytes[1..5].copy_from_slice(&[160, 96, 128, 128]);
                bytes[5] = 50;
                bytes[8] = 0x38;
                InputReport::DualSense(
                    crate::devices::gamepad::sony::dualsense::InputReport::from_bytes(bytes)
                        .unwrap(),
                )
            };
            let read = |report: &InputReport| -> InputState {
                match report {
                    InputReport::Xbox(report) => report.plugin_input(device.id).unwrap(),
                    InputReport::DualSense(report) => report.plugin_input(device.id).unwrap(),
                }
            };
            let raw = read(&input);
            let mut mapper = Mapper::new(profile);
            mapper.output.registry = std::sync::Arc::new(registry.clone());
            mapper.apply(&input);
            let frames = mapper.plugin_inputs(raw.clone(), registry);
            assert_eq!(frames.len(), 1);
            assert!(!frames[0].controls.buttons["action"].pressed);
            assert_eq!(frames[0].controls.sticks.len(), 1);
            assert_eq!(frames[0].controls.triggers.len(), 1);
            mapper.set_plugin_outputs(vec![OutputFrame {
                buttons: BTreeMap::from([(
                    "action".into(),
                    ButtonState {
                        pressed: true,
                        value: 255,
                    },
                )]),
                sticks: BTreeMap::from([(
                    "assist".into(),
                    StickContribution {
                        position: [0.25, 0.0],
                        ..Default::default()
                    },
                )]),
                triggers: BTreeMap::from([(
                    "trigger".into(),
                    TriggerContribution {
                        value: 160,
                        ..Default::default()
                    },
                )]),
            }]);
            let mapped = read(&mapper.remix());
            assert!(mapped.buttons[&Button::South].pressed);
            assert!(mapped.buttons[&Button::East].pressed);
            assert!(mapped.buttons[&Button::West].pressed);
            assert_eq!(mapped.sticks[&Stick::Left], raw.sticks[&Stick::Left]);
            assert_eq!(mapped.triggers[&Trigger::Left].value, 50);
            assert!(mapped.sticks[&Stick::Right].position[0] > 0.2);
            assert_eq!(mapped.triggers[&Trigger::Right].value, 160);
        }
    }

    #[test]
    #[cfg(windows)]
    fn registered_contributions_merge_before_native_encoding_for_all_models() {
        use crate::{
            devices::gamepad::DEVICES,
            plugins::{InputAdapter, Registry},
        };
        let root = std::env::temp_dir().join(format!("padnorm-pipeline-{}", std::process::id()));
        let directory = root.join("offline/directory-is-not-id");
        std::fs::create_dir_all(&directory).unwrap();
        std::fs::write(directory.join("manifest.yaml"), "id: test\nguid: 019b6bae-8fc4-49c9-aef2-2e392d022e7e\nname: {en: 测试}\nsticks: [{id: aim, name: {en: 摇杆}}]\nbuttons: [{id: action, name: {en: 按钮}}]\ntriggers: [{id: fire, name: {en: 扳机}}]\n").unwrap();
        std::fs::write(
            directory.join("main.lua"),
            r#"
            return {
                init = function() assert(jit.status()) end,
                reset = function() end,
                process = function(input)
                    assert(input.controls.sticks.aim and input.controls.buttons.action)
                    return {
                        sticks = { aim = { position = {0.00003, 0.0} } },
                        buttons = { action = { pressed = true, value = input.controls.triggers.fire.value } },
                        triggers = { fire = { pressed = true, value = 100, delta = 20.0 } },
                    }
                end,
                shutdown = function() end,
            }
        "#,
        )
        .unwrap();
        let registry = Box::leak(Box::new(Registry::load(&root).unwrap()));
        for device in DEVICES {
            let mut profile = Profile {
                layers: std::array::from_fn(|_| Layer::for_device(device)),
            };
            let source = device.buttons[0];
            for layer in &mut profile.layers {
                layer.left_stick_mut().plugin = Some(registry.sticks()[0]);
                layer.left_trigger_mut().plugin = Some(registry.triggers()[0]);
                layer.binding_mut(source).unwrap().target = Target::Plugin {
                    plugin: registry.button_targets()[0],
                };
            }
            let input = if device.is_xbox() {
                InputReport::Xbox(crate::devices::gamepad::xbox::InputReport {
                    left_stick: [1, -2],
                    left_trigger: 50,
                    ..Default::default()
                })
            } else {
                let mut bytes = [0; 64];
                bytes[0] = 1;
                bytes[1..5].copy_from_slice(&[128, 128, 128, 128]);
                bytes[5] = 50;
                bytes[8] = 8;
                InputReport::DualSense(
                    crate::devices::gamepad::sony::dualsense::InputReport::from_bytes(bytes)
                        .unwrap(),
                )
            };
            let mut mapper = Mapper::new(profile.clone());
            mapper.output.registry = std::sync::Arc::new(registry.clone());
            mapper.apply(&input);
            mapper.take_plugin_reset();
            let raw = match &input {
                InputReport::Xbox(report) => report.plugin_input(device.id).unwrap(),
                InputReport::DualSense(report) => report.plugin_input(device.id).unwrap(),
            };
            let cold = std::time::Instant::now();
            let mut runtime = crate::plugins::runtime::Runtime::new(
                registry,
                crate::plugins::runtime::Wake::new().unwrap(),
            );
            runtime.input(mapper.plugin_inputs(raw.clone(), registry));
            let deadline = std::time::Instant::now() + Duration::from_secs(5);
            loop {
                runtime.poll();
                assert!(runtime.diagnostics.is_empty(), "{:?}", runtime.diagnostics);
                if runtime.outputs()[0].buttons.contains_key("action") {
                    break;
                }
                assert!(
                    std::time::Instant::now() < deadline,
                    "{}工作进程无结果",
                    device.id
                );
                std::thread::sleep(Duration::from_millis(1));
            }
            mapper.set_plugin_outputs(runtime.outputs());
            let output = mapper.remix();
            let cold = cold.elapsed();
            match output {
                InputReport::Xbox(report) => {
                    assert_eq!(report.left_stick, [2, -2]);
                    assert_eq!(report.left_trigger, 120);
                    assert_ne!(report.buttons & 0x1000, 0);
                }
                InputReport::DualSense(report) => {
                    assert_eq!(report.as_bytes()[1], 128);
                    assert_eq!(report.as_bytes()[5], 120);
                    assert!(
                        crate::devices::gamepad::sony::dualsense::buttons::shoulder::l2::pressed(
                            &report
                        )
                    );
                    assert!(
                        crate::devices::gamepad::sony::dualsense::buttons::face::cross::pressed(
                            &report
                        )
                    );
                }
            }
            for _ in 0..3 {
                assert_eq!(
                    mapper.remix(),
                    output,
                    "异步重合不得累加贡献：{}",
                    device.id
                );
            }
            let frames = mapper.plugin_inputs(raw.clone(), registry);
            assert_eq!(frames[0].raw, raw);
            assert_eq!(frames[0].controls.triggers["fire"].value, 50);
            assert!(
                !frames[0].controls.buttons["action"].pressed,
                "插件输出不得反灌逻辑输入"
            );
            // 定点测量完整软件链路：原始报告→映射→Lua工作进程→最终协议报告；不含驱动提交。
            let mut samples = Vec::new();
            for sample in 0..128 {
                let value = if sample % 2 == 0 { 51 } else { 50 };
                let mut report = input;
                match &mut report {
                    InputReport::Xbox(report) => report.left_trigger = value,
                    InputReport::DualSense(report) => report.as_bytes_mut()[5] = value,
                }
                let started = std::time::Instant::now();
                mapper.apply(&report);
                let raw = match &report {
                    InputReport::Xbox(report) => report.plugin_input(device.id).unwrap(),
                    InputReport::DualSense(report) => report.plugin_input(device.id).unwrap(),
                };
                runtime.input(mapper.plugin_inputs(raw, registry));
                loop {
                    runtime.wake.clear();
                    runtime.poll();
                    assert!(runtime.diagnostics.is_empty(), "{:?}", runtime.diagnostics);
                    if runtime.outputs()[0].buttons["action"].value == value {
                        break;
                    }
                    assert!(started.elapsed() < Duration::from_secs(5));
                    unsafe {
                        windows_sys::Win32::System::Threading::WaitForSingleObject(
                            runtime.wake.handle(),
                            1,
                        );
                    }
                }
                mapper.set_plugin_outputs(runtime.outputs());
                mapper.remix();
                samples.push(started.elapsed());
            }
            samples.sort();
            eprintln!(
                "{} 软件链路：首次 {:?}，128次稳态 p50 {:?} / p95 {:?}",
                device.id, cold, samples[64], samples[121]
            );
            // 替换贡献在新实体输入到达、插件尚未回复时仍保持处理后位置。
            mapper.set_plugin_outputs(vec![padnorm_plugin_api::OutputFrame {
                sticks: BTreeMap::from([(
                    "aim".into(),
                    padnorm_plugin_api::StickContribution {
                        position: [0.25, -0.125],
                        mix: padnorm_plugin_api::StickMix::Replace,
                    },
                )]),
                ..Default::default()
            }]);
            let held = mapper.remix();
            let mut moved = input;
            match &mut moved {
                InputReport::Xbox(report) => report.left_stick = [i16::MAX, i16::MIN],
                InputReport::DualSense(report) => {
                    report.as_bytes_mut()[1..3].copy_from_slice(&[255, 255])
                }
            }
            let pending = mapper.apply(&moved);
            let position = |report: InputReport| match report {
                InputReport::Xbox(report) => {
                    report.plugin_input(device.id).unwrap().sticks[&padnorm_plugin_api::Stick::Left]
                        .position
                }
                InputReport::DualSense(report) => {
                    report.plugin_input(device.id).unwrap().sticks[&padnorm_plugin_api::Stick::Left]
                        .position
                }
            };
            assert_eq!(
                position(pending),
                position(held),
                "替换结果不得与新输入错位相加"
            );
            assert_eq!(position(mapper.remix()), position(held), "重合不得累积贡献");
            mapper.set_plugin_outputs(vec![]);
            assert_eq!(mapper.remix(), moved, "撤销替换贡献应立即恢复当前实体输入");
            mapper.apply(&input);
            mapper.set_plugin_outputs(vec![]);
            assert_eq!(
                mapper.remix(),
                input,
                "撤销贡献应恢复原始精度：{}",
                device.id
            );
            mapper.replace(profile);
            assert!(mapper.take_plugin_reset());
            assert!(mapper.output.contributions.is_empty());
        }
        std::fs::remove_dir_all(root).unwrap();
        let config = StickConfig {
            circular: true,
            ..Default::default()
        };
        let encoded = config.apply_i16_with_plugin(
            [0, 0],
            padnorm_plugin_api::StickContribution {
                position: [2.0, 1.0],
                ..Default::default()
            },
        );
        assert!((f64::from(encoded[0]) / f64::from(encoded[1]) - 2.0).abs() < 0.001);
    }

    #[test]
    fn plugin_targets_collect_many_sources_and_preserve_native_input_for_all_models() {
        let mut registry = crate::plugins::Registry::default();
        registry
            .register(
                serde_saphyr::from_str(
                    "id: example\nguid: 019b6bae-8fc4-49c9-aef2-2e392d022e7e\nname: {en: 示例}\nbuttons: [{id: action, name: {en: 动作}}]\n",
                )
                .unwrap(),
            )
            .unwrap();
        let plugin = registry.button_targets()[0];
        for device in crate::devices::gamepad::DEVICES {
            let mut profile = Profile::for_device(device);
            for source in &device.buttons[..2] {
                profile.layers[0].binding_mut(*source).unwrap().target = Target::Plugin { plugin };
            }
            let mut mapper = Mapper::new(profile);
            for (pressed, expected) in [(3, true), (1, true), (0, false)] {
                let input = if device.is_xbox() {
                    InputReport::Xbox(crate::devices::gamepad::xbox::InputReport {
                        buttons: u16::from(pressed) << 12,
                        ..Default::default()
                    })
                } else {
                    let mut bytes = [0; 64];
                    bytes[0] = 1;
                    bytes[1..5].fill(128);
                    bytes[8] = (pressed << 5) | 8;
                    InputReport::DualSense(
                        crate::devices::gamepad::sony::dualsense::InputReport::from_bytes(bytes)
                            .unwrap(),
                    )
                };
                let output = mapper.apply(&input);
                assert_eq!(
                    mapper.output.plugins[&plugin],
                    ButtonState {
                        pressed: expected,
                        value: if expected { 255 } else { 0 }
                    }
                );
                // 声明阶段曾只收集目标并吞掉实体输出；完整接入按主体加贡献的契约保留主体。
                assert_eq!(output, input);
            }
            mapper.replace(Profile::for_device(device));
            assert!(mapper.output.plugins.is_empty());
        }
    }

    #[test]
    fn turbo_jitter_is_stable_within_each_cycle_and_independent_between_bindings() {
        let binding = ButtonBinding {
            turbo: true,
            turbo_jitter_ms: 10,
            ..ButtonBinding::identity(Target::Keyboard {
                keyboard: KeyboardKey::N,
            })
        };
        let input = ButtonState {
            pressed: true,
            value: 73,
        };
        let sequences: [Vec<Duration>; 4] = std::array::from_fn(|_| {
            let mut behavior = ButtonBehavior::default();
            let mut now = Duration::ZERO;
            let mut sequence = Vec::new();
            for _ in 0..64 {
                assert_eq!(behavior.process(input, &binding, now), input);
                let cycle = behavior.turbo_cycle.unwrap();
                assert_eq!(cycle.0, now);
                assert!(
                    (Duration::from_millis(90)..=Duration::from_millis(110)).contains(&cycle.1)
                );
                for (elapsed, pressed) in [
                    (cycle.1 / 2 - Duration::from_nanos(1), true),
                    (cycle.1 / 2, false),
                    (cycle.1 - Duration::from_nanos(1), false),
                ] {
                    let output = behavior.process(input, &binding, now + elapsed);
                    assert_eq!(output.pressed, pressed);
                    assert_eq!(output.value, if pressed { 73 } else { 0 });
                    assert_eq!(behavior.turbo_cycle, Some(cycle));
                }
                sequence.push(cycle.1);
                now += cycle.1;
            }
            // 长暂停后立即恢复当前周期，不重放错过的输入或循环追赶。
            now += Duration::from_secs(3600);
            assert!(behavior.process(input, &binding, now).pressed);
            assert_eq!(behavior.turbo_cycle.unwrap().0, now);
            behavior.process(ButtonState::default(), &binding, now);
            assert!(behavior.turbo_cycle.is_none());
            behavior.process(input, &binding, now);
            behavior.reset(input);
            assert!(behavior.turbo_cycle.is_none());
            assert!(
                !behavior
                    .process(
                        input,
                        &ButtonBinding {
                            toggle: true,
                            ..binding
                        },
                        now
                    )
                    .pressed
            );
            sequence
        });
        assert!(sequences[0].iter().any(|period| *period != sequences[0][0]));
        for sequence in &sequences[1..] {
            assert_ne!(sequence, &sequences[0]);
        }
    }

    #[test]
    fn turbo_parameter_edits_and_validation_keep_all_sampled_periods_valid() {
        let mut binding = ButtonBinding::identity(Target::Keyboard {
            keyboard: KeyboardKey::N,
        });
        for (interval, jitter, valid) in [
            (100, 10, true),
            (100, 98, true),
            (100, 99, false),
            (2, 0, true),
            (2, 1, false),
            (1, 0, false),
            (0, 0, false),
            (u32::MAX, 0, true),
            (u32::MAX, 1, false),
            (u32::MAX - 10, 10, true),
            (u32::MAX - 10, 11, false),
        ] {
            binding.turbo_interval_ms = interval;
            binding.turbo_jitter_ms = jitter;
            assert_eq!(binding.validate().is_ok(), valid, "{interval} ± {jitter}");
        }
        binding = ButtonBinding::identity(Target::Keyboard {
            keyboard: KeyboardKey::N,
        });
        let [interval, jitter] = ButtonBinding::TURBO_PARAMETERS;
        jitter.edit(&mut binding, 10.0);
        assert_eq!(binding.turbo_jitter_ms, 10);
        interval.edit(&mut binding, 5.0);
        assert_eq!((binding.turbo_interval_ms, binding.turbo_jitter_ms), (5, 3));
        jitter.edit(&mut binding, 100.0);
        assert_eq!(binding.turbo_jitter_ms, 3);
        interval.edit(&mut binding, 2.0);
        assert_eq!((binding.turbo_interval_ms, binding.turbo_jitter_ms), (2, 0));
        assert_eq!((jitter.range)(&binding), 0.0..=0.0);
        assert!(binding.validate().is_ok());
        let before = binding;
        interval.edit(&mut binding, f32::NAN);
        assert_eq!(binding, before);
    }
}
