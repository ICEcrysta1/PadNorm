//! 按控件身份读写的实体输入与传感器快照。

use padnorm_plugin_api::Axis;
use padnorm_plugin_api::AxisInput;
use padnorm_plugin_api::ButtonState;
use padnorm_plugin_api::Control;
use padnorm_plugin_api::InputState;
use padnorm_plugin_api::TouchpadContact;
use padnorm_plugin_api::TouchpadState;

use crate::AxisTable;
use crate::GamepadButton;
use crate::PressSource;
use crate::PressTable;
use crate::TouchpadAction;
use crate::TouchpadId;
use crate::TouchpadSide;
use crate::Touchpads;
use crate::models::InputCapabilities;
use crate::models::TouchpadCapability;

/// 实体控件集合编译期固定，用定长数组承载；None 表示设备不支持该控件。
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RawInput {
    buttons: PressTable<Option<ButtonState>>,
    axes: AxisTable<Option<AxisInput>>,
    pub touchpads: Touchpads<Touchpad>,
    pub gyro: Option<[f32; 3]>,
    pub accel: Option<[f32; 3]>,
}

impl RawInput {
    pub fn capabilities(&self) -> InputCapabilities {
        InputCapabilities::new(
            GamepadButton::ALL
                .into_iter()
                .filter(|&button| self.control(button).is_some()),
            Axis::ALL
                .into_iter()
                .filter(|&axis| self.control(axis).is_some()),
            &TouchpadId::ALL.map(|id| self.touchpads[id].capability),
        )
    }

    #[expect(clippy::disallowed_methods, reason = "这里是统一的实体控件读取入口。")]
    pub fn control<K: InputKey>(&self, key: K) -> Option<K::State> {
        key.read_sample(self)
    }

    #[expect(
        clippy::disallowed_methods,
        reason = "这里是设备适配层写入抽象控件的统一入口。"
    )]
    pub fn set_control<K: InputKey>(&mut self, key: K, state: K::State) {
        key.write_sample(self, state);
    }
}

/// 控件身份决定状态类型，后端和映射器通过 RawInput 的同一个入口读写。
pub trait InputKey {
    type State;
    fn read_sample(self, input: &RawInput) -> Option<Self::State>;
    fn write_sample(self, input: &mut RawInput, state: Self::State);
}

impl InputKey for Axis {
    type State = AxisInput;

    fn read_sample(self, input: &RawInput) -> Option<AxisInput> {
        input.axes[self]
    }

    fn write_sample(self, input: &mut RawInput, state: AxisInput) {
        debug_assert_eq!(self.kind(), state.kind());
        input.axes[self] = Some(state);
    }
}

impl InputKey for GamepadButton {
    type State = ButtonState;

    fn read_sample(self, input: &RawInput) -> Option<ButtonState> {
        if let Some(axis) = self.trigger_axis() {
            input.control(axis).and_then(AxisInput::trigger)
        } else {
            input.buttons[self.into()]
        }
    }

    fn write_sample(self, input: &mut RawInput, state: ButtonState) {
        if let Some(axis) = self.trigger_axis() {
            input.set_control(axis, AxisInput::Trigger(state));
        } else {
            input.buttons[self.into()] = Some(state);
        }
    }
}

/// 插件边界仍使用映射表快照；不支持的控件不出现在表中。
impl From<&RawInput> for InputState {
    fn from(raw: &RawInput) -> Self {
        let mut state = Self {
            touchpads: TouchpadId::ALL.map(|id| {
                let pad = &raw.touchpads[id];
                (pad.capability.fingers > 0).then(|| TouchpadState {
                    fingers: pad.capability.fingers,
                    pressed: pad
                        .capability
                        .press
                        .map(|button| raw.control(button).is_some_and(|v| v.pressed)),
                    contacts: pad.contacts,
                })
            }),
            gyro: raw.gyro,
            accel: raw.accel,
            ..Self::default()
        };
        for source in GamepadButton::ALL {
            if let (Control::Button(button), Some(value)) = (source.control(), raw.control(source))
                && !TouchpadId::ALL
                    .into_iter()
                    .any(|id| raw.touchpads[id].capability.press == Some(source))
            {
                state.buttons.insert(button, value);
            }
        }
        state.axes.extend(
            Axis::ALL
                .into_iter()
                .filter_map(|axis| raw.control(axis).map(|value| (axis, value))),
        );
        state
    }
}

/// 每块物理板按原生手指槽保存触点。全部抬起后保留最后一次有效区域。
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Touchpad {
    pub capability: TouchpadCapability,
    pub contacts: [Option<TouchpadContact>; 2],
    recent: [bool; 2],
}

impl Touchpad {
    pub fn update(&mut self, contacts: [Option<TouchpadContact>; 2]) {
        self.contacts = contacts;
        if self.contacts.iter().any(Option::is_some) {
            self.recent = [false; 2];
            for contact in self.contacts.iter().flatten() {
                self.recent[TouchpadSide::half_at(contact.x).index()] = true;
            }
        }
    }

    pub fn positions(&self) -> [Option<[f32; 2]>; 2] {
        self.contacts
            .map(|slot| slot.map(|contact| [contact.x, contact.y]))
    }
}

impl RawInput {
    fn pressed(&self, pad: TouchpadCapability) -> bool {
        pad.press
            .and_then(|button| self.control(button))
            .is_some_and(|state| state.pressed)
    }

    /// 分区尚无位置历史时，只让相应物理板的原生点击直通。
    pub fn unlocated_press(&self, capabilities: InputCapabilities, split: Touchpads<bool>) -> bool {
        capabilities.touchpads().any(|id| {
            split[id]
                && self.pressed(capabilities.touchpad(id))
                && !self.touchpads[id].recent.contains(&true)
        })
    }

    pub fn press_states(
        &self,
        capabilities: InputCapabilities,
        split: Touchpads<bool>,
    ) -> PressTable<ButtonState> {
        PressTable::from_fn(|source| {
            if !capabilities.supports(source) {
                return ButtonState::default();
            }
            let PressSource::Touchpad(region, action) = source else {
                return self.control(source.output_button()).unwrap_or_default();
            };
            if !region.is_active(split) {
                return ButtonState::default();
            }
            let pad = &self.touchpads[region.pad];
            let click = self.pressed(capabilities.touchpad(region.pad));
            let whole = region.side == TouchpadSide::Whole;
            let pressed = match action {
                TouchpadAction::Touch => {
                    !click
                        && pad.contacts.iter().any(Option::is_some)
                        && (whole || pad.recent[region.side.index()])
                }
                TouchpadAction::Press => click && (whole || pad.recent[region.side.index()]),
            };
            ButtonState {
                pressed,
                value: if pressed { 255 } else { 0 },
            }
        })
    }
}

/// SDL 摇杆与 Xbox 360 报告使用相同的非对称有符号轴范围。
pub fn decode_i16(value: i16) -> f64 {
    f64::from(value) / if value < 0 { 32768.0 } else { 32767.0 }
}
