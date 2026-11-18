//! Xbox报告映射：协调本协议按键、扳机和摇杆处理。

use std::time::{Duration, Instant};

use padnorm_plugin_api::{ButtonState, Processor};

use super::{Button, Profile};
use crate::{
    devices::gamepad::xbox::InputReport,
    mapping::{
        ButtonBehavior, ButtonBinding, Output, SOURCE_COUNT, Sources, Target, axes::TriggerState,
    },
};

struct ButtonEngine {
    bindings: [ButtonBinding; Button::COUNT],
    identity: bool,
    behaviors: [ButtonBehavior; Button::COUNT],
    pressed: [bool; Button::COUNT],
    states: [ButtonState; Button::COUNT],
}

impl ButtonEngine {
    fn new(profile: &Profile) -> Self {
        let bindings = Button::ALL.map(|button| profile.buttons[&button]);
        let identity = Button::ALL.iter().zip(&bindings).all(|(button, binding)| {
            binding.target == Target::Xbox { xbox: *button } && !binding.turbo && !binding.toggle
        });
        Self {
            bindings,
            identity,
            behaviors: std::array::from_fn(|_| ButtonBehavior::default()),
            pressed: [false; Button::COUNT],
            states: [ButtonState::default(); Button::COUNT],
        }
    }

    fn prepare(&mut self, input: &InputReport, trigger_pressed: [bool; 2]) -> Sources {
        self.pressed = Button::ALL.map(|button| {
            button
                .trigger_index()
                .map_or_else(|| button.pressed(input), |index| trigger_pressed[index])
        });
        Sources {
            bindings: std::array::from_fn(|index| self.bindings.get(index).copied()),
            down: std::array::from_fn(|index| self.pressed.get(index).copied().unwrap_or(false)),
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
        if self.identity && !consumed.iter().any(|blocked| *blocked) {
            for (behavior, &pressed) in self.behaviors.iter_mut().zip(&self.pressed) {
                behavior.reset(ButtonState { pressed, value: 0 });
            }
            return;
        }
        for button in Button::ALL {
            if consumed[button.index()] {
                self.behaviors[button.index()].reset(ButtonState {
                    pressed: self.pressed[button.index()],
                    value: 0,
                });
                self.states[button.index()] = ButtonState::default();
                continue;
            }
            let down = self.pressed[button.index()];
            let value = button
                .trigger_index()
                .map_or(if down { 255 } else { 0 }, |index| triggers[index].0);
            let binding = self.bindings[button.index()];
            self.states[button.index()] = self.behaviors[button.index()].process(
                ButtonState {
                    pressed: down,
                    value,
                },
                &binding,
                now,
            );
        }
    }

    fn merge_prepared(
        &self,
        input: &InputReport,
        triggers: [(u8, bool); 2],
        consumed: &[bool; SOURCE_COUNT],
        external: &mut Output,
    ) -> InputReport {
        let mut output = *input;
        if self.identity && !consumed.iter().any(|blocked| *blocked) {
            output.left_trigger = triggers[0].0;
            output.right_trigger = triggers[1].0;
            return output;
        }
        // 重建已声明的按键位，保留协议保留位；冲突方向在所有贡献归并后统一处理。
        output.buttons &= 0x0800;
        output.left_trigger = 0;
        output.right_trigger = 0;
        for button in Button::ALL {
            if consumed[button.index()] {
                continue;
            }
            let binding = self.bindings[button.index()];
            let state = self.states[button.index()];
            match binding.target {
                Target::Plugin { plugin } => {
                    let index = button.index();
                    external.record_plugin_button(
                        index,
                        plugin,
                        state,
                        self.behaviors[index].held(&binding),
                    );
                    let result = external.plugin_button(plugin, index);
                    let state = ButtonState {
                        pressed: state.pressed || result.pressed,
                        value: state.value.max(result.value),
                    };
                    if let Some(index) = button.trigger_index() {
                        let value = if index == 0 {
                            &mut output.left_trigger
                        } else {
                            &mut output.right_trigger
                        };
                        *value = (*value).max(state.value);
                    } else if state.pressed {
                        output.buttons |= button.mask();
                    }
                }
                Target::Xbox { xbox } => {
                    if let Some(index) = xbox.trigger_index() {
                        let target = if index == 0 {
                            &mut output.left_trigger
                        } else {
                            &mut output.right_trigger
                        };
                        *target = (*target).max(state.value);
                    } else if state.pressed {
                        output.buttons |= xbox.mask();
                    }
                }
                target => external.merge(target, state),
            }
        }
        // 相反方向采用与DS相同的中立语义。
        for pair in [0x0003, 0x000c] {
            if output.buttons & pair == pair {
                output.buttons &= !pair;
            }
        }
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
        let values = [input.left_trigger, input.right_trigger];
        let configs = [&profile.left_trigger, &profile.right_trigger];
        self.prepared_triggers = std::array::from_fn(|index| {
            self.triggers[index].process(
                configs[index],
                values[index],
                values[index] > Button::TRIGGER_THRESHOLD,
            )
        });
    }

    fn apply_sticks(
        &self,
        input: &InputReport,
        output: &mut InputReport,
        profile: &Profile,
        external: &Output,
    ) {
        output.left_stick = profile.left_stick.apply_i16_with_plugin(
            input.left_stick,
            external.stick_contribution(&profile.left_stick),
        );
        output.right_stick = profile.right_stick.apply_i16_with_plugin(
            input.right_stick,
            external.stick_contribution(&profile.right_stick),
        );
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
            buttons: ButtonEngine::new(&profile),
            profile,
            source: State::default(),
            started: Instant::now(),
        }
    }

    pub(in crate::mapping) fn replace(&mut self, profile: Profile) {
        *self = Self::new(profile);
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
            if consumed[[Button::Lt, Button::Rt][index].index()] {
                (0, false)
            } else {
                self.source.prepared_triggers[index]
            }
        });
        let mut output =
            self.buttons
                .merge_prepared(input, self.source.prepared_triggers, consumed, external);
        if !consumed[Button::Lt.index()] {
            output.left_trigger = external
                .trigger(
                    0,
                    &self.profile.left_trigger,
                    (
                        output.left_trigger,
                        output.left_trigger > Button::TRIGGER_THRESHOLD,
                    ),
                )
                .0;
        }
        if !consumed[Button::Rt.index()] {
            output.right_trigger = external
                .trigger(
                    1,
                    &self.profile.right_trigger,
                    (
                        output.right_trigger,
                        output.right_trigger > Button::TRIGGER_THRESHOLD,
                    ),
                )
                .0;
        }
        self.source
            .apply_sticks(input, &mut output, &self.profile, external);
        output
    }
}

#[cfg(test)]
#[path = "../../../tests/src/mapping/xbox/mapper_test.rs"]
mod tests;
