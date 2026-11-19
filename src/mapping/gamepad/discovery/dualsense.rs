//! DualSense USB 和蓝牙的枚举和身份识别。

use hidapi::{BusType, DeviceInfo, HidApi};
use std::{ffi::CStr, io};

use super::DeviceInstance;
use crate::mapping::gamepad::device::{
    Transport,
    models::{DEVICES, DeviceDefinition},
};

fn transport(model: &DeviceDefinition, device: &DeviceInfo) -> Option<Transport> {
    if model.is_xbox()
        || device.vendor_id() != model.vendor_id
        || device.product_id() != model.product_id
        || device.usage_page() != 1
        || device.usage() != 5
    {
        return None;
    }
    if matches!(device.bus_type(), BusType::Bluetooth) {
        return Some(Transport::Bluetooth);
    }
    // USB 实体的游戏手柄接口为 MI_03，虚拟接口不参与接管。
    device
        .path()
        .to_string_lossy()
        .to_ascii_lowercase()
        .contains("&mi_03")
        .then_some(Transport::Usb)
}

pub(super) fn discover() -> io::Result<Vec<DeviceInstance>> {
    let api = HidApi::new().map_err(io::Error::other)?;
    let mut devices = Vec::new();
    for connection in [Transport::Usb, Transport::Bluetooth] {
        for info in api.device_list() {
            if let Some(model) = DEVICES
                .iter()
                .copied()
                .find(|model| transport(model, info) == Some(connection))
            {
                let id = info.path().to_str().map_err(io::Error::other)?.to_owned();
                devices.push(DeviceInstance::new(id, model, connection)?);
            }
        }
    }
    Ok(devices)
}

pub(in crate::mapping::gamepad) fn select<'a>(
    api: &'a HidApi,
    model: &DeviceDefinition,
    selected_path: Option<&str>,
) -> io::Result<(&'a CStr, Transport)> {
    let devices: Vec<_> = api
        .device_list()
        .filter(|device| {
            selected_path.is_none_or(|path| device.path().to_bytes() == path.as_bytes())
        })
        .filter_map(|device| transport(model, device).map(|connection| (device.path(), connection)))
        .collect();
    let [(path, transport)] = devices.as_slice() else {
        return Err(io::Error::other(i18n!(
            err_device_hid_count,
            model.name,
            devices.len()
        )));
    };
    Ok((path, *transport))
}
