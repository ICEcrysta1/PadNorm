//! 软件系统按键与跨层按压捕获，不生成键盘、鼠标或手柄事件。

use padnorm_message::Text;
use padnorm_message::ToText;
use serde::Deserialize;
use serde::Serialize;

use crate::mapping::gamepad::ButtonBinding;
use crate::mapping::gamepad::PressSource;
use crate::mapping::gamepad::PressTable;
use crate::mapping::gamepad::Target;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Button {
    Shift0,
    Shift1,
    Shift2,
    Shift3,
}

impl Button {
    pub const ALL: &'static [Self] = &[Self::Shift0, Self::Shift1, Self::Shift2, Self::Shift3];

    pub const fn layer(self) -> usize {
        match self {
            Self::Shift0 => 0,
            Self::Shift1 => 1,
            Self::Shift2 => 2,
            Self::Shift3 => 3,
        }
    }
}

impl ToText for Button {
    fn to_text(&self) -> Text {
        Text::shift(self.layer())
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
pub(in crate::mapping) struct State {
    captures: PressTable<Option<Capture>>,
    pub(in crate::mapping) previous: [PressTable<bool>; Button::ALL.len()],
    order: u64,
    pub(in crate::mapping) layer: usize,
}

impl State {
    fn select_layer(&mut self) {
        self.layer = PressSource::all()
            .filter_map(|source| self.captures[source])
            .filter(|capture| capture.active)
            .max_by_key(|capture| capture.order)
            .map_or(0, |capture| capture.layer);
    }

    pub(in crate::mapping) fn unbind(&mut self, origin: usize, source: PressSource) {
        if self.captures[source].is_some_and(|held| held.origin == origin) {
            self.captures[source] = None;
            self.select_layer();
        }
    }

    pub(in crate::mapping) fn update(
        &mut self,
        down: &[PressTable<bool>; Button::ALL.len()],
        bindings: &[PressTable<Option<ButtonBinding>>; Button::ALL.len()],
    ) -> PressTable<bool> {
        let mut consumed = PressTable::default();
        for source in PressSource::all() {
            let capture = &mut self.captures[source];
            if let Some(held) = capture {
                // SDL 重映射移除来源后，切换模式也不会再收到解除按压。
                if bindings[held.origin][source].is_none() {
                    *capture = None;
                    continue;
                }
                let pressed = down[held.origin][source];
                let rising = pressed && !self.previous[held.origin][source];
                consumed[source] = true;
                if held.toggle && held.active && rising {
                    // 解除切换的这次按压仍属于系统键，保持消费直到松开。
                    held.active = false;
                }
                if !pressed && (!held.toggle || !held.active) {
                    *capture = None;
                }
            }
        }
        // 一份报告只解释进入时所在层，避免同次按压在新层再次触发。
        for source in PressSource::all() {
            let binding = &bindings[self.layer][source];
            if consumed[source] || !down[self.layer][source] || self.previous[self.layer][source] {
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
        self.select_layer();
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
        self.previous = *down;
        consumed
    }
}
