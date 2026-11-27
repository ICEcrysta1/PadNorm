//! 软件系统按键与跨层按压捕获，不生成键盘、鼠标或手柄事件。

use serde::Deserialize;
use serde::Serialize;

use super::gamepad::ButtonBinding;
use super::gamepad::Sources;
use super::gamepad::Target;
use super::gamepad::{PressSource, PressTable};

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
    captures: PressTable<Option<Capture>>,
    pub(super) previous: [PressTable<bool>; 4],
    order: u64,
    pub(super) layer: usize,
}

impl State {
    fn captures_for_layer(&self) -> impl Iterator<Item = Capture> + '_ {
        PressSource::all().filter_map(|source| self.captures[source])
    }

    pub(super) fn update(&mut self, sources: &[Sources; 4]) -> PressTable<bool> {
        let mut consumed = PressTable::default();
        for source in PressSource::all() {
            let capture = &mut self.captures[source];
            if let Some(held) = capture {
                let down = sources[held.origin].down[source];
                let rising = down && !self.previous[held.origin][source];
                consumed[source] = true;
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
        for source in PressSource::all() {
            let binding = &sources[self.layer].bindings[source];
            if consumed[source]
                || !sources[self.layer].down[source]
                || self.previous[self.layer][source]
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
            self.captures[source] = Some(Capture {
                origin: self.layer,
                layer: system.layer(),
                toggle: *toggle,
                pass_through: *pass_through_shift,
                active: true,
                order: self.order,
            });
            consumed[source] = true;
        }
        self.layer = self
            .captures_for_layer()
            .filter(|capture| capture.active)
            .max_by_key(|capture| capture.order)
            .map_or(0, |capture| capture.layer);
        for source in PressSource::all() {
            let capture = self.captures[source];
            if let Some(capture) = capture
                && capture.active
                && capture.pass_through
                && capture.layer == self.layer
            {
                consumed[source] = false;
            }
        }
        self.previous = std::array::from_fn(|layer| sources[layer].down);
        consumed
    }
}
