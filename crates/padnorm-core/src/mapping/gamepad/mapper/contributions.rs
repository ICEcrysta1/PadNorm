//! 输出合并、插件帧及同一局部配置目标的按键归属。

use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::sync::Arc;

use padnorm_plugin_api::BindingConfig;
use padnorm_plugin_api::ButtonState;
use padnorm_plugin_api::ControlId;
use padnorm_plugin_api::OutputFrame;
use padnorm_plugin_api::TouchpadContact;
use padnorm_plugin_api::TriggerContribution;

use super::mapping::Mapper;
use crate::mapping::StickConfig;
use crate::mapping::TriggerConfig;
use crate::mapping::gamepad::Axis;
use crate::mapping::gamepad::AxisConfig;
use crate::mapping::gamepad::AxisInput;
use crate::mapping::gamepad::AxisKind;
use crate::mapping::gamepad::PressSource;
use crate::mapping::gamepad::PressTable;
use crate::mapping::gamepad::Target;
use crate::mapping::gamepad::TouchpadSide;
use crate::mapping::gamepad::controls::axes::AxisTable;
use crate::mapping::keyboard::State as KeyboardState;
use crate::mapping::mouse::State as MouseState;
use crate::plugins::PluginInput;
use crate::plugins::Registry;
use crate::settings::profile::PluginSlot;

/// 跨设备目标的期望输出只由共享映射层归并和持有。
pub(super) struct Output {
    registry: Arc<Registry>,
    /// 会话是否收帧、配置是否按绑定区分，随注册快照一起更新。
    modes: Vec<BindingMode>,
    pub(super) keyboard: KeyboardState,
    pub(super) mouse: MouseState,
    pub(super) plugins: BTreeMap<crate::plugins::ButtonTarget, ButtonState>,
    plugin_sources: PressTable<Option<(crate::plugins::ButtonTarget, ButtonState, bool)>>,
    pub(super) button_owners: BTreeMap<crate::plugins::ButtonTarget, PressSource>,
    pub(super) triggers: AxisTable<ButtonState>,
    pub(super) buttons: PressTable<ButtonState>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum BindingMode {
    Inactive,
    Shared,
    Local,
}

fn binding_modes(registry: &Registry) -> Vec<BindingMode> {
    registry
        .manifests()
        .iter()
        .map(|manifest| {
            if !registry.needs_session(manifest) {
                BindingMode::Inactive
            } else if registry.local_fields(&manifest.guid).next().is_some() {
                BindingMode::Local
            } else {
                BindingMode::Shared
            }
        })
        .collect()
}

impl Output {
    pub(super) fn new(registry: Arc<Registry>) -> Self {
        Self {
            modes: binding_modes(&registry),
            registry,
            keyboard: KeyboardState::default(),
            mouse: MouseState::default(),
            plugins: BTreeMap::new(),
            plugin_sources: PressTable::default(),
            button_owners: BTreeMap::new(),
            triggers: AxisTable::default(),
            buttons: PressTable::default(),
        }
    }
    pub(super) fn prepare(&mut self) {
        self.keyboard = KeyboardState::default();
        self.mouse = MouseState::default();
        self.plugins.clear();
        self.plugin_sources = PressTable::default();
        self.triggers = AxisTable::default();
        self.buttons = PressTable::default();
    }

    pub(super) fn record_plugin_button(
        &mut self,
        source: PressSource,
        target: crate::plugins::ButtonTarget,
        state: ButtonState,
        held: bool,
    ) {
        self.plugin_sources[source] = Some((target.clone(), state, held || state.value != 0));
        self.merge(Target::Plugin { plugin: target }, state);
    }

    pub(super) fn plugin_button(
        &self,
        target: &crate::plugins::ButtonTarget,
        source: PressSource,
        contributions: &[OutputFrame],
    ) -> ButtonState {
        let Some(plugin) = target.plugin(&self.registry) else {
            return ButtonState::default();
        };
        if self.modes[plugin] == BindingMode::Local
            && self.button_owners.get(target) != Some(&source)
        {
            return ButtonState::default();
        }
        contributions
            .get(plugin)
            .and_then(|output| output.buttons.get(&target.key().id))
            .copied()
            .unwrap_or_default()
    }

    pub(super) fn stick_contribution(
        &self,
        config: &StickConfig,
        contributions: &[OutputFrame],
    ) -> padnorm_plugin_api::StickContribution {
        config
            .plugin
            .as_ref()
            .and_then(|target| {
                let plugin = target.plugin(&self.registry)?;
                contributions
                    .get(plugin)?
                    .sticks
                    .get(&target.key().id)
                    .copied()
            })
            .unwrap_or_default()
    }

