//! 输出合并、插件帧及同一局部配置目标的按键归属。

use std::collections::BTreeMap;

use padnorm_plugin_api::BindingConfig;
use padnorm_plugin_api::ButtonState;
use padnorm_plugin_api::ControlId;
use padnorm_plugin_api::OutputFrame;
use padnorm_plugin_api::TriggerContribution;

use super::KeyboardState;
use super::Mapper;
use super::MouseState;
use super::Target;
use super::{Axis, AxisConfig, AxisInput, AxisTable};
use super::{PressSource, PressTable};
use crate::mapping::StickConfig;
use crate::mapping::TriggerConfig;
use crate::plugins::PluginInput;
use crate::plugins::Registry;
use crate::settings::profile::PluginSlot;

/// 跨设备目标的期望输出只由共享映射层归并和持有。
pub(super) struct Output {
    pub(super) registry: std::sync::Arc<crate::plugins::Registry>,
    /// 各插件是否声明局部配置，随注册表快照缓存，不在逐帧路径重扫。
    local: Vec<bool>,
    pub(super) keyboard: KeyboardState,
    pub(super) mouse: MouseState,
    pub(super) plugins: BTreeMap<crate::plugins::ButtonTarget, ButtonState>,
    plugin_sources: PressTable<Option<(crate::plugins::ButtonTarget, ButtonState, bool)>>,
    pub(super) button_owners: BTreeMap<crate::plugins::ButtonTarget, PressSource>,
    pub(super) triggers: AxisTable<ButtonState>,
    pub(super) buttons: PressTable<ButtonState>,
}

fn local_flags(registry: &Registry) -> Vec<bool> {
    registry
        .manifests()
        .iter()
        .map(|manifest| registry.local_fields(&manifest.guid).next().is_some())
        .collect()
}

