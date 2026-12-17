//! 实体输入、设备隔离与虚拟输出的共同会话。

use std::io;
use std::path::PathBuf;

use padnorm_gamepad::discovery::DeviceInfo;
use padnorm_gamepad::inputs::RawInput;
use padnorm_gamepad::models::InputCapabilities;
use padnorm_gamepad::models::OutputKind;
use padnorm_message::message;
use padnorm_platform::gamepad::Attached;
use padnorm_platform::gamepad::Authorization;
use padnorm_platform::gamepad::Gamepads;
use padnorm_viiper::Endpoint;
use padnorm_viiper::Frame;
use padnorm_viiper::UsbOutput;

use super::hiding;
#[cfg(not(padnorm_uinput))]
use crate::integrations::errors::to_text;
#[cfg(not(padnorm_uinput))]
use crate::integrations::output::Category;
use crate::integrations::output::Output;
use crate::mapping::GamepadOutput;
use crate::mapping::Mapper;
use crate::mapping::gamepad::DeviceError;
use crate::mapping::gamepad::outputs;
#[cfg(not(padnorm_uinput))]
use crate::mapping::keyboard::State as KeyboardState;
#[cfg(padnorm_uinput)]
use crate::mapping::keyboard::outputs::KeyboardOutput;
#[cfg(not(padnorm_uinput))]
use crate::mapping::mouse::State as MouseState;
#[cfg(padnorm_uinput)]
use crate::mapping::mouse::outputs::MouseOutput;

pub(super) struct Session {
    events: Output,
    #[cfg(not(padnorm_uinput))]
    keyboard: Option<(Endpoint, KeyboardState)>,
    #[cfg(not(padnorm_uinput))]
    mouse: Option<(Endpoint, MouseState)>,
    #[cfg(padnorm_uinput)]
    keyboard: KeyboardOutput,
    #[cfg(padnorm_uinput)]
    mouse: MouseOutput,
    endpoint: Option<Endpoint>,
    library: PathBuf,
}

// 可选端点独立失败，避免一次键鼠错误中断手柄和另一类输入。
#[cfg(not(padnorm_uinput))]
fn configure_input<S: Default>(
    slot: &mut Option<(Endpoint, S)>,
    needed: bool,
    events: &Output,
    open: impl FnOnce() -> io::Result<Endpoint>,
) {
    if needed == slot.is_some() {
        return;
    }
    let result = if needed {
        open().map(|endpoint| *slot = Some((endpoint, S::default())))
    } else {
        let result = release_input(slot);
        *slot = None;
        result
    };
    if let Err(error) = result {
        events.error(Category::Mapping, to_text(&error));
    }
}

#[cfg(not(padnorm_uinput))]
fn submit_input<S: Copy + Eq>(
    slot: &mut Option<(Endpoint, S)>,
    next: S,
    events: &Output,
    encode: impl FnOnce(S, S) -> Frame<'static>,
) {
    if let Some((endpoint, held)) = slot
        && next != *held
    {
        match endpoint.submit(encode(next, *held)) {
            Ok(_) => *held = next,
            Err(error) => {
                *slot = None;
                events.error(Category::Mapping, to_text(&outputs::device_error(error)));
            }
        }
    }
}

#[cfg(not(padnorm_uinput))]
fn release_input<S: Default>(slot: &mut Option<(Endpoint, S)>) -> io::Result<()> {
    if let Some((endpoint, held)) = slot {
        endpoint.release().map_err(outputs::device_error)?;
        *held = S::default();
    }
    Ok(())
}

impl Session {
    pub(super) fn open(
        expected: &DeviceInfo,
        authorization: Authorization,
        pads: &mut Gamepads,
        events: &Output,
        kind: OutputKind,
    ) -> io::Result<(Self, DeviceInfo, RawInput)> {
        let library = padnorm_viiper::bundled_library()?;
        let library = library
            .canonicalize()
            .map_err(|error| io::Error::new(error.kind(), DeviceError::Library(library, error)))?;
        let Attached {
            device,
            sample,
            output: endpoint,
        } = pads
            .takeover(
                expected,
                authorization,
                hiding::hooks(events),
                kind,
                |attach_local| {
                    outputs::open(&library, UsbOutput::Gamepad(kind), events, attach_local)
                },
            )
            .map_err(hiding::device_error)?;
        Ok((
            Self {
                events: events.clone(),
                #[cfg(not(padnorm_uinput))]
                keyboard: None,
                #[cfg(not(padnorm_uinput))]
                mouse: None,
                #[cfg(padnorm_uinput)]
                keyboard: KeyboardOutput::new(events.clone()),
                #[cfg(padnorm_uinput)]
                mouse: MouseOutput::new(events.clone()),
                endpoint: Some(endpoint),
                library,
            },
            device,
            sample,
        ))
    }

