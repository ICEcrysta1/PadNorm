use padnorm_plugin_api::ButtonState;
use padnorm_plugin_api::StickInput;
use sdl3_sys::gamepad::*;

use crate::mapping::gamepad::Axis;
use crate::mapping::gamepad::AxisInput;
use crate::mapping::gamepad::GamepadButton;
use crate::mapping::gamepad::Input;
use crate::mapping::gamepad::device::models::DeviceKind;
use crate::mapping::gamepad::device::models::XBOX_TRIGGER_THRESHOLD;
use crate::mapping::gamepad::quantization::decode_i16;

pub(crate) fn button(
    control: SDL_GamepadButton,
    kind: Option<DeviceKind>,
) -> Option<GamepadButton> {
    use GamepadButton::*;
    Some(match control {
        SDL_GAMEPAD_BUTTON_SOUTH => South,
        SDL_GAMEPAD_BUTTON_EAST => East,
        SDL_GAMEPAD_BUTTON_WEST => West,
        SDL_GAMEPAD_BUTTON_NORTH => North,
        SDL_GAMEPAD_BUTTON_DPAD_UP => DpadUp,
        SDL_GAMEPAD_BUTTON_DPAD_DOWN => DpadDown,
        SDL_GAMEPAD_BUTTON_DPAD_LEFT => DpadLeft,
        SDL_GAMEPAD_BUTTON_DPAD_RIGHT => DpadRight,
        SDL_GAMEPAD_BUTTON_LEFT_SHOULDER => LeftShoulder,
        SDL_GAMEPAD_BUTTON_RIGHT_SHOULDER => RightShoulder,
        SDL_GAMEPAD_BUTTON_LEFT_STICK => LeftStick,
        SDL_GAMEPAD_BUTTON_RIGHT_STICK => RightStick,
        SDL_GAMEPAD_BUTTON_BACK => Select,
        SDL_GAMEPAD_BUTTON_START => Start,
        SDL_GAMEPAD_BUTTON_GUIDE => Home,
        SDL_GAMEPAD_BUTTON_TOUCHPAD => TouchpadClick,
        SDL_GAMEPAD_BUTTON_LEFT_PADDLE1 => LeftPaddle,
        SDL_GAMEPAD_BUTTON_RIGHT_PADDLE1 => RightPaddle,
        SDL_GAMEPAD_BUTTON_LEFT_PADDLE2 if kind == Some(DeviceKind::DualSenseEdge) => LeftFunction,
        SDL_GAMEPAD_BUTTON_RIGHT_PADDLE2 if kind == Some(DeviceKind::DualSenseEdge) => {
            RightFunction
        }
        SDL_GAMEPAD_BUTTON_MISC1
            if matches!(
                kind,
                Some(DeviceKind::DualSense5 | DeviceKind::DualSenseEdge)
            ) =>
        {
            Microphone
        }
        _ => return None,
    })
}

pub(crate) fn set_button(input: &mut Input, button: GamepadButton, pressed: bool) {
    input.raw.set_control(
        button,
        ButtonState {
            pressed,
            value: if pressed { u8::MAX } else { 0 },
        },
    );
}

pub(crate) fn set_axis(input: &mut Input, axis: SDL_GamepadAxis, value: i16) {
    let (stick, index) = match axis {
        SDL_GAMEPAD_AXIS_LEFTX => (Axis::LeftStick, 0),
        SDL_GAMEPAD_AXIS_LEFTY => (Axis::LeftStick, 1),
        SDL_GAMEPAD_AXIS_RIGHTX => (Axis::RightStick, 0),
        SDL_GAMEPAD_AXIS_RIGHTY => (Axis::RightStick, 1),
        SDL_GAMEPAD_AXIS_LEFT_TRIGGER | SDL_GAMEPAD_AXIS_RIGHT_TRIGGER => {
            let button = if axis == SDL_GAMEPAD_AXIS_LEFT_TRIGGER {
                GamepadButton::LeftTrigger
            } else {
                GamepadButton::RightTrigger
            };
            let value = ((i32::from(value.max(0)) * 255 + 16383) / 32767) as u8;
            input.raw.set_control(
                button,
                ButtonState {
                    value,
                    pressed: value > XBOX_TRIGGER_THRESHOLD,
                },
            );
            return;
        }
        _ => return,
    };
    let value = decode_i16(value);
    let mut state = match input.raw.control(stick) {
        Some(AxisInput::Stick(state)) => state,
        _ => StickInput::default(),
    };
    state.position[index] = if index == 1 && value != 0.0 {
        -value
    } else {
        value
    };
    input.raw.set_control(stick, AxisInput::Stick(state));
}
