//! HidHide 隔离、SDL 实体与 VIIPER 虚拟输出的共同会话。

use std::io;
use std::time::Duration;
use std::time::Instant;

use padnorm_platform::discovery::interface_instance;

use super::hiding;
use super::sdl::Sdl;
use crate::mapping::GamepadOutput;
use crate::mapping::gamepad::DeviceError;
use crate::mapping::gamepad::device::models::DeviceDefinition;
use crate::mapping::gamepad::discovery::Connection;
use crate::mapping::gamepad::discovery::DeviceInfo;
use crate::mapping::gamepad::inputs::Sample;
use crate::mapping::gamepad::outputs::dualsense::NativeDevice as DualSenseOutput;
use crate::mapping::gamepad::outputs::dualsense::from_mapped as dualsense_state;
use crate::mapping::gamepad::outputs::xbox::NativeDevice as XboxOutput;
use crate::mapping::gamepad::outputs::xbox::OutputReport;

pub(super) struct Session {
    endpoint: Endpoint,
    hiding: hiding::HidingLease,
    motors: [u8; 2],
    color: Option<[u8; 3]>,
    next_rumble: Option<Instant>,
}

enum Endpoint {
    DualSense(DualSenseOutput),
    Xbox(XboxOutput),
}

impl Session {
    pub(super) fn open(
        device: &DeviceInfo,
        model: &'static DeviceDefinition,
        sdl: &mut Sdl,
    ) -> io::Result<(Self, Sample)> {
        let library = padnorm_platform::virtual_usb::viiper_library()?;
        let library = library
            .canonicalize()
            .map_err(|error| io::Error::new(error.kind(), DeviceError::Library(library, error)))?;
        let instance = interface_instance(&device.id).map_err(hiding::localize_error)?;
        let xbox = model.is_xbox();
        let restart = xbox || device.connection != Connection::Wireless;
        let prepare = || -> io::Result<_> {
            let (mut lease, mut suspended) = hiding::activate(&instance, |instance| {
                if xbox {
                    return hiding::suspend_device(instance).map(Some);
                }
                if restart {
                    hiding::reconnect_device(instance)?;
                }
                Ok(None)
            })?;
            let output = if let Some(suspended) = &mut suspended {
                // 虚拟 Xbox 先取得 XInput 槽位，实体随后恢复。
                XboxOutput::open(&library, 0).and_then(|output| {
                    suspended.resume().map_err(hiding::localize_error)?;
                    Ok(Some(Endpoint::Xbox(output)))
                })
            } else {
                Ok(None)
            };
            drop(suspended);
            match output {
                Ok(output) => Ok((lease, output)),
                Err(error) => {
                    crate::with_cleanup(Err(error), lease.release(), crate::Cleanup::Device)
                }
            }
        };
        let (mut lease, early_output) = if restart {
            sdl.with_gamepads_closed(prepare)?
        } else {
            prepare()?
        };
        let opened = (|| {
            // SDL 重新打开接口后再刷新 HidHide 的子设备清单。
            let sample = sdl
                .wait_for_sample(&device.id, Duration::from_secs(10), restart)?
                .ok_or_else(|| {
                    io::Error::new(
                        io::ErrorKind::TimedOut,
                        DeviceError::Disconnected(model.name),
                    )
                })?;
            lease.refresh()?;
            // 实体输入就绪后才挂接同型号 DualSense。
            let endpoint = match early_output {
                Some(output) => output,
                None => Endpoint::DualSense(DualSenseOutput::open(&library, model.kind)?),
            };
            Ok((endpoint, sample))
        })();
        match opened {
            Ok((endpoint, sample)) => Ok((
                Self {
                    endpoint,
                    hiding: lease,
                    motors: [0; 2],
                    color: None,
                    next_rumble: None,
                },
                sample,
            )),
            Err(error) => crate::with_cleanup(Err(error), lease.release(), crate::Cleanup::Device),
        }
    }

    pub(super) fn submit(
        &self,
        model: &'static DeviceDefinition,
        output: &GamepadOutput,
        sample: &Sample,
    ) -> io::Result<()> {
        match &self.endpoint {
            Endpoint::DualSense(native) => {
                native.submit(dualsense_state(model.kind.output_buttons(), output, sample))
            }
            Endpoint::Xbox(native) => native.submit(&OutputReport::from_mapped(output)),
        }
    }

    pub(super) fn feedback(&mut self, sdl: &Sdl, id: &str) {
        let desired = match &self.endpoint {
            Endpoint::DualSense(native) => native.feedback(),
            Endpoint::Xbox(native) => native.feedback(),
        };
        let now = Instant::now();
        if desired.motors != self.motors || self.next_rumble.is_some_and(|next| now >= next) {
            let [left, right] = desired.motors;
            self.next_rumble = if sdl.rumble(id, left, right) {
                (desired.motors != [0; 2]).then_some(now + Duration::from_secs(2))
            } else {
                // SDL 在刚重连时可能尚未关联震动端点。
                Some(now + Duration::from_millis(100))
            };
            self.motors = desired.motors;
        }
        if let Some(color) = desired.color
            && Some(color) != self.color
        {
            sdl.set_led(id, color);
            self.color = Some(color);
        }
    }

    pub(super) fn close(self, sdl: &Sdl, id: &str) -> io::Result<()> {
        let Self {
            endpoint,
            mut hiding,
            ..
        } = self;
        drop(endpoint);
        sdl.rumble(id, 0, 0);
        hiding.release()
    }
}
