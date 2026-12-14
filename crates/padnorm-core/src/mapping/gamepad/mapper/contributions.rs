//! 输出合并、插件帧及同一局部配置目标的按键归属。

use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::sync::Arc;

use padnorm_plugin_api::BindingConfig;
use padnorm_plugin_api::ButtonState;
use padnorm_plugin_api::ControlId;
use padnorm_plugin_api::OutputFrame;
use padnorm_plugin_api::StickContribution;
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
use crate::mapping::gamepad::controls::axes::AxisTable;
use crate::mapping::keyboard::State as KeyboardState;
use crate::mapping::mouse::State as MouseState;
use crate::plugins::PluginInput;
use crate::plugins::Registry;
use crate::settings::profile::PluginSlot;

/// 跨设备目标的期望输出只由共享映射层归并和持有。
pub(super) struct Output {
    registry: Arc<Registry>,
    /// 会话是否收帧、配置是否按绑定区分。运行实例退出时撤销对应绑定。
    modes: Vec<BindingMode>,
    pub(super) keyboard: KeyboardState,
    pub(super) mouse: MouseState,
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
            triggers: AxisTable::default(),
            buttons: PressTable::default(),
        }
    }

    pub(super) fn prepare(&mut self) {
        self.keyboard = KeyboardState::default();
        self.mouse = MouseState::default();
        self.triggers = AxisTable::default();
        self.buttons = PressTable::default();
    }
}

/// 按下状态与行程彼此独立，合并普通按键时分别取并集和最大值。
pub(super) fn merge_button(target: &mut ButtonState, state: ButtonState) {
    target.pressed |= state.pressed;
    target.value = target.value.max(state.value);
}

#[derive(Default)]
pub(super) struct PluginOwners {
    local: PressTable<bool>,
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
    pub(super) buttons: PressTable<Option<PluginBinding>>,
    /// 同一逻辑按键的来源只在绑定变化时分组。
    button_groups: Vec<Vec<PressSource>>,
    axes: AxisTable<Option<(PluginBinding, Arc<AxisConfig>)>>,
}

impl LayerPlugins {
    pub(super) fn button_contribution(
        &self,
        source: PressSource,
        owners: &PluginOwners,
        contributions: &[OutputFrame],
    ) -> Option<ButtonState> {
        let binding = self.buttons[source].as_ref()?;
        if binding.config.is_some() && !owners.local[source] {
            return None;
        }
        contributions
            .get(binding.plugin)?
            .buttons
            .get(&binding.control_id)
            .copied()
    }

    pub(super) fn stick_contribution(
        &self,
        axis: Axis,
        contributions: &[OutputFrame],
    ) -> Option<StickContribution> {
        let (binding, _) = self.axes[axis].as_ref()?;
        contributions
            .get(binding.plugin)?
            .sticks
            .get(&binding.control_id)
            .copied()
    }

    pub(super) fn trigger_contribution(
        &self,
        axis: Axis,
        state: ButtonState,
        contributions: &[OutputFrame],
    ) -> Option<TriggerContribution> {
        let (binding, _) = self.axes[axis].as_ref()?;
        if binding.config.is_some() && !state.pressed && state.value == 0 {
            return None;
        }
        contributions
            .get(binding.plugin)?
            .triggers
            .get(&binding.control_id)
            .copied()
    }
}

impl Mapper {
    pub(crate) fn set_plugin_registry(&mut self, registry: Arc<Registry>) {
        self.output.modes = binding_modes(&registry);
        self.output.registry = registry;
        self.prepare_plugin_bindings();
    }

    pub(crate) fn detach_plugins(&mut self, indices: impl Iterator<Item = usize>) {
        let mut changed = false;
        for index in indices {
            let mode = &mut self.output.modes[index];
            changed |= *mode != BindingMode::Inactive;
            *mode = BindingMode::Inactive;
        }
        if changed {
            self.prepare_plugin_bindings();
        }
    }

    pub(super) fn prepare_plugin_bindings(&mut self) {
        let registry = &self.output.registry;
        for (layer, profile) in self.profiles.iter().enumerate() {
            let entry = |slot: PluginSlot, plugin: usize, key: &ControlId| {
                let config = match self.output.modes[plugin] {
                    BindingMode::Inactive => return None,
                    BindingMode::Shared => None,
                    BindingMode::Local => {
                        Some(Arc::new(profile.binding_config(slot, key, registry)))
                    }
                };
                Some(PluginBinding {
                    plugin,
                    source: slot.key(),
                    config,
                    control_id: key.id.clone(),
                })
            };
            let mut groups = BTreeMap::<_, Vec<_>>::new();
            self.plugin_bindings[layer] = LayerPlugins {
                buttons: PressTable::from_fn(|source| {
                    let Target::Plugin { plugin } = &self.bindings[layer][source].as_ref()?.target
                    else {
                        return None;
                    };
                    let binding = entry(
                        PluginSlot::Button(source),
                        plugin.plugin(registry)?,
                        plugin.key(),
                    )?;
                    groups.entry(plugin).or_default().push(source);
                    Some(binding)
                }),
                button_groups: groups.into_values().collect(),
                axes: AxisTable::from_fn(|axis| {
                    if !self.capabilities.has_axis(axis) {
                        return None;
                    }
                    let (plugin, key, curve) = match profile.axis(axis) {
                        AxisConfig::Stick(config) => {
                            let target = config.plugin.as_ref()?;
                            (
                                target.plugin(registry)?,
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
                                target.plugin(registry)?,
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
        let active = &self.plugin_bindings[self.state.shifts.layer];
        for source in PressSource::all() {
            if active.buttons[source].is_none() {
                self.state.plugin_owners.held_since[source] = None;
                self.state.plugin_owners.local[source] = false;
            }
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
        let registry = &self.output.registry;
        let raw = &self.last_input;
        let bindings = &self.plugin_bindings[self.state.shifts.layer];
        // 停用和纯主题插件只占索引，不构建动态数据或触发其他会话重复收帧。
        let mut raw_state = None;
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
        if raw_state.is_none() {
            return frames;
        }
        self.state.plugin_owners.report += 1;
        self.state.plugin_owners.local = PressTable::default();
        for sources in &bindings.button_groups {
            let mut owner = None;
            for &source in sources {
                let Some(binding) = &bindings.buttons[source] else {
                    continue;
                };
                let (state, held) = self.plugin_button_input(source);
                if binding.config.is_none()
                    && let Some(target) = frames[binding.plugin]
                        .frame
                        .controls
                        .buttons
                        .get_mut(&binding.control_id)
                {
                    merge_button(target, state);
                }
                // 共享按键也要报告最早按住的来源，交接时由运行时复位插件。
                if let Some(since) = self.state.plugin_owners.held_since(source, held)
                    && owner
                        .is_none_or(|(first, previous, _, _)| (since, source) < (first, previous))
                {
                    owner = Some((since, source, state, binding));
                }
            }
            let Some((_, source, state, binding)) = owner else {
                continue;
            };
            let input = &mut frames[binding.plugin];
            input
                .sources
                .insert(binding.control_id.clone(), binding.source.clone());
            if let Some(config) = &binding.config {
                input
                    .frame
                    .binding_config
                    .insert(binding.control_id.clone(), config.clone());
                if let Some(target) = input.frame.controls.buttons.get_mut(&binding.control_id) {
                    *target = state;
                }
                self.state.plugin_owners.local[source] = true;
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
