//! DualSense 按键状态提取、原始位写入与同型号输出合并。

use serde::{Deserialize, Serialize};

use crate::devices::gamepad::sony::{
    dualsense::{InputReport, buttons, left_stick, right_stick},
    dualsense_edge::buttons::edge,
};

use super::touchpad::TouchpadState;
use crate::mapping::SOURCE_COUNT;

/// DualSense系列USB报告的23个按键位；标准型号只声明前19个。
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[repr(usize)]
pub(crate) enum Button {
    Cross,
    Circle,
    Square,
    Triangle,
    DpadUp,
    DpadRight,
    DpadDown,
    DpadLeft,
    L1,
    R1,
    L2,
    R2,
    L3,
    R3,
    Create,
    Options,
    Ps,
    Microphone,
    TouchpadClick,
    LeftFn,
    RightFn,
    LeftBack,
    RightBack,
}

impl Button {
    pub(crate) fn control(self) -> padnorm_plugin_api::Control {
        use padnorm_plugin_api::{Button as Abstract, Control, Trigger};
        Control::Button(match self {
            Self::Cross => Abstract::South,
            Self::Circle => Abstract::East,
            Self::Square => Abstract::West,
            Self::Triangle => Abstract::North,
            Self::DpadUp => Abstract::DpadUp,
            Self::DpadRight => Abstract::DpadRight,
            Self::DpadDown => Abstract::DpadDown,
            Self::DpadLeft => Abstract::DpadLeft,
            Self::L1 => Abstract::LeftShoulder,
            Self::R1 => Abstract::RightShoulder,
            Self::L2 => return Control::Trigger(Trigger::Left),
            Self::R2 => return Control::Trigger(Trigger::Right),
            Self::L3 => Abstract::LeftStick,
            Self::R3 => Abstract::RightStick,
            Self::Create => Abstract::Select,
            Self::Options => Abstract::Start,
            Self::Ps => Abstract::Home,
            Self::Microphone => Abstract::Microphone,
            Self::TouchpadClick => Abstract::TouchpadClick,
            Self::LeftFn => Abstract::LeftFunction,
            Self::RightFn => Abstract::RightFunction,
            Self::LeftBack => Abstract::LeftPaddle,
            Self::RightBack => Abstract::RightPaddle,
        })
    }

    pub(crate) const COUNT: usize = 23;
    pub(crate) const ALL: [Self; Self::COUNT] = [
        Self::Cross,
        Self::Circle,
        Self::Square,
        Self::Triangle,
        Self::DpadUp,
        Self::DpadRight,
        Self::DpadDown,
        Self::DpadLeft,
        Self::L1,
        Self::R1,
        Self::L2,
        Self::R2,
        Self::L3,
        Self::R3,
        Self::Create,
        Self::Options,
        Self::Ps,
        Self::Microphone,
        Self::TouchpadClick,
        Self::LeftFn,
        Self::RightFn,
        Self::LeftBack,
        Self::RightBack,
    ];

    pub(crate) const fn index(self) -> usize {
        self as usize
    }

    pub(super) fn pressed(self, report: &InputReport) -> bool {
        match self {
            Self::Cross => buttons::face::cross::pressed(report),
            Self::Circle => buttons::face::circle::pressed(report),
            Self::Square => buttons::face::square::pressed(report),
            Self::Triangle => buttons::face::triangle::pressed(report),
            Self::DpadUp => buttons::dpad::up::pressed(report),
            Self::DpadRight => buttons::dpad::right::pressed(report),
            Self::DpadDown => buttons::dpad::down::pressed(report),
            Self::DpadLeft => buttons::dpad::left::pressed(report),
            Self::L1 => buttons::shoulder::l1::pressed(report),
            Self::R1 => buttons::shoulder::r1::pressed(report),
            Self::L2 => buttons::shoulder::l2::pressed(report),
            Self::R2 => buttons::shoulder::r2::pressed(report),
            Self::L3 => buttons::stick::l3::pressed(report),
            Self::R3 => buttons::stick::r3::pressed(report),
            Self::Create => buttons::system::create::pressed(report),
            Self::Options => buttons::system::options::pressed(report),
            Self::Ps => buttons::system::ps::pressed(report),
            Self::Microphone => buttons::system::microphone::pressed(report),
            Self::TouchpadClick => buttons::system::touchpad_click::pressed(report),
            Self::LeftFn => edge::left_fn::pressed(report),
            Self::RightFn => edge::right_fn::pressed(report),
            Self::LeftBack => edge::left_back::pressed(report),
            Self::RightBack => edge::right_back::pressed(report),
        }
    }