impl Default for Output {
    fn default() -> Self {
        let registry = crate::plugins::registry().expect("配置加载前已读取插件注册表");
        Self {
            local: local_flags(&registry),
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
}

impl Output {
    pub(super) fn prepare(&mut self) {
        self.keyboard = KeyboardState::default();
        self.mouse = MouseState::default();
        self.plugins.clear();
        self.plugin_sources = PressTable::default();
        self.triggers = AxisTable::default();
        self.buttons = PressTable::default();
    }

    fn local_config(&self, plugin: usize) -> bool {
        self.local[plugin]
    }

    pub(super) fn record_plugin_button(
        &mut self,
        source: PressSource,
        target: crate::plugins::ButtonTarget,
        state: ButtonState,
        held: bool,
    ) {
        self.plugin_sources[source] = Some((target, state, held || state.value != 0));
        self.merge(Target::Plugin { plugin: target }, state);
    }

    pub(super) fn plugin_button(
        &self,
        target: crate::plugins::ButtonTarget,
        source: PressSource,
        contributions: &[OutputFrame],
    ) -> ButtonState {
        // 查表只需要声明 id 的借用，不克隆整份控件身份。
        let Some((plugin, control)) = target.location(&self.registry) else {
            return ButtonState::default();
        };
        if self.local_config(plugin) && self.button_owners.get(&target) != Some(&source) {
            return ButtonState::default();
        }
        let id = &self.registry.manifests()[plugin].buttons[control].id;
        contributions
            .get(plugin)
            .and_then(|output| output.buttons.get(id))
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
            .and_then(|target| {
                let (plugin, control) = target.location(&self.registry)?;
                let id = &self.registry.manifests()[plugin].sticks[control].id;
                contributions.get(plugin)?.sticks.get(id).copied()
            })
            .unwrap_or_default()
    }

    pub(super) fn trigger_contribution(
        &self,
        axis: Axis,
        config: &TriggerConfig,
        contributions: &[OutputFrame],
    ) -> Option<TriggerContribution> {
        config.plugin.and_then(|target| {
            let (plugin, control) = target.location(&self.registry)?;
            if self.local_config(plugin) {
                let ButtonState { value, pressed } = self.triggers[axis];
                if !pressed && value == 0 {
                    return None;
                }
            }
            let id = &self.registry.manifests()[plugin].triggers[control].id;
            contributions.get(plugin)?.triggers.get(id).copied()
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
/// 替换时解析一次，逐帧只克隆进输入包。
pub(super) struct PluginBinding {
    plugin: usize,
    key: ControlId,
    source: String,
    curve: Option<AxisConfig>,
    config: Option<BindingConfig>,
}

#[derive(Default)]
pub(super) struct LayerPlugins {
    buttons: PressTable<Option<PluginBinding>>,
    axes: AxisTable<Option<PluginBinding>>,
}

impl Mapper {
    pub(crate) fn set_plugin_registry(
        &mut self,
        registry: std::sync::Arc<crate::plugins::Registry>,
    ) {
        self.output.local = local_flags(&registry);
        self.output.registry = registry;
        self.prepare_plugin_bindings();
    }

    pub(super) fn prepare_plugin_bindings(&mut self) {
        let registry = self.output.registry.clone();
        for layer in 0..4 {
            let profile = &self.profiles[layer];
            let local = &self.output.local;
            let entry =
                |slot: PluginSlot, plugin: usize, key: ControlId, curve: Option<AxisConfig>| {
                    PluginBinding {
                        plugin,
                        source: slot.key(),
                        config: local[plugin]
                            .then(|| profile.binding_config(slot, &key, &registry)),
                        key,
                        curve,
                    }
                };
            self.plugin_bindings[layer] = LayerPlugins {
                buttons: PressTable::from_fn(|source| {
                    if self
                        .capabilities
                        .is_some_and(|capabilities| !capabilities.supports(source))
                    {
                        return None;
                    }
                    let Target::Plugin { plugin } = self.bindings[layer][source]?.target else {
                        return None;
                    };
                    let index_plugin = plugin.plugin(&registry)?;
                    Some(entry(
                        PluginSlot::Button(source),
                        index_plugin,
                        plugin.key(&registry),
                        None,
                    ))
                }),
                axes: AxisTable::from_fn(|axis| {
                    if self
                        .capabilities
                        .is_some_and(|capabilities| !capabilities.has_axis(axis))
                    {
                        return None;
                    }
                    let (plugin, key, curve) = match profile.axis(axis) {
                        AxisConfig::Stick(config) => {
                            let target = config.plugin?;
                            (
                                target.plugin(&registry)?,
                                target.key(&registry),
                                AxisConfig::Stick(StickConfig {
                                    plugin: None,
                                    ..config.clone()
                                }),
                            )
                        }
                        AxisConfig::Trigger(config) => {
                            let target = config.plugin?;
                            (
                                target.plugin(&registry)?,
                                target.key(&registry),
                                AxisConfig::Trigger(TriggerConfig {
                                    plugin: None,
                                    ..config.clone()
                                }),
                            )
                        }
                    };
                    Some(entry(PluginSlot::Axis(axis), plugin, key, Some(curve)))
                }),
            };
        }
    }

    pub(crate) fn take_invalidated_plugins(&mut self) -> std::collections::BTreeSet<usize> {
        std::mem::take(&mut self.invalidated_plugins)
    }

    pub(super) fn invalidate_layer_plugins(&mut self, layers: &[usize]) {
        let registry = self.output.registry.clone();
        for &index in layers {
            let layer = &self.profiles[index];
            for source in PressSource::all() {
                let Some(binding) = self.bindings[index][source] else {
                    continue;
                };
                let Target::Plugin { plugin } = binding.target else {
                    continue;
                };
                if let Some(plugin) = plugin.plugin(&registry) {
                    self.invalidated_plugins.insert(plugin);
                }
            }
            for (_, axis) in layer.axes() {
                let plugin = match axis {
                    AxisConfig::Stick(config) => {
                        config.plugin.and_then(|target| target.plugin(&registry))
                    }
                    AxisConfig::Trigger(config) => {
                        config.plugin.and_then(|target| target.plugin(&registry))
                    }
                };
                if let Some(plugin) = plugin {
                    self.invalidated_plugins.insert(plugin);
                }
            }
        }
    }

    pub(crate) fn plugin_inputs(&mut self) -> Vec<PluginInput> {
        use padnorm_plugin_api::InputFrame;
        let registry = self.output.registry.clone();
        let raw = self
            .last_input
            .as_ref()
            .expect("插件输入前已收到实体状态")
            .raw;
        let bindings = &self.plugin_bindings[self.shifts.layer];
        // 停用插件不构建输入包，后续写入也一律跳过，占位帧恒为默认值，
        // 不以其动态数据击穿逐帧比较门控；原始快照只在确有启用插件时转换一次。
        let mut raw_state = None;
        let mut active = Vec::with_capacity(registry.manifests().len());
        let mut frames: Vec<_> = registry
            .manifests()
            .iter()
            .map(|manifest| {
                #[cfg(windows)]
                let enabled = registry.enabled(&manifest.guid);
                #[cfg(not(windows))]
                let enabled = true;
                active.push(enabled);
                if !enabled {
                    return PluginInput::default();
                }
                let raw_state =
                    raw_state.get_or_insert_with(|| padnorm_plugin_api::InputState::from(raw));
                let mut frame = InputFrame {
                    raw: raw_state.clone(),
                    ..InputFrame::default()
                };
                frame.controls.buttons.extend(
                    manifest
                        .buttons
                        .iter()
                        .map(|item| (item.id.clone(), ButtonState::default())),
                );
                PluginInput {
                    frame,
                    ..PluginInput::default()
                }
            })
            .collect();
        for (target, state) in &self.output.plugins {
            if let Some((plugin, control)) = target.location(&registry)
                && active[plugin]
                && !self.output.local[plugin]
            {
                let id = registry.manifests()[plugin].buttons[control].id.clone();
                frames[plugin].frame.controls.buttons.insert(id, *state);
            }
        }
        self.plugin_owners.report += 1;
        let mut button_owners = BTreeMap::new();
        for source in PressSource::all() {
            let state = self.output.plugin_sources[source];
            let held = self
                .plugin_owners
                .held_since(source, state.is_some_and(|(_, _, held)| held));
            if let (Some((target, state, _)), Some(since)) = (state, held)
                && bindings.buttons[source].is_some()
            {
                let candidate = (since, source, state);
                let owner = button_owners.entry(target).or_insert(candidate);
                if (since, source) < (owner.0, owner.1) {
                    *owner = candidate;
                }
            }
        }
        self.output.button_owners.clear();
        for (target, (_, source, state)) in button_owners {
            let binding = bindings.buttons[source].as_ref().expect("已解析插件控件");
            if !active[binding.plugin] {
                continue;
            }
            let input = &mut frames[binding.plugin];
            input
                .sources
                .insert(binding.key.id.clone(), binding.source.clone());
            if let Some(config) = &binding.config {
                input
                    .frame
                    .binding_config
                    .insert(binding.key.id.clone(), config.clone());
                input
                    .frame
                    .controls
                    .buttons
                    .insert(binding.key.id.clone(), state);
                self.output.button_owners.insert(target, source);
            }
        }

        for axis in Axis::ALL {
            let Some(binding) = &bindings.axes[axis] else {
                continue;
            };
            if !active[binding.plugin] {
                continue;
            }
            let input = &mut frames[binding.plugin];
            let id = &binding.key.id;
            input.sources.insert(id.clone(), binding.source.clone());
            let use_config = if axis.kind() == super::super::AxisKind::Trigger {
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
            input
                .curves
                .insert(id.clone(), binding.curve.clone().expect("轴绑定携带曲线"));
        }
        frames
    }
}