    pub(super) fn trigger_contribution(
        &self,
        axis: Axis,
        config: &TriggerConfig,
        contributions: &[OutputFrame],
    ) -> Option<TriggerContribution> {
        config.plugin.as_ref().and_then(|target| {
            let plugin = target.plugin(&self.registry)?;
            if self.modes[plugin] == BindingMode::Local {
                let ButtonState { value, pressed } = self.triggers[axis];
                if !pressed && value == 0 {
                    return None;
                }
            }
            contributions
                .get(plugin)?
                .triggers
                .get(&target.key().id)
                .copied()
        })
    }

    pub(super) fn merge(&mut self, target: Target, state: ButtonState) {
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
                let target = &mut self.buttons[gamepad.into()];
                target.pressed |= state.pressed;
                target.value = target.value.max(state.value);
            }
        }
    }
}

#[derive(Default)]
pub(super) struct PluginOwners {
    held_since: PressTable<Option<u64>>,
    report: u64,
}

impl PluginOwners {
    fn held_since(&mut self, source: PressSource, held: bool) -> Option<u64> {
        let since = &mut self.held_since[source];
        if held {
            Some(*since.get_or_insert(self.report))
        } else {
            *since = None;
            None
        }
    }
}

/// 插件绑定的静态部分：身份、来源、曲线与局部配置只随配置或注册表快照变化，
/// 替换时解析一次，逐帧共享曲线和局部配置。
pub(super) struct PluginBinding {
    plugin: usize,
    control_id: String,
    source: String,
    config: Option<Arc<BindingConfig>>,
}

#[derive(Default)]
pub(super) struct LayerPlugins {
    buttons: PressTable<Option<PluginBinding>>,
    axes: AxisTable<Option<(PluginBinding, Arc<AxisConfig>)>>,
}

impl Mapper {
    pub(crate) fn set_plugin_registry(&mut self, registry: Arc<Registry>) {
        self.output.modes = binding_modes(&registry);
        self.output.registry = registry;
        self.prepare_plugin_bindings();
    }

    pub(super) fn prepare_plugin_bindings(&mut self) {
        let registry = self.output.registry.clone();
        for (layer, profile) in self.profiles.iter().enumerate() {
            let entry = |slot: PluginSlot, plugin: usize, key: &ControlId| {
                let config = match self.output.modes[plugin] {
                    BindingMode::Inactive => return None,
                    BindingMode::Shared => None,
                    BindingMode::Local => {
                        Some(Arc::new(profile.binding_config(slot, key, &registry)))
                    }
                };
                Some(PluginBinding {
                    plugin,
                    source: slot.key(),
                    config,
                    control_id: key.id.clone(),
                })
            };
            self.plugin_bindings[layer] = LayerPlugins {
                buttons: PressTable::from_fn(|source| {
                    let Target::Plugin { plugin } = &self.bindings[layer][source].as_ref()?.target
                    else {
                        return None;
                    };
                    entry(
                        PluginSlot::Button(source),
                        plugin.plugin(&registry)?,
                        plugin.key(),
                    )
                }),
                axes: AxisTable::from_fn(|axis| {
                    if !self.capabilities.has_axis(axis) {
                        return None;
                    }
                    let (plugin, key, curve) = match profile.axis(axis) {
                        AxisConfig::Stick(config) => {
                            let target = config.plugin.as_ref()?;
                            (
                                target.plugin(&registry)?,
                                target.key(),
                                AxisConfig::Stick(StickConfig {
                                    plugin: None,
                                    ..config.clone()
                                }),
                            )
                        }
                        AxisConfig::Trigger(config) => {
                            let target = config.plugin.as_ref()?;
                            (
                                target.plugin(&registry)?,
                                target.key(),
                                AxisConfig::Trigger(TriggerConfig {
                                    plugin: None,
                                    ..config.clone()
                                }),
                            )
                        }
                    };
                    Some((entry(PluginSlot::Axis(axis), plugin, key)?, Arc::new(curve)))
                }),
            };
        }
    }

    pub(crate) fn take_invalidated_plugins(&mut self) -> BTreeSet<usize> {
        std::mem::take(&mut self.state.invalidated_plugins)
    }

    pub(super) fn invalidate_layer_plugins(&mut self, layers: impl IntoIterator<Item = usize>) {
        for index in layers {
            let layer = &self.plugin_bindings[index];
            for source in PressSource::all() {
                if let Some(binding) = &layer.buttons[source] {
                    self.state.invalidated_plugins.insert(binding.plugin);
                }
            }
            for axis in Axis::ALL {
                if let Some((binding, _)) = &layer.axes[axis] {
                    self.state.invalidated_plugins.insert(binding.plugin);
                }
            }
        }
    }

