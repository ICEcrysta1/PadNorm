//! 实体输入、设备隔离与虚拟输出的共同会话。

#[cfg(not(padnorm_uinput))]
use std::collections::VecDeque;
use std::io;
use std::path::PathBuf;
#[cfg(not(padnorm_uinput))]
use std::sync::Arc;
#[cfg(not(padnorm_uinput))]
use std::sync::atomic::AtomicBool;
#[cfg(not(padnorm_uinput))]
use std::sync::atomic::Ordering;
#[cfg(not(padnorm_uinput))]
use std::sync::mpsc;
#[cfg(not(padnorm_uinput))]
use std::thread;
#[cfg(not(padnorm_uinput))]
use std::thread::JoinHandle;
#[cfg(not(padnorm_uinput))]
use std::time::Duration;
#[cfg(not(padnorm_uinput))]
use std::time::Instant;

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
    keyboard: Input<KeyboardState>,
    #[cfg(not(padnorm_uinput))]
    mouse: Input<MouseState>,
    #[cfg(padnorm_uinput)]
    keyboard: KeyboardOutput,
    #[cfg(padnorm_uinput)]
    mouse: MouseOutput,
    endpoint: Option<Endpoint>,
    library: PathBuf,
}

// 键鼠各自最多有一个后台任务。挂接期间的变化随任务保存，接收端点后统一提交。
#[cfg(not(padnorm_uinput))]
#[derive(Default)]
struct Input<S> {
    connected: Option<(Endpoint, S)>,
    opening: Option<Opening<S>>,
    cancelled: Arc<AtomicBool>,
    retiring: Option<JoinHandle<()>>,
    retry_at: Option<Instant>,
}

#[cfg(not(padnorm_uinput))]
struct Opening<S> {
    result: mpsc::Receiver<io::Result<Endpoint>>,
    changes: VecDeque<S>,
}

#[cfg(not(padnorm_uinput))]
fn open_input(
    attach: impl FnOnce() -> io::Result<Endpoint> + Send + 'static,
) -> io::Result<mpsc::Receiver<io::Result<Endpoint>>> {
    // 零容量通道只在会话接收时转移端点。退出后才完成的挂接由原工作线程释放。
    let (send, receive) = mpsc::sync_channel(0);
    thread::Builder::new().spawn(move || {
        let _ = send.send(attach());
    })?;
    Ok(receive)
}

#[cfg(not(padnorm_uinput))]
impl<S: Copy + Default + Eq> Input<S> {
    fn sync(
        &mut self,
        needed: bool,
        next: S,
        events: &Output,
        open: impl FnOnce(Arc<AtomicBool>) -> io::Result<mpsc::Receiver<io::Result<Endpoint>>>,
        mut encode: impl FnMut(S, S) -> Frame<'static>,
    ) {
        if !needed {
            self.stop(events);
        } else if self.connected.is_none()
            && self.opening.is_none()
            && self.retiring.as_ref().is_none_or(JoinHandle::is_finished)
            && self.retry_at.is_none_or(|at| Instant::now() >= at)
        {
            self.retiring = None;
            self.cancelled.store(false, Ordering::Relaxed);
            match open(self.cancelled.clone()) {
                Ok(result) => {
                    self.opening = Some(Opening {
                        result,
                        changes: VecDeque::new(),
                    });
                }
                Err(error) => self.failed(events, error),
            }
        }

        let mut changes = VecDeque::new();
        if let Some(opening) = &mut self.opening {
            let cancelled = self.cancelled.load(Ordering::Relaxed);
            let result = match opening.result.try_recv() {
                Ok(result) => result,
                Err(mpsc::TryRecvError::Empty) => {
                    // Windows 确认接口就绪前无法提交。只保留本次挂接期间最近的状态变化。
                    const MAX_CHANGES: usize = 128;
                    if !cancelled && opening.changes.back().copied().unwrap_or_default() != next {
                        if opening.changes.len() == MAX_CHANGES {
                            opening.changes.pop_front();
                        }
                        opening.changes.push_back(next);
                    }
                    return;
                }
                Err(mpsc::TryRecvError::Disconnected) => Err(io::ErrorKind::Interrupted.into()),
            };
            changes = std::mem::take(&mut opening.changes);
            self.opening = None;
            match result {
                Ok(endpoint) => {
                    self.connected = Some((endpoint, S::default()));
                    self.retry_at = None;
                    if cancelled {
                        self.stop(events);
                        return;
                    }
                }
                Err(error) if !cancelled => self.failed(events, error),
                Err(_) => {}
            }
        }
        if let Some((endpoint, held)) = &mut self.connected {
            // 按相邻状态编码，长按滚轮只在按下时产生一次增量。
            for state in changes.into_iter().chain([next]) {
                if state == *held {
                    continue;
                }
                if let Err(error) = endpoint.submit(encode(state, *held)) {
                    self.stop(events);
                    self.failed(events, outputs::device_error(error));
                    return;
                }
                *held = state;
            }
        }
    }

