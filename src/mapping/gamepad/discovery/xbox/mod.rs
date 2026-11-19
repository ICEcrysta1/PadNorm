//! XUSB 接口枚举、实体 USB 祖先检查和 Xbox 360 型号识别。

use super::{
    DeviceInstance,
    windows::{check_config, device_instance_id, interface_instance, interfaces},
};
use crate::mapping::gamepad::device::{
    Transport,
    models::{DEVICES, DeviceDefinition},
};
use crate::mapping::gamepad::reports::xbox::InputReport;
use std::{
    io,
    time::{Duration, Instant},
};
use windows_sys::{
    Win32::Devices::DeviceAndDriverInstallation::{CM_Get_Parent, CM_Locate_DevNodeW, CR_SUCCESS},
    core::GUID,
};

mod physical;
mod xusb;

pub(in crate::mapping::gamepad) use physical::Physical;
use xusb::{Handle, REQUEST};

const XUSB_INTERFACE: GUID = GUID::from_u128(0xec87f1e3_c13b_4100_b5f7_8b84d54260cb);
const GET_INFORMATION: u32 = 0x8000_6000;
const GET_CAPABILITIES: u32 = 0x8000_e004;

pub(in crate::mapping::gamepad) struct SelectedDevice {
    path: String,
    pub instance_id: String,
}

impl SelectedDevice {
    pub(in crate::mapping::gamepad) fn open(
        &self,
        model: &DeviceDefinition,
    ) -> io::Result<Physical> {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            // 设备重新启用时，接口出现和首份可读状态可能不在同一时刻。
            let opened = (|| {
                let handle = Handle::open(&self.path)?;
                if !matches_model(&handle, model)? {
                    return Err(io::Error::other(i18n!(err_device_xusb_model, model.name)));
                }
                let physical = Physical::new(handle);
                physical.read()?;
                Ok(physical)
            })();
            match opened {
                Ok(physical) => return Ok(physical),
                Err(error)
                    if Instant::now() < deadline
                        && matches!(error.raw_os_error(), Some(2 | 3 | 32 | 433 | 1167 | 1168)) =>
                {
                    std::thread::sleep(Duration::from_millis(50));
                }
                Err(error) => return Err(error),
            }
        }
    }
}

pub(in crate::mapping::gamepad) fn select(
    model: &'static DeviceDefinition,
    path: &str,
) -> io::Result<SelectedDevice> {
    scan(model)?
        .into_iter()
        .find(|device| device.path.eq_ignore_ascii_case(path))
        .ok_or_else(|| io::Error::other(i18n!(err_device_disconnected, model.name)))
}

pub(super) fn discover() -> std::io::Result<Vec<DeviceInstance>> {
    let mut devices = Vec::new();
    for model in DEVICES.iter().copied().filter(|model| model.is_xbox()) {
        for device in scan(model)? {
            devices.push(DeviceInstance {
                id: device.path,
                model,
                transport: Transport::Usb,
            });
        }
    }
    Ok(devices)
}

fn scan(model: &'static DeviceDefinition) -> io::Result<Vec<SelectedDevice>> {
    let paths = interfaces(&XUSB_INTERFACE, None)?;
    let mut devices = Vec::new();
    for path in paths {
        let instance_id =
            interface_instance(&path).map_err(|_| io::Error::other(i18n!(err_device_xusb_path)))?;
        match physical_usb(&instance_id) {
            Ok(true) => {}
            Ok(false) => continue,
            Err(error) if unavailable(&error) => continue,
            Err(error) => return Err(error),
        }
        let device = match Handle::open(&path) {
            Ok(device) => device,
            // 热拔出与其它程序独占时暂不发布，下一轮发现会重试。
            Err(error) if unavailable(&error) => continue,
            Err(error) => return Err(error),
        };
        match matches_model(&device, model) {
            Ok(true) => devices.push(SelectedDevice { path, instance_id }),
            Ok(false) => {}
            // 其它 XUSB 协议不支持本型号请求；不影响已支持设备的发现。
            Err(error)
                if unavailable(&error)
                    || matches!(error.raw_os_error(), Some(1 | 50 | 87 | 122)) => {}
            Err(error) => return Err(error),
        }
    }
    Ok(devices)
}

fn matches_model(handle: &Handle, model: &DeviceDefinition) -> io::Result<bool> {
    let mut information = [0u8; 12];
    let length = handle.ioctl(GET_INFORMATION, &[], &mut information)?;
    if length != information.len() {
        return Ok(false);
    }
    if u16::from_le_bytes([information[8], information[9]]) != model.vendor_id
        || u16::from_le_bytes([information[10], information[11]]) != model.product_id
    {
        return Ok(false);
    }
    let mut capabilities = [0u8; 24];
    let length = handle.ioctl(GET_CAPABILITIES, &REQUEST, &mut capabilities)?;
    Ok(length == capabilities.len() && capabilities[3] == 1)
}

/// 真实 USB 根集线器必须归属于 PCI 主控制器；软件总线与 USB/IP 不满足此关系。
fn physical_usb(instance_id: &str) -> io::Result<bool> {
    let instance: Vec<u16> = instance_id.encode_utf16().chain(Some(0)).collect();
    let mut node = 0;
    check_config(unsafe { CM_Locate_DevNodeW(&mut node, instance.as_ptr(), 0) })?;
    let mut root_hub = false;
    loop {
        let id = device_instance_id(node)?.to_ascii_uppercase();
        if id.contains("USBIP") {
            return Ok(false);
        }
        root_hub |= id.starts_with("USB\\ROOT_HUB");
        if id.starts_with("PCI\\") {
            return Ok(root_hub);
        }
        let mut parent = 0;
        if unsafe { CM_Get_Parent(&mut parent, node, 0) } != CR_SUCCESS {
            return Ok(false);
        }
        node = parent;
    }
}

fn unavailable(error: &io::Error) -> bool {
    matches!(error.raw_os_error(), Some(2 | 3 | 5 | 6 | 32 | 433 | 1167))
}
