//! Xbox 的 USB/XUSB 发现、轮询读取和虚拟设备生命周期。

#[cfg(windows)]
mod native;
#[cfg(windows)]
mod physical;

#[cfg(windows)]
use super::InputReport;
#[cfg(windows)]
use crate::devices::gamepad::{DEVICES, DeviceDefinition, DeviceInstance, Transport};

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

/// 实体与虚拟设备分别持有句柄，不通过全局 XInput 槽位读回自己的输出。
#[cfg(windows)]
pub(crate) struct Passthrough {
    native: native::NativeDevice,
    physical: std::sync::Arc<physical::Physical>,
    hiding: crate::devices::gamepad::hiding::HidingLease,
    next_poll: std::time::Instant,
}

#[cfg(windows)]
impl Passthrough {
    pub(crate) fn open_path(
        library_path: impl AsRef<std::path::Path>,
        port: u16,
        model: &'static DeviceDefinition,
        path: &str,
    ) -> std::io::Result<Self> {
        use crate::devices::gamepad::hiding;
        crate::devices::gamepad::UsbIpServer::validate_port(port)?;
        let metadata = physical::discover(model)?
            .into_iter()
            .find(|device| device.path.eq_ignore_ascii_case(path))
            .ok_or_else(|| std::io::Error::other(i18n!(err_device_disconnected, model.name)))?;
        let (mut hiding, mut suspended) =
            hiding::activate(&metadata.instance_id, hiding::suspend_device)?;
        let initialized: std::io::Result<_> = (|| {
            // 实体暂时退出枚举后先创建虚拟输出，再恢复实体，避免实体占住首个 XInput 槽位。
            let native = native::NativeDevice::open(library_path.as_ref(), port, model)?;
            suspended.resume()?;
            let physical = std::sync::Arc::new(metadata.acquire()?);
            hiding.refresh()?;
            native.bind_physical(&physical)?;
            Ok((native, physical))
        })();
        drop(suspended);
        match initialized {
            Ok((native, physical)) => Ok(Self {
                native,
                physical,
                hiding,
                next_poll: std::time::Instant::now(),
            }),
            Err(error) => {
                if let Err(release_error) = hiding.release() {
                    return Err(std::io::Error::other(i18n!(
                        err_device_restore_after_error,
                        error = error,
                        release_error = release_error
                    )));
                }
                Err(error)
            }
        }
    }

    pub(crate) fn read(&mut self) -> std::io::Result<Option<InputReport>> {
        // XUSB 提供当前状态而非逐份 USB 报告；持续轮询也用于推进保持键的连发。
        std::thread::sleep(
            self.next_poll
                .saturating_duration_since(std::time::Instant::now()),
        );
        let report = self.physical.read()?;
        self.next_poll = std::time::Instant::now() + std::time::Duration::from_millis(1);
        Ok(report)
    }

    pub(crate) fn submit(&mut self, report: &InputReport) -> std::io::Result<()> {
        self.native.submit(report)
    }

    pub(crate) fn close(self) -> std::io::Result<()> {
        let Self {
            native,
            physical,
            mut hiding,
            ..
        } = self;
        drop(native);
        let stopped = physical.rumble(0, 0);
        drop(physical);
        let restored = hiding.release();
        match (stopped, restored) {
            (Ok(()), restored) => restored,
            (Err(error), Ok(())) => Err(error),
            (Err(error), Err(restore_error)) => Err(std::io::Error::other(i18n!(
                err_device_xbox_restore,
                error = error,
                restore_error = restore_error
            ))),
        }
    }
}
