//! 软件系统按键与跨层按压捕获，不生成键盘、鼠标或手柄事件。

use serde::{Deserialize, Serialize};

use super::gamepad::{ButtonBinding, SOURCE_COUNT, Sources, Target};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Button {
    Shift0,
    Shift1,
    Shift2,
    Shift3,
}

impl Button {
    pub(crate) const ALL: &'static [Self] =
        &[Self::Shift0, Self::Shift1, Self::Shift2, Self::Shift3];

    pub(crate) const fn layer(self) -> usize {
        match self {
            Self::Shift0 => 0,
            Self::Shift1 => 1,
            Self::Shift2 => 2,
            Self::Shift3 => 3,
        }
    }
}

impl std::fmt::Display for Button {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "Shift{}", self.layer())
    }
}

#[derive(Clone, Copy)]
struct Capture {
    origin: usize,
    layer: usize,
    toggle: bool,
    pass_through: bool,
    active: bool,
    order: u64,
}

#[derive(Default)]
pub(super) struct State {
    captures: [Option<Capture>; SOURCE_COUNT],
    pub(super) previous: [[bool; SOURCE_COUNT]; 4],
    order: u64,
    pub(super) layer: usize,
}

impl State {
    pub(super) fn update(&mut self, sources: &[Sources; 4]) -> [bool; SOURCE_COUNT] {
        let mut consumed = [false; SOURCE_COUNT];
        for (index, capture) in self.captures.iter_mut().enumerate() {
            if let Some(held) = capture {
                let down = sources[held.origin].down[index];
                let rising = down && !self.previous[held.origin][index];
                consumed[index] = true;
                if held.toggle && held.active && rising {
                    // 解除切换的这次按压仍属于系统键，保持消费直到松开。
                    held.active = false;
                }
                if !down && (!held.toggle || !held.active) {
                    *capture = None;
                }
            }
        }
        // 一份报告只解释进入时所在层，避免同次按压在新层再次触发。
        for (index, binding) in sources[self.layer].bindings.iter().enumerate() {
            if consumed[index]
                || !sources[self.layer].down[index]
                || self.previous[self.layer][index]
            {
                continue;
            }
            let Some(ButtonBinding {
                target: Target::System { system },
                toggle,
                pass_through_shift,
                ..
            }) = binding
            else {
                continue;
            };
            self.order += 1;
            self.captures[index] = Some(Capture {
                origin: self.layer,
                layer: system.layer(),
                toggle: *toggle,
                pass_through: *pass_through_shift,
                active: true,
                order: self.order,
            });
            consumed[index] = true;
        }
        self.layer = self
            .captures
            .iter()
            .flatten()
            .filter(|capture| capture.active)
            .max_by_key(|capture| capture.order)
            .map_or(0, |capture| capture.layer);
        for (index, capture) in self.captures.iter().enumerate() {
            if let Some(capture) = capture
                && capture.active
                && capture.pass_through
                && capture.layer == self.layer
            {
                consumed[index] = false;
            }
        }
        self.previous = std::array::from_fn(|layer| sources[layer].down);
        consumed
    }
}
