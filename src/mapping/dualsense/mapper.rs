//! DualSense报告映射：协调本协议按键、扳机和摇杆处理。

use std::time::{Duration, Instant};

use padnorm_plugin_api::{ButtonState, Processor};

use super::{
    Button, Profile, TouchpadConfig,
    buttons::{ButtonOutput, ButtonState as SourceState},
};
use crate::devices::gamepad::sony::dualsense::{
    InputReport,
    buttons::{
        shoulder::{l2, r2},
        system::touchpad_click,
    },
    left_stick, right_stick, touchpad,
};
use crate::mapping::{
    ButtonBehavior, ButtonBinding, Output, SOURCE_COUNT, Sources, Target, axes::TriggerState,
};

struct ButtonEngine {
    bindings: [Option<ButtonBinding>; SOURCE_COUNT],
    identity: bool,
    behaviors: [ButtonBehavior; SOURCE_COUNT],
    sources: SourceState,
    prepared: Option<InputReport>,
    pressed: [bool; SOURCE_COUNT],
    states: [ButtonState; SOURCE_COUNT],
}

impl ButtonEngine {
    fn new(bindings: [ButtonBinding; Button::COUNT], touchpad: &TouchpadConfig) -> Self {
        let bindings = Self::source_bindings(bindings, touchpad);
        let identity = Self::is_identity(&bindings);
        Self {
            bindings,
            identity,
            behaviors: std::array::from_fn(|_| ButtonBehavior::default()),
            sources: SourceState::default(),
            prepared: None,
            pressed: [false; SOURCE_COUNT],
            states: [ButtonState::default(); SOURCE_COUNT],
        }
    }

    fn source_bindings(
        bindings: [ButtonBinding; Button::COUNT],
        touchpad: &TouchpadConfig,
    ) -> [Option<ButtonBinding>; SOURCE_COUNT] {
        let mut regions = touchpad.bindings();
        // “不映射”保留原生按压；只有轻触None不合成按键，其原始触点照常直出。
        for index in [1, 3] {
            regions[index] =
                regions[index].or(Some(ButtonBinding::identity(Button::TouchpadClick)));
        }
        std::array::from_fn(|index| {
            if index < Button::COUNT {
                Some(bindings[index])
            } else {
                regions[index - Button::COUNT]
            }
        })
    }

    fn is_identity(bindings: &[Option<ButtonBinding>; SOURCE_COUNT]) -> bool {
        let defaults = Self::source_bindings(
            Button::ALL.map(ButtonBinding::identity),
            &TouchpadConfig::default(),
        );
        bindings
            .iter()
            .zip(defaults)
            .all(|(binding, default)| match (*binding, default) {
                (Some(binding), Some(default)) => {
                    binding.target == default.target && !binding.turbo && !binding.toggle
                }
                (None, None) => true,
                _ => false,
            })
    }

    /// 新规则释放旧锁存；扳机边沿按新轴配置在最近原始输入上的计算结果建立基线。
    #[cfg(test)]
    fn replace(
        &mut self,
        bindings: [ButtonBinding; Button::COUNT],
        touchpad: &TouchpadConfig,
        trigger_pressed: [bool; 2],
    ) {
        let bindings = Self::source_bindings(bindings, touchpad);
        self.bindings = bindings;
        self.identity = Self::is_identity(&bindings);
        let mut previous = self.pressed;
        previous[Button::L2.index()] = trigger_pressed[0];
        previous[Button::R2.index()] = trigger_pressed[1];
        self.reset(&previous);
    }

    fn prepare(&mut self, input: &InputReport, trigger_pressed: [bool; 2]) -> Sources {
        let mut output = *input;
        self.pressed = self.sources.extract(
            input,
            &mut output,
            trigger_pressed,
            [
                self.bindings[Button::COUNT].is_some(),
                self.bindings[Button::COUNT + 2].is_some(),
            ],
        );
        self.prepared = Some(output);
        Sources {
            bindings: self.bindings,
            down: self.pressed,
        }
    }

    fn reset(&mut self, previous: &[bool; SOURCE_COUNT]) {
        for (behavior, &down) in self.behaviors.iter_mut().zip(previous) {
            behavior.reset(ButtonState {
                pressed: down,
                value: 0,
            });
        }
    }

    fn process_prepared(
        &mut self,
        triggers: [(u8, bool); 2],
        now: Duration,
        consumed: &[bool; SOURCE_COUNT],
    ) {
        let trigger_values = triggers.map(|trigger| trigger.0);
        let pressed = self.pressed;
        if self.identity && !consumed.iter().any(|blocked| *blocked) {
            self.reset(&pressed);
            return;
        }
        self.states = std::array::from_fn(|index| {
            let Some(binding) = self.bindings[index].filter(|_| !consumed[index]) else {
                self.behaviors[index].reset(ButtonState {
                    pressed: pressed[index],
                    value: 0,
                });
                return ButtonState::default();
            };
            let down = pressed[index];
            let source_value = SourceState::value(index, down, trigger_values);
            self.behaviors[index].process(
                ButtonState {
                    pressed: down,
                    value: source_value,
                },
                &binding,
                now,
            )
        });
    }

