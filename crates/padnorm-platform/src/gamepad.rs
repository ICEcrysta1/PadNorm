//! 手柄数据源与平台隔离的统一入口。只分派当前连接的采样，接管和换输出均返回就绪后的首帧。

use std::collections::BTreeMap;
use std::io;
use std::time::Duration;
use std::time::Instant;

use padnorm_gamepad::discovery::Battery;
use padnorm_gamepad::discovery::DeviceInfo;
use padnorm_gamepad::discovery::RememberedDevice;
use padnorm_gamepad::inputs::RawInput;
use padnorm_gamepad::isolation::Hooks;
use padnorm_gamepad::models::InputCapabilities;
use padnorm_gamepad::models::OutputKind;
pub use padnorm_sdl::LoadError;

use crate::backend::discovery;
use crate::backend::discovery::same_path;
use crate::backend::hiding;
pub use crate::backend::hiding::Authorization;

pub struct Gamepads {
    active: Option<Active>,
    source: padnorm_sdl::Gamepads,
    inventory: Inventory,
    #[cfg(target_os = "windows")]
    startup: Option<DeviceInfo>,
    #[cfg(target_os = "windows")]
    next_recovery: Option<Instant>,
}

struct Active {
    device: DeviceInfo,
    lease: hiding::HidingLease,
    motors: FeedbackChannel<[u8; 2]>,
    color: FeedbackChannel<Option<[u8; 3]>>,
}

#[derive(Default)]
struct FeedbackChannel<T> {
    requested: T,
    next: Option<Instant>,
}

impl<T: Copy + Eq> FeedbackChannel<T> {
    fn update(
        &mut self,
        value: T,
        now: Instant,
        refresh: Option<Duration>,
        send: impl FnOnce() -> io::Result<()>,
    ) {
        if self.requested == value && self.next.is_none_or(|next| now < next) {
            return;
        }
        self.requested = value;
        self.next = match send() {
            Ok(()) => refresh.map(|delay| now + delay),
            Err(error) if error.kind() == io::ErrorKind::Unsupported => None,
            Err(_) => Some(now + Duration::from_millis(100)),
        };
    }
}

pub struct Attached<T> {
    pub device: DeviceInfo,
    pub sample: RawInput,
    pub output: T,
}

pub struct Changes {
    pub disconnected: bool,
    pub devices: Option<io::Result<Vec<(DeviceInfo, Battery)>>>,
    pub batteries: Vec<(String, Battery)>,
}

#[derive(Default)]
struct Inventory {
    revision: Option<u64>,
    refreshed_active: Option<String>,
    failed: bool,
}

impl Inventory {
    /// 错误文本可能变化，恢复时也要推送一次。失败期间不推进已发布的清单版本。
    fn update(&mut self, revision: u64, active_id: Option<&str>, failed: bool) -> bool {
        let changed = failed
            || self.failed
            || self.revision != Some(revision)
            || self.refreshed_active.as_deref() != active_id;
        self.failed = failed;
        if changed && !failed {
            self.revision = Some(revision);
            self.refreshed_active = active_id.map(str::to_owned);
        }
        changed
    }
}

/// 设备路径的等价性由发现后端决定，保留记录中的原始拼写。
pub fn find_by_path<'a, T>(
    devices: &'a BTreeMap<String, T>,
    id: &str,
) -> Option<(&'a String, &'a T)> {
    devices.iter().find(|(key, _)| same_path(key, id))
}

fn same_connection(expected: &DeviceInfo, actual: &DeviceInfo) -> bool {
    same_path(&expected.id, &actual.id)
        && expected.arrival == actual.arrival
        && expected.model.id == actual.model.id
}

