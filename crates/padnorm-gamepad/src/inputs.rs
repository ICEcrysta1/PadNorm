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
use crate::TouchpadSide;
use crate::models::InputCapabilities;

/// 实体控件集合编译期固定，用定长数组承载；None 表示设备不支持该控件。
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RawInput {
    buttons: PressTable<Option<ButtonState>>,
    axes: AxisTable<Option<AxisInput>>,
    pub touchpad: Touchpad,
    pub gyro: Option<[f32; 3]>,
    pub accel: Option<[f32; 3]>,
}

impl RawInput {
    pub fn capabilities(&self, touchpad: bool) -> InputCapabilities {
        InputCapabilities::new(
            GamepadButton::ALL
                .into_iter()
                .filter(|&button| self.control(button).is_some()),
            Axis::ALL
                .into_iter()
                .filter(|&axis| self.control(axis).is_some()),
            touchpad,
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
            touchpad: raw.touchpad.current,
            gyro: raw.gyro,
            accel: raw.accel,
            ..Self::default()
        };
        for button in GamepadButton::ALL {
            if let (Control::Button(button), Some(value)) = (button.control(), raw.control(button))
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

/// 按实体连接保留触点位置，按压时即使已抬指也能定位最近一次触摸。
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Touchpad {
    /// 虚拟手柄沿用第一块触摸板的原生槽位，同一半区可以有两个触点。
    pub slots: [Option<[f32; 2]>; 2],
    current: Option<TouchpadState>,
    recent: [bool; 2],
}

impl Touchpad {
    /// 从同一份按触摸板、手指索引排序的采样生成原生槽位和分区视图。
    pub fn update(&mut self, contacts: impl IntoIterator<Item = ((i32, i32), TouchpadContact)>) {
        self.slots = [None; 2];
        self.current = None;
        for ((pad, finger), contact) in contacts {
            if pad == 0
                && let Some(slot) = self.slots.get_mut(finger as usize)
            {
                *slot = Some([contact.x, contact.y]);
            }
            let current = self.current.get_or_insert(TouchpadState {
                whole: contact,
                left: None,
                right: None,
            });
            if TouchpadSide::half_at(contact.x) == TouchpadSide::Left {
                current.left.get_or_insert(contact);
            } else {
                current.right.get_or_insert(contact);
            }
        }
        if self.current.is_some() {
            self.recent = self.touched();
        }
    }

    fn touched(&self) -> [bool; 2] {
        self.current
            .map_or([false; 2], |pad| [pad.left.is_some(), pad.right.is_some()])
    }
}

impl RawInput {
    /// 同一份采样可供分区和整板映射使用，读取不会推进触点状态。
    pub fn press_states(
        &self,
        capabilities: InputCapabilities,
        split: bool,
    ) -> PressTable<ButtonState> {
        let click = self
            .control(GamepadButton::Touchpad)
            .unwrap_or_default()
            .pressed;
        let touched = self.touchpad.touched();
        let pressed = self.touchpad.recent;
        PressTable::from_fn(|source| {
            if !capabilities.supports(source) {
                return ButtonState::default();
            }
            let pressed = match source {
                PressSource::Button(GamepadButton::Touchpad) if capabilities.has_touchpad() => {
                    split && click && !pressed.contains(&true)
                }
                PressSource::Button(button) => {
                    return self.control(button).unwrap_or_default();
                }
                PressSource::Touchpad(TouchpadSide::Whole, TouchpadAction::Touch) => {
                    !split && !click && touched.contains(&true)
                }
                PressSource::Touchpad(TouchpadSide::Whole, TouchpadAction::Press) => {
                    !split && click
                }
                PressSource::Touchpad(side, TouchpadAction::Touch) => {
                    split && !click && touched[side.index()]
                }
                PressSource::Touchpad(side, TouchpadAction::Press) => {
                    split && click && pressed[side.index()]
                }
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
