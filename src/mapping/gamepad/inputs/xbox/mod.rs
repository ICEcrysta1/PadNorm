//! 实体 XUSB 发现、读取及向统一快照解码。

use crate::mapping::gamepad::{
    GamepadButton, Input,
    reports::xbox::{BUTTONS, InputReport, decode_i16, mask},
};
use padnorm_plugin_api::{ButtonState, InputState, Stick, StickInput};

#[cfg(windows)]
mod physical;
#[cfg(windows)]
use crate::devices::gamepad::{DEVICES, DeviceInstance, Transport};
#[cfg(windows)]
pub(crate) use physical::{Physical, discover as discover_physical};

pub(crate) const TRIGGER_THRESHOLD: u8 = 30;

#[cfg(windows)]
pub(crate) fn discover() -> std::io::Result<Vec<DeviceInstance>> {
    let mut devices = Vec::new();
    for model in DEVICES.iter().copied().filter(|model| model.is_xbox()) {
        for device in physical::discover(model)? {
            devices.push(DeviceInstance {
                id: device.path,
                model,
                transport: Transport::Usb,
            });
        }
    }
    Ok(devices)
}

impl InputReport {
    pub(crate) fn decode(&self) -> Input {
        let mut raw = InputState::default();
        for &button in BUTTONS {
            let value = match button {
                GamepadButton::LeftTrigger => self.left_trigger,
                GamepadButton::RightTrigger => self.right_trigger,
                _ => {
                    if self.buttons & mask(button) != 0 {
                        255
                    } else {
                        0
                    }
                }
            };
            button.insert(
                &mut raw,
                ButtonState {
                    pressed: value > TRIGGER_THRESHOLD,
                    value,
                },
            );
        }
        for (id, position) in [
            (Stick::Left, self.left_stick),
            (Stick::Right, self.right_stick),
        ] {
            raw.sticks.insert(
                id,
                StickInput {
                    position: position.map(decode_i16),
                },
            );
        }
        Input {
            raw,
            touched: [false; 2],
        }
    }
}
