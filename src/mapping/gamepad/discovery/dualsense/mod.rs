//! DualSense USB 和蓝牙的枚举、识别与实体连接。

use hidapi::{BusType, DeviceInfo, HidApi};
use std::{ffi::CString, io};

use super::{DeviceInstance, windows::interface_instance};
use crate::mapping::gamepad::{
    device::{
        Transport,
        models::{BackendDefinition, DEVICES, DeviceDefinition},
    },
    reports::dualsense::InputReport,
};

mod bluetooth;
mod physical;

pub(in crate::mapping::gamepad) use physical::{Physical, PhysicalControl};

fn transport(model: &DeviceDefinition, device: &DeviceInfo) -> Option<Transport> {
    if !matches!(model.backend, BackendDefinition::DualSense(_))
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
                devices.push(DeviceInstance {
                    id: info.path().to_str().map_err(io::Error::other)?.to_owned(),
                    model,
                    transport: connection,
                });
            }
        }
    }
    Ok(devices)
}

pub(in crate::mapping::gamepad) struct SelectedDevice {
    path: CString,
    pub instance_id: String,
    pub transport: Transport,
    descriptor: Vec<u8>,
    bluetooth: Option<bluetooth::Control>,
}

impl SelectedDevice {
    pub(in crate::mapping::gamepad) fn open(self) -> io::Result<(Physical, Vec<u8>)> {
        let physical =
            Physical::open(&self.path, self.transport, self.instance_id, self.bluetooth)?;
        if self.transport == Transport::Bluetooth {
            bluetooth::initialize(&physical.control)?;
        }
        Ok((physical, self.descriptor))
    }
}

pub(in crate::mapping::gamepad) fn select(
    model: &DeviceDefinition,
    selected_path: Option<&str>,
) -> io::Result<SelectedDevice> {
    let api = HidApi::new().map_err(io::Error::other)?;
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
    let reader = api.open_path(path).map_err(io::Error::other)?;
    let mut descriptor = vec![0; 4096];
    let size = reader
        .get_report_descriptor(&mut descriptor)
        .map_err(io::Error::other)?;
    if size == 0 || size == descriptor.len() {
        return Err(io::Error::other(i18n!(err_device_hid_descriptor)));
    }
    descriptor.truncate(size);
    let bluetooth = if *transport == Transport::Bluetooth {
        let control = bluetooth::Control::from_descriptor(&descriptor)?;
        // 蓝牙描述符不能用作虚拟 USB 布局；空描述符选择对应型号的内置布局。
        descriptor.clear();
        Some(control)
    } else {
        None
    };
    let instance_id = interface_instance(path.to_str().map_err(io::Error::other)?)?;
    Ok(SelectedDevice {
        path: (*path).to_owned(),
        instance_id,
        transport: *transport,
        descriptor,
        bluetooth,
    })
}
