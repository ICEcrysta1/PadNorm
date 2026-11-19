//! XUSB 接口枚举、实体 USB 祖先检查和 Xbox 360 型号识别。

use super::{
    DeviceInstance,
    windows::{check_config, device_instance_id, interface_instance, interfaces},
};
use crate::mapping::gamepad::device::{
    Transport,
    models::{DEVICES, DeviceDefinition},
};
use crate::mapping::gamepad::transport::xbox::xusb::Handle;
use std::io;
use windows_sys::{
    Win32::Devices::DeviceAndDriverInstallation::{CM_Get_Parent, CM_Locate_DevNodeW, CR_SUCCESS},
    core::GUID,
};

const XUSB_INTERFACE: GUID = GUID::from_u128(0xec87f1e3_c13b_4100_b5f7_8b84d54260cb);

pub(in crate::mapping::gamepad) struct SelectedDevice {
    pub path: String,
    pub instance_id: String,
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
            devices.push(DeviceInstance::new(device.path, model, Transport::Usb)?);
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
        match device.matches(model.vendor_id, model.product_id) {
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