    fn failed(&mut self, events: &Output, error: io::Error) {
        if self.retry_at.is_none() {
            events.error(Category::Mapping, to_text(&error));
        }
        self.retry_at = Some(Instant::now() + Duration::from_secs(2));
    }

    fn stop(&mut self, events: &Output) {
        self.retry_at = None;
        if let Some(opening) = &mut self.opening {
            opening.changes.clear();
            self.cancelled.store(true, Ordering::Relaxed);
        }
        if let Some((endpoint, _)) = self.connected.take() {
            let events = events.clone();
            self.retiring = Some(thread::spawn(move || {
                if let Err(error) = endpoint.release() {
                    events.diagnostic(message::err_device_neutral_frame(&to_text(
                        &outputs::device_error(error),
                    )));
                }
            }));
        }
    }

    fn finish(self) {
        // 驱动挂接可能仍在同步调用中。只等待已接收端点的释放报告及清理。
        drop(self.opening);
        if let Some(task) = self.retiring {
            let _ = task.join();
        }
    }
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
                keyboard: Input::default(),
                #[cfg(not(padnorm_uinput))]
                mouse: Input::default(),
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

    pub(super) fn submit(&mut self, output: &GamepadOutput) -> io::Result<()> {
        self.endpoint
            .as_mut()
            .ok_or(io::ErrorKind::NotConnected)?
            .submit(Frame::Gamepad(output))
            .map_err(outputs::device_error)
    }

    #[cfg(not(padnorm_uinput))]
    pub(super) fn sync_inputs(&mut self, mapping: &Mapper) -> io::Result<()> {
        let open = |kind, cancelled: Arc<AtomicBool>| {
            let library = self.library.clone();
            let events = self.events.clone();
            open_input(move || {
                padnorm_platform::attach(
                    kind,
                    || cancelled.load(Ordering::Relaxed),
                    |local| outputs::open(&library, kind, &events, local),
                )
                .map_err(hiding::device_error)
            })
        };
        let (keyboard, mouse) = mapping.input_devices;
        self.keyboard.sync(
            keyboard,
            mapping.keyboard_state(),
            &self.events,
            |cancelled| open(UsbOutput::Keyboard, cancelled),
            |keys, _| Frame::Keyboard(keys.report()),
        );
        self.mouse.sync(
            mouse,
            mapping.mouse_state(),
            &self.events,
            |cancelled| open(UsbOutput::Mouse, cancelled),
            |mouse, held| Frame::Mouse(mouse.report(held)),
        );
        Ok(())
    }

    #[cfg(padnorm_uinput)]
    pub(super) fn sync_inputs(&mut self, mapping: &Mapper) -> io::Result<()> {
        self.keyboard.sync(mapping.keyboard_state())?;
        self.mouse.sync(mapping.mouse_state())
    }

    #[cfg(padnorm_uinput)]
    pub(super) fn release_inputs(&mut self) -> io::Result<()> {
        let (keys, mouse) = (self.keyboard.release(), self.mouse.release());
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
        self.endpoint.take().map_or(Ok(()), |endpoint| {
            endpoint.release().map_err(outputs::device_error)
        })
    }

    pub(super) fn close(mut self, pads: &mut Gamepads) -> io::Result<()> {
        #[cfg(padnorm_uinput)]
        let released = self.release_inputs();
        #[cfg(not(padnorm_uinput))]
        {
            self.keyboard.stop(&self.events);
            self.mouse.stop(&self.events);
        }
        let retired = self.retire_output();
        #[cfg(padnorm_uinput)]
        drop(self);
        let result = crate::with_cleanup(
            retired,
            pads.release().map_err(hiding::device_error),
            crate::Cleanup::Device,
        );
        #[cfg(not(padnorm_uinput))]
        {
            self.keyboard.finish();
            self.mouse.finish();
            result
        }
        #[cfg(padnorm_uinput)]
        crate::with_cleanup(released, result, crate::Cleanup::Device)
    }
}

#[cfg(all(test, not(padnorm_uinput)))]
#[path = "../../../../tests/src/mapping/gamepad/device/session_test.rs"]
mod tests;