impl Gamepads {
    pub fn open(
        _mapped: Option<&BTreeMap<String, RememberedDevice>>,
        _owned: &[String],
    ) -> io::Result<Self> {
        Ok(Self {
            active: None,
            source: discovery::open()?,
            inventory: Inventory::default(),
            #[cfg(target_os = "windows")]
            startup: _mapped.and_then(|mapped| hiding::startup_device(mapped, _owned)),
            #[cfg(target_os = "windows")]
            next_recovery: None,
        })
    }

    pub fn check_isolation(&self) -> io::Result<()> {
        self.active
            .as_ref()
            .map_or(Ok(()), |active| active.lease.check_isolation())
    }

    /// 同一路径重新到达或切换布局都属于新连接，不能继续向旧会话投递事件。
    pub fn dispatch(&mut self, mut consume: impl FnMut(InputCapabilities, RawInput)) -> Changes {
        // 先发布平台已确认的实体，自动接管完成或放弃后再由 SDL 发布完整清单。
        #[cfg(target_os = "windows")]
        if let Some(device) = self.startup.take() {
            return Changes {
                devices: Some(Ok(vec![(device, Battery::Unknown)])),
                batteries: Vec::new(),
                disconnected: false,
            };
        }
        let active = self.active.as_ref();
        let result = self.source.poll(|device, sample| {
            if active.is_some_and(|current| same_connection(&current.device, device)) {
                consume(device.capabilities, *sample);
            }
        });
        self.collect_changes(result)
    }

    pub fn changes(&mut self) -> Changes {
        self.collect_changes(Ok(()))
    }

    fn collect_changes(&mut self, result: io::Result<()>) -> Changes {
        let disconnected = self.active.as_ref().is_some_and(|current| {
            self.source
                .device(&current.device.id)
                .is_none_or(|device| !same_connection(&current.device, device))
        });
        let revision = self.source.revision();
        let active_id = self.active.as_ref().map(|active| active.device.id.as_str());
        let result = result.and_then(|()| {
            if let Some(error) = self.source.discovery_error()
                && self.source.devices().next().is_none()
            {
                return Err(io::Error::other(error.to_owned()));
            }
            Ok(())
        });
        let devices = self
            .inventory
            .update(revision, active_id, result.is_err())
            .then(|| {
                result.map(|()| {
                    self.source
                        .inventory()
                        .map(|(device, battery)| (device.clone(), battery))
                        .collect()
                })
            });
        let batteries = self
            .source
            .take_battery_changes()
            .map(|(id, value)| (id.to_owned(), value))
            .collect();
        Changes {
            devices,
            batteries,
            disconnected,
        }
    }

    /// 手动接管和恢复映射使用相同的临时授权，授权可能令 SDL 重新选择输入接口。
    pub fn authorize(&mut self, device: &mut DeviceInfo) -> io::Result<Option<Authorization>> {
        hiding::authorize(&mut self.source, device)
    }

    pub fn takeover<T>(
        &mut self,
        expected: &DeviceInfo,
        authorization: Authorization,
        hooks: Hooks,
        kind: OutputKind,
        open: impl FnOnce(bool) -> io::Result<(T, u16, u32)>,
    ) -> io::Result<Attached<T>> {
        if self.active.is_some() {
            return Err(io::ErrorKind::AlreadyExists.into());
        }
        let id = &expected.id;
        if self
            .source
            .device(id)
            .is_some_and(|device| !same_connection(expected, device))
        {
            return Err(io::ErrorKind::NotConnected.into());
        }
        let (lease, output) =
            hiding::takeover(&mut self.source, expected, authorization, hooks, kind, open)?;
        let attached = Self::attached(&self.source, expected, output)?;
        let _ = self.source.take_update_count(id);
        self.active = Some(Active {
            device: attached.device.clone(),
            lease,
            motors: Default::default(),
            color: Default::default(),
        });
        Ok(attached)
    }