    pub(crate) fn plugin_inputs(&mut self) -> Vec<PluginInput> {
        use padnorm_plugin_api::InputFrameData;
        let registry = self.output.registry.clone();
        #[expect(
            clippy::expect_used,
            reason = "只有已完成实体采样与映射的会话才构建插件输入"
        )]
        let physical = self.last_input.as_ref().expect("插件输入前已收到实体状态");
        let raw = physical.raw;
        let [left_touch, right_touch] = physical.touchpad.contacts();
        let bindings = &self.plugin_bindings[self.state.shifts.layer];
        // 停用和纯主题插件只占索引，不构建动态数据或触发其他会话重复收帧。
        let mut raw_state = None;
        let mut touch_owners = vec![None; self.output.modes.len()];
        let mut frames: Vec<_> = registry
            .manifests()
            .iter()
            .zip(&self.output.modes)
            .map(|(manifest, mode)| {
                if *mode == BindingMode::Inactive {
                    return PluginInput::default();
                }
                let raw_state = raw_state
                    .get_or_insert_with(|| Arc::new(padnorm_plugin_api::InputState::from(raw)));
                let mut frame = InputFrameData {
                    raw: raw_state.clone(),
                    controls: Default::default(),
                    touchpad: None,
                    binding_config: BTreeMap::new(),
                };
                frame.controls.buttons.extend(
                    manifest
                        .buttons
                        .iter()
                        .map(|item| (item.id.clone(), ButtonState::default())),
                );
                PluginInput {
                    frame,
                    curves: BTreeMap::new(),
                    sources: BTreeMap::new(),
                }
            })
            .collect();
        for (target, state) in &self.output.plugins {
            if let Some(plugin) = target.plugin(&registry)
                && self.output.modes[plugin] == BindingMode::Shared
            {
                frames[plugin]
                    .frame
                    .controls
                    .buttons
                    .insert(target.key().id.clone(), *state);
            }
        }
        let select_touch =
            |input: &mut PluginInput, touch_owner: &mut Option<_>, (since, source)| {
                if let PressSource::Touchpad(side, _) = source
                    && let Some([x, y]) = match side {
                        TouchpadSide::Left => left_touch,
                        TouchpadSide::Right => right_touch,
                        TouchpadSide::Whole => left_touch.or(right_touch),
                    }
                    && touch_owner.is_none_or(|owner| (since, source) < owner)
                {
                    *touch_owner = Some((since, source));
                    input.frame.touchpad = Some(TouchpadContact { x, y });
                }
            };
        self.state.plugin_owners.report += 1;
        let mut button_owners = BTreeMap::new();
        for source in PressSource::all() {
            let state = self.output.plugin_sources[source].as_ref();
            let held = self
                .state
                .plugin_owners
                .held_since(source, state.is_some_and(|(_, _, held)| *held));
            if let (Some((target, state, _)), Some(since)) = (state, held)
                && let Some(binding) = &bindings.buttons[source]
            {
                // 无局部配置时，逻辑按钮合并所有有效来源，触点也按这些来源选取。
                if binding.config.is_none() {
                    select_touch(
                        &mut frames[binding.plugin],
                        &mut touch_owners[binding.plugin],
                        (since, source),
                    );
                }
                let candidate = (since, source, *state, binding);
                let owner = button_owners.entry(target).or_insert(candidate);
                if (since, source) < (owner.0, owner.1) {
                    *owner = candidate;
                }
            }
        }
        self.output.button_owners.clear();
        for (target, (since, source, state, binding)) in button_owners {
            let input = &mut frames[binding.plugin];
            input
                .sources
                .insert(binding.control_id.clone(), binding.source.clone());
            if let Some(config) = &binding.config {
                select_touch(input, &mut touch_owners[binding.plugin], (since, source));
                input
                    .frame
                    .binding_config
                    .insert(binding.control_id.clone(), config.clone());
                input
                    .frame
                    .controls
                    .buttons
                    .insert(binding.control_id.clone(), state);
                self.output.button_owners.insert(target.clone(), source);
            }
        }

        for axis in Axis::ALL {
            let Some((binding, curve)) = &bindings.axes[axis] else {
                continue;
            };
            let input = &mut frames[binding.plugin];
            let id = &binding.control_id;
            input.sources.insert(id.clone(), binding.source.clone());
            let use_config = if axis.kind() == AxisKind::Trigger {
                let state = self.output.triggers[axis];
                input.frame.controls.triggers.insert(id.clone(), state);
                state.pressed || state.value != 0
            } else {
                let state = raw
                    .control(axis)
                    .and_then(AxisInput::stick)
                    .unwrap_or_default();
                input.frame.controls.sticks.insert(id.clone(), state);
                true
            };
            if use_config && let Some(config) = &binding.config {
                input
                    .frame
                    .binding_config
                    .insert(id.clone(), config.clone());
            }
            input.curves.insert(id.clone(), curve.clone());
        }
        frames
    }
}
