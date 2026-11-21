//! 输出合并、插件帧及同一局部配置目标的按键归属。

use std::collections::BTreeMap;

use padnorm_plugin_api::{ButtonState, Stick, TriggerContribution};

use super::{GamepadButton, KeyboardState, Mapper, MouseState, SOURCE_COUNT, Target};
use crate::{
    mapping::{StickConfig, TriggerConfig},
    plugins::{AxisCurve, PluginInit, PluginInput, Registry},
    settings::profile::PluginSlot,
};

/// 跨设备目标的期望输出只由共享映射层归并和持有。
pub(super) struct Output {
    pub(super) registry: std::sync::Arc<crate::plugins::Registry>,
    pub(super) keyboard: KeyboardState,
    pub(super) mouse: MouseState,
    pub(super) plugins: BTreeMap<crate::plugins::ButtonTarget, ButtonState>,
    plugin_sources: [Option<(crate::plugins::ButtonTarget, ButtonState, bool)>; SOURCE_COUNT],
    pub(super) button_owners: BTreeMap<crate::plugins::ButtonTarget, usize>,
    pub(super) contributions: Vec<padnorm_plugin_api::OutputFrame>,
    pub(super) triggers: [(u8, bool); 2],
    pub(super) buttons: [ButtonState; GamepadButton::COUNT],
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
    pub(super) fn prepare(&mut self) {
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

    pub(super) fn record_plugin_button(
        &mut self,
        index: usize,
        target: crate::plugins::ButtonTarget,
        state: ButtonState,
        held: bool,
    ) {
        self.plugin_sources[index] = Some((target, state, held || state.value != 0));
        self.merge(Target::Plugin { plugin: target }, state);
    }

    pub(super) fn plugin_button(
        &self,
        target: crate::plugins::ButtonTarget,
        source: usize,
    ) -> ButtonState {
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

    pub(super) fn stick_contribution(
        &self,
        config: &StickConfig,
    ) -> padnorm_plugin_api::StickContribution {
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

    pub(super) fn trigger_contribution(
        &self,
        index: usize,
        config: &TriggerConfig,
    ) -> Option<TriggerContribution> {
        config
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
                let target = &mut self.buttons[gamepad.index()];
                target.pressed |= state.pressed;
                target.value = target.value.max(state.value);
            }
        }
    }
}

pub(super) struct PluginOwners {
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

    pub(crate) fn take_plugin_reinit(&mut self) -> bool {
        std::mem::take(&mut self.plugin_reinit)
    }

    pub(crate) fn init_configs(&self, registry: &Registry) -> Vec<PluginInit> {
        self.build_plugin_init(registry)
    }

    fn build_plugin_init(&self, registry: &Registry) -> Vec<PluginInit> {
        registry
            .manifests()
            .iter()
            .enumerate()
            .map(|(plugin_index, manifest)| {
                let mut curves = BTreeMap::<String, [Option<AxisCurve>; 4]>::new();
                for (layer_index, layer) in self.profiles.iter().enumerate() {
                    for config in [layer.left_stick(), layer.right_stick()] {
                        let Some(target) = config.plugin else {
                            continue;
                        };
                        if target.plugin(registry) != Some(plugin_index) {
                            continue;
                        }
                        let key = target.key(registry);
                        curves
                            .entry(key.id)
                            .or_insert_with(|| std::array::from_fn(|_| None))[layer_index] =
                            Some(AxisCurve::Stick(StickConfig {
                                plugin: None,
                                ..config.clone()
                            }));
                    }
                    for config in [layer.left_trigger(), layer.right_trigger()] {
                        let Some(target) = config.plugin else {
                            continue;
                        };
                        if target.plugin(registry) != Some(plugin_index) {
                            continue;
                        }
                        let key = target.key(registry);
                        curves
                            .entry(key.id)
                            .or_insert_with(|| std::array::from_fn(|_| None))[layer_index] =
                            Some(AxisCurve::Trigger(TriggerConfig {
                                plugin: None,
                                ..config.clone()
                            }));
                    }
                }
                PluginInit {
                    configuration: registry.configuration(&manifest.guid),
                    curves,
                }
            })
            .collect()
    }

    pub(crate) fn plugin_inputs(&mut self, registry: &Registry) -> Vec<PluginInput> {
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
                PluginInput {
                    frame,
                    layer: self.shifts.layer as u8,
                }
            })
            .collect();
        for (target, state) in &self.output.plugins {
            if let Some(plugin) = target.plugin(registry)
                && !local[plugin]
            {
                frames[plugin]
                    .frame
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
            let frame = &mut frames[plugin].frame;
            frame.binding_config.insert(key.id.clone(), config);
            frame.controls.buttons.insert(key.id, state);
            self.output.button_owners.insert(target, index);
        }

        let sticks = [profile.left_stick(), profile.right_stick()];
        let raw_sticks = [Stick::Left, Stick::Right]
            .map(|source| raw.sticks.get(&source).copied().unwrap_or_default());
        for (index, config) in sticks.into_iter().enumerate() {
            if let Some(target) = config.plugin
                && let Some(plugin) = target.plugin(registry)
            {
                let key = target.key(registry);
                let input = &mut frames[plugin];
                if local[plugin] {
                    input.frame.binding_config.insert(
                        key.id.clone(),
                        profile.binding_config(PluginSlot::Stick(index), &key, registry),
                    );
                }
                input
                    .frame
                    .controls
                    .sticks
                    .insert(key.id, raw_sticks[index]);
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
                let input = &mut frames[plugin];
                if local[plugin] && (pressed || value != 0) {
                    input.frame.binding_config.insert(
                        key.id.clone(),
                        profile.binding_config(PluginSlot::Trigger(index), &key, registry),
                    );
                }
                input.frame.controls.triggers.insert(key.id, state);
            }
        }
        frames
    }
}