    fn attached<T>(
        source: &padnorm_sdl::Gamepads,
        expected: &DeviceInfo,
        output: T,
    ) -> io::Result<Attached<T>> {
        let device = source
            .device(&expected.id)
            .filter(|device| {
                // Windows 隔离会主动重枚举实体，Linux 租约只能沿用同一次连接。
                if cfg!(target_os = "windows") {
                    device.model.id == expected.model.id
                } else {
                    same_connection(expected, device)
                }
            })
            .ok_or(io::ErrorKind::NotConnected)?
            .clone();
        let sample = *source
            .sample(&device.id)
            .ok_or(io::ErrorKind::NotConnected)?;
        Ok(Attached {
            device,
            sample,
            output,
        })
    }

    pub fn attach_output<T>(
        &mut self,
        kind: OutputKind,
        open: impl FnOnce(bool) -> io::Result<(T, u16, u32)>,
    ) -> io::Result<Attached<T>> {
        let active = self.active.as_mut().ok_or(io::ErrorKind::NotConnected)?;
        let output = active.lease.attach_output(&mut self.source, kind, open)?;
        #[cfg(target_os = "windows")]
        self.source.poll(|_, _| {})?;
        let attached = Self::attached(&self.source, &active.device, output)?;
        active.device.clone_from(&attached.device);
        Ok(attached)
    }

    pub fn frequency(&mut self, elapsed: Duration) -> Option<u32> {
        let active = self.active.as_ref()?;
        self.source
            .take_update_count(&active.device.id)
            .map(|count| (f64::from(count.get()) / elapsed.as_secs_f64()).round() as u32)
    }

    pub fn feedback(&mut self, motors: [u8; 2], color: Option<[u8; 3]>) {
        let Some(active) = self.active.as_mut() else {
            return;
        };
        let id = &active.device.id;
        let now = Instant::now();
        let refresh = (motors != [0; 2]).then_some(Duration::from_secs(2));
        active
            .motors
            .update(motors, now, refresh, || self.source.rumble(id, motors));
        if let Some(rgb) = color {
            active
                .color
                .update(color, now, None, || self.source.set_led(id, rgb));
        }
    }

    pub fn stop_feedback(&mut self) {
        if let Some(active) = self.active.as_mut() {
            let _ = self.source.rumble(&active.device.id, [0; 2]);
            active.motors = Default::default();
            active.color = Default::default();
        }
    }

    pub fn release(&mut self) -> io::Result<()> {
        self.stop_feedback();
        self.active
            .take()
            .map_or(Ok(()), |mut active| active.lease.release())
    }

    pub fn candidate(
        &mut self,
        mapped: &BTreeMap<String, RememberedDevice>,
        _owned: &[String],
        attempted: &BTreeMap<String, u64>,
        eligible: impl Fn(&DeviceInfo) -> bool,
    ) -> Option<DeviceInfo> {
        // SDL 清单读取失败时，Windows 仍可通过实体接口恢复已隔离的 XUSB 手柄。
        if !self.inventory.failed
            && let Some(device) = self
                .source
                .devices()
                .filter(|device| {
                    device.can_takeover
                        && eligible(device)
                        && find_by_path(mapped, &device.id).is_some()
                        && find_by_path(attempted, &device.id).is_none()
                })
                .min_by_key(|device| &device.id)
        {
            return Some(device.clone());
        }
        #[cfg(target_os = "windows")]
        {
            let now = Instant::now();
            if self.next_recovery.is_some_and(|next| now < next) {
                return None;
            }
            self.next_recovery = Some(now + Duration::from_millis(500));
            for (id, remembered) in mapped
                .iter()
                .filter(|(id, _)| self.source.device(id).is_none())
            {
                let completed = find_by_path(attempted, id).map_or(0, |(_, time)| *time);
                if let Some(device) = hiding::recoverable_device(id, remembered, completed, _owned)
                    && eligible(&device)
                {
                    return Some(device);
                }
            }
        }
        None
    }
}

#[cfg(test)]
#[path = "../tests/src/gamepad_test.rs"]
mod tests;
