//! DualSense 实体 USB 与蓝牙输入，解码为统一映射快照。

use crate::mapping::gamepad::{
    GamepadButton, Input,
    reports::dualsense::{InputReport, decode_stick},
};
use padnorm_plugin_api::{ButtonState, InputState, Stick, StickInput};

#[cfg(windows)]
mod bluetooth;
#[cfg(windows)]
mod physical;
#[cfg(windows)]
mod usb;

#[cfg(windows)]
use crate::devices::gamepad::DeviceInstance;
#[cfg(windows)]
pub(crate) use bluetooth::{VIRTUAL_ENDPOINT, initialize as initialize_bluetooth};
#[cfg(windows)]
pub(crate) use physical::{Physical, PhysicalControl};

#[cfg(windows)]
pub(crate) fn discover() -> std::io::Result<Vec<DeviceInstance>> {
    let mut devices = usb::discover()?;
    devices.extend(bluetooth::discover()?);
    Ok(devices)
}

impl InputReport {
    pub(crate) fn decode(&self, controls: &[GamepadButton]) -> Input {
        let mut raw = InputState::default();
        for &button in controls {
            let pressed = self.pressed(button);
            let value = match button {
                GamepadButton::LeftTrigger => self.as_bytes()[5],
                GamepadButton::RightTrigger => self.as_bytes()[6],
                _ => {
                    if pressed {
                        255
                    } else {
                        0
                    }
                }
            };
            button.insert(&mut raw, ButtonState { pressed, value });
        }
        for (id, position) in [
            (Stick::Left, [self.as_bytes()[1], self.as_bytes()[2]]),
            (Stick::Right, [self.as_bytes()[3], self.as_bytes()[4]]),
        ] {
            let [x, y] = position.map(decode_stick);
            raw.sticks.insert(id, StickInput { position: [x, -y] });
        }
        let mut touched = [false; 2];
        for side in self.contact_sides().into_iter().flatten() {
            touched[side] = true;
        }
        Input { raw, touched }
    }
}