    fn merge_prepared(
        &self,
        input: &InputReport,
        triggers: [(u8, bool); 2],
        consumed: &[bool; SOURCE_COUNT],
        external: &mut Output,
    ) -> InputReport {
        let mut output = self.prepared.expect("映射前已提取实体输入");
        // 捕获的轻触在其它层没有映射时也继续消费原始触点。
        if !touchpad_click::pressed(input) {
            for (index, contact) in touchpad::contacts(input).into_iter().enumerate() {
                let side = usize::from(contact.x >= 960);
                if contact.active && consumed[Button::COUNT + side * 2] {
                    output.as_bytes_mut()[33 + index * 4] |= 0x80;
                }
            }
        }
        if self.identity && !consumed.iter().any(|blocked| *blocked) {
            ButtonOutput::identity(
                &mut output,
                triggers.map(|state| state.0),
                triggers.map(|state| state.1),
            );
            return output;
        }
        let mut targets = ButtonOutput::default();
        for (index, binding) in self.bindings.iter().copied().enumerate() {
            let Some(binding) = binding else {
                continue;
            };
            if consumed[index] {
                continue;
            }
            let state = self.states[index];
            match binding.target {
                Target::DualSense { dualsense } => {
                    targets.merge(dualsense, state.pressed, state.value)
                }
                Target::Plugin { plugin } => {
                    external.merge(binding.target, state);
                    let result = external.plugin_button(plugin);
                    let source = Button::ALL
                        .get(index)
                        .copied()
                        .unwrap_or(Button::TouchpadClick);
                    targets.merge(
                        source,
                        state.pressed || result.pressed,
                        state.value.max(result.value),
                    );
                }
                target => external.merge(target, state),
            }
        }
        targets.apply(&mut output);
        output
    }
}

#[derive(Default)]
struct State {
    triggers: [TriggerState; 2],
    prepared_triggers: [(u8, bool); 2],
}

impl State {
    fn prepare(&mut self, input: &InputReport, profile: &Profile) {
        let inputs = [
            (l2::value(input), l2::pressed(input)),
            (r2::value(input), r2::pressed(input)),
        ];
        let configs = [&profile.left_trigger, &profile.right_trigger];
        self.prepared_triggers = std::array::from_fn(|index| {
            let (value, pressed) = inputs[index];
            self.triggers[index].process(configs[index], value, pressed)
        });
    }

    fn apply_sticks(
        &self,
        input: &InputReport,
        output: &mut InputReport,
        profile: &Profile,
        external: &Output,
    ) {
        let left = profile.left_stick.apply_u8_with_plugin(
            left_stick::position(input),
            external.stick_contribution(&profile.left_stick),
        );
        let right = profile.right_stick.apply_u8_with_plugin(
            right_stick::position(input),
            external.stick_contribution(&profile.right_stick),
        );
        output.as_bytes_mut()[1..5].copy_from_slice(&[left[0], left[1], right[0], right[1]]);
    }
}

pub(crate) struct Mapper {
    profile: Profile,
    buttons: ButtonEngine,
    source: State,
    started: Instant,
}

impl Mapper {
    pub(crate) fn new(profile: Profile) -> Self {
        Self {
            buttons: ButtonEngine::new(profile.bindings(), &profile.touchpad),
            profile,
            source: State::default(),
            started: Instant::now(),
        }
    }

    pub(in crate::mapping) fn replace(&mut self, profile: Profile) {
        // 触摸板松开触点后仍可能维持按压，最近分区属于实体输入历史。
        let sources = std::mem::take(&mut self.buttons.sources);
        *self = Self::new(profile);
        self.buttons.sources = sources;
    }

    pub(in crate::mapping) fn prepare(&mut self, input: &InputReport) -> Sources {
        self.source.prepare(input, &self.profile);
        self.buttons.prepare(
            input,
            self.source.prepared_triggers.map(|trigger| trigger.1),
        )
    }

    pub(in crate::mapping) fn reset(&mut self, previous: &[bool; SOURCE_COUNT]) {
        self.buttons.reset(previous);
    }

    #[cfg(test)]
    fn apply(&mut self, input: &InputReport) -> InputReport {
        self.prepare(input);
        self.apply_prepared(input, &[false; SOURCE_COUNT], &mut Output::default())
    }

    pub(in crate::mapping) fn apply_prepared(
        &mut self,
        input: &InputReport,
        consumed: &[bool; SOURCE_COUNT],
        external: &mut Output,
    ) -> InputReport {
        self.buttons.process_prepared(
            self.source.prepared_triggers,
            self.started.elapsed(),
            consumed,
        );
        self.merge_prepared(input, consumed, external)
    }

    pub(in crate::mapping) fn merge_prepared(
        &self,
        input: &InputReport,
        consumed: &[bool; SOURCE_COUNT],
        external: &mut Output,
    ) -> InputReport {
        // 插件逻辑输入与实体输出使用同一消费结果，原始快照仍保留实体状态。
        external.triggers = std::array::from_fn(|index| {
            if consumed[[Button::L2, Button::R2][index].index()] {
                (0, false)
            } else {
                self.source.prepared_triggers[index]
            }
        });
        let mut output =
            self.buttons
                .merge_prepared(input, self.source.prepared_triggers, consumed, external);
        let triggers = [
            if consumed[Button::L2.index()] {
                (l2::value(&output), l2::pressed(&output))
            } else {
                external.trigger(
                    &self.profile.left_trigger,
                    (l2::value(&output), l2::pressed(&output)),
                )
            },
            if consumed[Button::R2.index()] {
                (r2::value(&output), r2::pressed(&output))
            } else {
                external.trigger(
                    &self.profile.right_trigger,
                    (r2::value(&output), r2::pressed(&output)),
                )
            },
        ];
        ButtonOutput::identity(
            &mut output,
            triggers.map(|state| state.0),
            triggers.map(|state| state.1),
        );
        self.source
            .apply_sticks(input, &mut output, &self.profile, external);
        output
    }
}

#[cfg(test)]
#[path = "../../../tests/src/mapping/dualsense/mapper_test.rs"]
mod tests;
