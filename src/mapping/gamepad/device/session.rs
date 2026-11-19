//! 实体隔离、SDL 会话和原生虚拟输出的共同生命周期。

use std::{
    io,
    sync::{
        Arc,
        atomic::{AtomicU16, Ordering},
    },
    time::{Duration, Instant},
};

use super::{
    Transport, hiding,
    sdl::Sdl,
    sdl_hid::{Control, HidBackend},
};
use crate::mapping::GamepadOutput;
use crate::mapping::gamepad::{
    Input,
    device::models::{DeviceDefinition, DeviceKind},
    discovery::{Connection, DeviceInfo, windows::interface_instance},
    inputs::dualsense,
    outputs::{
        self,
        dualsense::{NativeDevice as DualSenseOutput, Report},
        xbox::{NativeDevice as XboxOutput, OutputReport},
    },
};

pub(super) struct Session {
    // native 结束回调后才释放实体句柄，最后归还 HidHide 租约。
    endpoint: Endpoint,
    hiding: hiding::HidingLease,
}

enum Endpoint {
    DualSense {
        native: DualSenseOutput,
        control: Box<Control>,
        model: &'static DeviceDefinition,
        last: Report,
    },
    Xbox {
        native: XboxOutput,
        feedback: Arc<AtomicU16>,
        motors: u16,
        next_rumble: Option<Instant>,
    },
}

impl Session {
    pub(super) fn open(
        device: &DeviceInfo,
        model: &'static DeviceDefinition,
        sdl: &mut Sdl,
        hid: &HidBackend,
    ) -> io::Result<(Self, Input)> {
        let library = std::env::current_exe()?.with_file_name("libVIIPER_raw.dll");
        let library = library.canonicalize().map_err(|error| {
            io::Error::new(
                error.kind(),
                i18n!(err_device_library, library.display(), error = error),
            )
        })?;
        let instance = interface_instance(&device.id)?;
        match model.kind {
            DeviceKind::DualSense5 | DeviceKind::DualSenseEdge => {
                let transport = if device.connection == Connection::Wireless {
                    Transport::Bluetooth
                } else {
                    Transport::Usb
                };
                let (mut lease, ()) = hiding::activate(&instance, |instance| match transport {
                    Transport::Usb => hiding::reconnect_device(instance),
                    Transport::Bluetooth => Ok(()),
                })?;
                let opened = (|| {
                    let (control, descriptor) = hid.open(&device.id, transport)?;
                    // 父节点启动后，等待选中的 HID 接口重新可用，再让监护登记其子设备。
                    lease.refresh()?;
                    let native = unsafe {
                        DualSenseOutput::open(
                            &library,
                            0,
                            model,
                            transport,
                            &descriptor,
                            control.callbacks(),
                        )
                    }?;
                    let last = control
                        .start_input(Duration::from_secs(2))?
                        .ok_or_else(|| not_ready(model))?;
                    let input = dualsense(&last, model.input_buttons);
                    Ok((
                        Endpoint::DualSense {
                            native,
                            control,
                            model,
                            last,
                        },
                        input,
                    ))
                })();
                Self::finish_open(lease, opened)
            }
            DeviceKind::Xbox360 => {
                let (mut lease, mut suspended) =
                    hiding::activate(&instance, hiding::suspend_device)?;
                let opened = (|| {
                    sdl.forget(&device.id);
                    sdl.poll(|_, _| {})?;
                    let native = XboxOutput::open(&library, 0)?;
                    let feedback = Arc::new(AtomicU16::new(0));
                    let signals = feedback.clone();
                    native.bind_rumble(move |left, right| {
                        signals.store(u16::from_le_bytes([left, right]), Ordering::Relaxed);
                        Ok(())
                    })?;
                    suspended.resume()?;
                    let input = sdl
                        .wait_for_input(&device.id, Duration::from_secs(10))?
                        .ok_or_else(|| not_ready(model))?;
                    lease.refresh()?;
                    Ok((
                        Endpoint::Xbox {
                            native,
                            feedback,
                            motors: 0,
                            next_rumble: None,
                        },
                        input,
                    ))
                })();
                drop(suspended);
                Self::finish_open(lease, opened)
            }
        }
    }

    fn finish_open(
        mut hiding: hiding::HidingLease,
        opened: io::Result<(Endpoint, Input)>,
    ) -> io::Result<(Self, Input)> {
        match opened {
            Ok((endpoint, input)) => Ok((Self { endpoint, hiding }, input)),
            Err(error) => match hiding.release() {
                Ok(()) => Err(error),
                Err(release_error) => Err(io::Error::other(i18n!(
                    err_device_restore_after_error,
                    error = error,
                    release_error = release_error
                ))),
            },
        }
    }

    pub(super) fn read_input(&mut self) -> io::Result<Option<Input>> {
        let Endpoint::DualSense {
            control,
            model,
            last,
            ..
        } = &mut self.endpoint
        else {
            return Ok(None);
        };
        Ok(control.read()?.map(|report| {
            let input = dualsense(&report, model.input_buttons);
            *last = report;
            input
        }))
    }

    pub(super) fn submit(&self, output: &GamepadOutput) -> io::Result<()> {
        match &self.endpoint {
            Endpoint::DualSense {
                native,
                model,
                last,
                ..
            } => native.submit(&last.encode(outputs::buttons(model.kind), output)),
            Endpoint::Xbox { native, .. } => native.submit(&OutputReport::from_mapped(output)),
        }
    }

    pub(super) fn feedback(&mut self, sdl: &Sdl, id: &str) {
        if let Endpoint::Xbox {
            feedback,
            motors,
            next_rumble,
            ..
        } = &mut self.endpoint
        {
            let desired = feedback.load(Ordering::Relaxed);
            let now = Instant::now();
            if desired != *motors || next_rumble.is_some_and(|next| now >= next) {
                let [left, right] = desired.to_le_bytes();
                *next_rumble = if sdl.rumble(id, left, right) {
                    (desired != 0).then_some(now + Duration::from_secs(2))
                } else {
                    // SDL 在刚重连时可能尚未关联实体的震动端点。
                    Some(now + Duration::from_millis(100))
                };
                *motors = desired;
            }
        }
    }

    pub(super) fn close(self, sdl: &Sdl, id: &str) -> io::Result<()> {
        let Self {
            endpoint,
            mut hiding,
        } = self;
        let xbox = matches!(endpoint, Endpoint::Xbox { .. });
        drop(endpoint);
        if xbox {
            sdl.rumble(id, 0, 0);
        }
        hiding.release()
    }
}

fn not_ready(model: &DeviceDefinition) -> io::Error {
    io::Error::new(
        io::ErrorKind::TimedOut,
        i18n!(err_device_disconnected, model.name),
    )
}