    fn set(self, report: &mut InputReport, pressed: bool) {
        match self {
            Self::Cross => buttons::face::cross::set(report, pressed),
            Self::Circle => buttons::face::circle::set(report, pressed),
            Self::Square => buttons::face::square::set(report, pressed),
            Self::Triangle => buttons::face::triangle::set(report, pressed),
            // hat 必须组合四个方向后一次写入。
            Self::DpadUp | Self::DpadRight | Self::DpadDown | Self::DpadLeft => {}
            Self::L1 => buttons::shoulder::l1::set(report, pressed),
            Self::R1 => buttons::shoulder::r1::set(report, pressed),
            Self::L2 => buttons::shoulder::l2::set(report, pressed),
            Self::R2 => buttons::shoulder::r2::set(report, pressed),
            Self::L3 => buttons::stick::l3::set(report, pressed),
            Self::R3 => buttons::stick::r3::set(report, pressed),
            Self::Create => buttons::system::create::set(report, pressed),
            Self::Options => buttons::system::options::set(report, pressed),
            Self::Ps => buttons::system::ps::set(report, pressed),
            Self::Microphone => buttons::system::microphone::set(report, pressed),
            Self::TouchpadClick => buttons::system::touchpad_click::set(report, pressed),
            Self::LeftFn => edge::left_fn::set(report, pressed),
            Self::RightFn => edge::right_fn::set(report, pressed),
            Self::LeftBack => edge::left_back::set(report, pressed),
            Self::RightBack => edge::right_back::set(report, pressed),
        }
    }

    fn trigger_index(self) -> Option<usize> {
        match self {
            Self::L2 => Some(0),
            Self::R2 => Some(1),
            _ => None,
        }
    }
}

impl crate::plugins::InputAdapter for InputReport {
    fn plugin_input(&self, device_id: &str) -> std::io::Result<padnorm_plugin_api::InputState> {
        use padnorm_plugin_api::{ButtonState as State, Control, InputState, Stick, StickInput};

        use crate::{
            devices::gamepad::BackendDefinition,
            mapping::{GamepadButton, axes::decode_stick},
        };

        let device = crate::plugins::device(device_id)?;
        if !matches!(device.backend, BackendDefinition::DualSense(_)) {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                i18n!(err_mapping_dualsense_protocol),
            ));
        }
        let mut input = InputState::default();
        let triggers = [
            buttons::shoulder::l2::value(self),
            buttons::shoulder::r2::value(self),
        ];
        for source in device.buttons {
            let GamepadButton::DualSense(button) = source else {
                unreachable!("DualSense 型号只声明本协议按键");
            };
            let pressed = button.pressed(self);
            let state = State {
                pressed,
                value: ButtonState::value(button.index(), pressed, triggers),
            };
            match button.control() {
                Control::Button(id) => {
                    input.buttons.insert(id, state);
                }
                Control::Trigger(id) => {
                    input.triggers.insert(id, state);
                }
                Control::Stick(_) => unreachable!("物理按键不能声明为摇杆"),
            }
        }
        for (id, position) in [
            (Stick::Left, left_stick::position(self)),
            (Stick::Right, right_stick::position(self)),
        ] {
            let [x, y] = position.map(decode_stick);
            input.sticks.insert(id, StickInput { position: [x, -y] });
        }
        Ok(input)
    }
}

#[derive(Default)]
pub(super) struct ButtonState {
    touchpad: TouchpadState,
}

impl ButtonState {
    pub(super) fn extract(
        &mut self,
        input: &InputReport,
        output: &mut InputReport,
        trigger_pressed: [bool; 2],
        touch_mapped: [bool; 2],
    ) -> [bool; SOURCE_COUNT] {
        let mut pressed = [false; SOURCE_COUNT];
        for button in Button::ALL {
            pressed[button.index()] = button.pressed(input);
        }
        pressed[Button::L2.index()] = trigger_pressed[0];
        pressed[Button::R2.index()] = trigger_pressed[1];
        let (regions, fallback) = self.touchpad.process(input, output, touch_mapped);
        pressed[Button::COUNT..].copy_from_slice(&regions);
        // 正常按压由左右分区作为源；完全没有定位信息时保留原始普通按压。
        pressed[Button::TouchpadClick.index()] = fallback;
        pressed
    }

    pub(super) fn value(index: usize, down: bool, trigger_values: [u8; 2]) -> u8 {
        Button::ALL
            .get(index)
            .and_then(|source| source.trigger_index())
            .map_or(if down { 255 } else { 0 }, |index| trigger_values[index])
    }
}

#[derive(Default)]
pub(super) struct ButtonOutput {
    targets: [bool; Button::COUNT],
    trigger_values: [u8; 2],
}

impl ButtonOutput {
    pub(super) fn merge(&mut self, target: Button, pressed: bool, value: u8) {
        self.targets[target.index()] |= pressed;
        if let Some(index) = target.trigger_index() {
            self.trigger_values[index] = self.trigger_values[index].max(value);
        }
    }

    pub(super) fn apply(&self, output: &mut InputReport) {
        for target in Button::ALL {
            target.set(output, self.targets[target.index()]);
        }
        buttons::dpad::set(
            output,
            [
                Button::DpadUp,
                Button::DpadRight,
                Button::DpadDown,
                Button::DpadLeft,
            ]
            .map(|button| self.targets[button.index()]),
        );
        buttons::shoulder::l2::set_value(output, self.trigger_values[0]);
        buttons::shoulder::r2::set_value(output, self.trigger_values[1]);
    }

    pub(super) fn identity(
        output: &mut InputReport,
        trigger_values: [u8; 2],
        trigger_pressed: [bool; 2],
    ) {
        buttons::shoulder::l2::set_value(output, trigger_values[0]);
        buttons::shoulder::r2::set_value(output, trigger_values[1]);
        buttons::shoulder::l2::set(output, trigger_pressed[0]);
        buttons::shoulder::r2::set(output, trigger_pressed[1]);
    }
}
