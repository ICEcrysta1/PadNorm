//! 按控件身份读写的实体输入与传感器快照。

use padnorm_plugin_api::ButtonState;
use padnorm_plugin_api::Control;
use padnorm_plugin_api::InputState;

use crate::mapping::gamepad::Axis;
use crate::mapping::gamepad::AxisInput;
use crate::mapping::gamepad::GamepadButton;
use crate::mapping::gamepad::PressTable;
use crate::mapping::gamepad::controls::axes::AxisTable;
#[cfg(padnorm_desktop)]
use crate::mapping::gamepad::device::models::InputCapabilities;

/// 实体控件集合编译期固定，用定长数组承载；None 表示设备不支持该控件。
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct RawInput {
    buttons: PressTable<Option<ButtonState>>,
    axes: AxisTable<Option<AxisInput>>,
}

impl RawInput {
    #[cfg(padnorm_desktop)]
    pub(in crate::mapping::gamepad) fn capabilities(&self, touchpad: bool) -> InputCapabilities {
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
    pub(in crate::mapping::gamepad) fn control<K: InputKey>(&self, key: K) -> Option<K::State> {
        key.read_sample(self)
    }

    #[expect(
        clippy::disallowed_methods,
        reason = "这里是设备适配层写入抽象控件的统一入口。"
    )]
    pub(in crate::mapping::gamepad) fn set_control<K: InputKey>(
        &mut self,
        key: K,
        state: K::State,
    ) {
        key.write_sample(self, state);
    }
}

/// 控件身份决定状态类型，后端和映射器通过 RawInput 的同一个入口读写。
pub(in crate::mapping::gamepad) trait InputKey {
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
impl From<RawInput> for InputState {
    fn from(raw: RawInput) -> Self {
        let mut state = Self::default();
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

/// 实体输入与触摸分区只在读入时生成一次，插件共享同一份原始控件快照。
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Input {
    pub(crate) raw: RawInput,
    /// [左半, 右半]，各保留按设备触点索引排序后的第一个当前触点。
    pub(crate) touchpad: [Option<[f32; 2]>; 2],
}

#[cfg(any(padnorm_desktop, test))]
impl Input {
    pub(in crate::mapping::gamepad) fn record_touch(&mut self, position: [f32; 2]) {
        let half = usize::from(position[0] >= 0.5);
        self.touchpad[half].get_or_insert(position);
    }
}

#[cfg(any(padnorm_desktop, test))]
#[derive(Clone, Copy, Default)]
pub(crate) struct Sample {
    pub input: Input,
    pub contacts: [Option<[f32; 2]>; 2],
    pub gyro: [f32; 3],
    pub accel: [f32; 3],
}