    pub(super) fn output_kind(&self) -> Option<OutputKind> {
        match self.endpoint.as_ref()?.kind() {
            UsbOutput::Gamepad(kind) => Some(kind),
            _ => unreachable!("手柄端点只由手柄接管流程创建"),
        }
    }

    pub(super) fn switch_output(
        &mut self,
        output: OutputKind,
        pads: &mut Gamepads,
    ) -> io::Result<(RawInput, InputCapabilities, Option<io::Error>)> {
        let previous = self.output_kind().ok_or(io::ErrorKind::NotConnected)?;
        pads.stop_feedback();
        if let Err(error) = self.retire_output() {
            self.events.diagnostic(message::err_device_neutral_frame(
                &crate::integrations::errors::to_text(&error),
            ));
        }

        let mut open = |kind| {
            pads.attach_output(kind, |attach_local| {
                outputs::open(
                    &self.library,
                    UsbOutput::Gamepad(kind),
                    &self.events,
                    attach_local,
                )
            })
            .map_err(hiding::device_error)
        };
        let (attached, failed) = match open(output) {
            Ok(ready) => (ready, None),
            Err(error) => match open(previous) {
                Ok(ready) => (ready, Some(error)),
                Err(restore) => {
                    return crate::with_cleanup(Err(error), Err(restore), crate::Cleanup::Device);
                }
            },
        };
        self.endpoint = Some(attached.output);
        Ok((attached.sample, attached.device.capabilities, failed))
    }

    pub(super) fn submit(&mut self, output: &GamepadOutput) -> io::Result<bool> {
        self.endpoint
            .as_mut()
            .ok_or(io::ErrorKind::NotConnected)?
            .submit(Frame::Gamepad(output))
            .map_err(outputs::device_error)
    }

    #[cfg(not(padnorm_uinput))]
    pub(super) fn sync_inputs(&mut self, mapping: &mut Mapper) -> io::Result<()> {
        if let Some((keyboard, mouse)) = mapping.input_devices.take() {
            let open = |kind| {
                padnorm_platform::attach(kind, |local| {
                    outputs::open(&self.library, kind, &self.events, local)
                })
                .map_err(hiding::device_error)
            };
            configure_input(&mut self.keyboard, keyboard, &self.events, || {
                open(UsbOutput::Keyboard)
            });
            configure_input(&mut self.mouse, mouse, &self.events, || {
                open(UsbOutput::Mouse)
            });
        }
        submit_input(
            &mut self.keyboard,
            mapping.keyboard_state(),
            &self.events,
            |keys, _| Frame::Keyboard(keys.report()),
        );
        submit_input(
            &mut self.mouse,
            mapping.mouse_state(),
            &self.events,
            |mouse, held| Frame::Mouse(mouse.report(held)),
        );
        Ok(())
    }

    #[cfg(padnorm_uinput)]
    pub(super) fn sync_inputs(&mut self, mapping: &mut Mapper) -> io::Result<()> {
        self.keyboard.sync(mapping.keyboard_state())?;
        self.mouse.sync(mapping.mouse_state())
    }

    pub(super) fn release_inputs(&mut self) -> io::Result<()> {
        #[cfg(padnorm_uinput)]
        let (keys, mouse) = (self.keyboard.release(), self.mouse.release());
        #[cfg(not(padnorm_uinput))]
        let (keys, mouse) = (
            release_input(&mut self.keyboard),
            release_input(&mut self.mouse),
        );
        let result = crate::with_cleanup(Ok(()), keys, crate::Cleanup::Keyboard);
        crate::with_cleanup(result, mouse, crate::Cleanup::Mouse)
    }

    pub(super) fn feedback(&self, pads: &mut Gamepads) {
        if let Some(endpoint) = &self.endpoint {
            let desired = endpoint.feedback();
            pads.feedback(desired.motors, desired.color);
        }
    }

    fn retire_output(&mut self) -> io::Result<()> {
        // 取走旧端点，中立帧提交失败也会立即释放。
        self.endpoint.take().map_or(Ok(()), |mut endpoint| {
            endpoint.release().map_err(outputs::device_error)
        })
    }

    pub(super) fn close(mut self, pads: &mut Gamepads) -> io::Result<()> {
        let retired = self.retire_output();
        drop(self);
        crate::with_cleanup(
            retired,
            pads.release().map_err(hiding::device_error),
            crate::Cleanup::Device,
        )
    }
}
