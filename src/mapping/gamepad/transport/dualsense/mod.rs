//! 已选 DualSense 的 USB/蓝牙连接、报告读取与反馈。

use hidapi::HidApi;
use std::{ffi::CString, io};

use crate::mapping::gamepad::{
    device::{Transport, models::DeviceDefinition},
    discovery::{dualsense, windows::interface_instance},
    reports::dualsense::InputReport,
};

mod bluetooth;
mod physical;
pub(in crate::mapping::gamepad) use physical::Physical;

pub(in crate::mapping::gamepad) struct PreparedDevice {
    path: CString,
    pub instance_id: String,
    pub transport: Transport,
    descriptor: Vec<u8>,
    bluetooth: Option<bluetooth::Control>,
}

impl PreparedDevice {
    pub(in crate::mapping::gamepad) fn select(
        model: &DeviceDefinition,
        selected_path: Option<&str>,
    ) -> io::Result<Self> {
        let api = HidApi::new().map_err(io::Error::other)?;
        let (path, transport) = dualsense::select(&api, model, selected_path)?;
        let reader = api.open_path(path).map_err(io::Error::other)?;
        let mut descriptor = vec![0; 4096];
        let size = reader
            .get_report_descriptor(&mut descriptor)
            .map_err(io::Error::other)?;
        if size == 0 || size == descriptor.len() {
            return Err(io::Error::other(i18n!(err_device_hid_descriptor)));
        }
        descriptor.truncate(size);
        let bluetooth = if transport == Transport::Bluetooth {
            let control = bluetooth::Control::from_descriptor(&descriptor)?;
            // 蓝牙描述符不能用作虚拟 USB 布局；空描述符选择对应型号的内置布局。
            descriptor.clear();
            Some(control)
        } else {
            None
        };
        let instance_id = interface_instance(path.to_str().map_err(io::Error::other)?)?;
        Ok(Self {
            path: path.to_owned(),
            instance_id,
            transport,
            descriptor,
            bluetooth,
        })
    }

    pub(in crate::mapping::gamepad) fn open(self) -> io::Result<(Physical, Vec<u8>)> {
        let physical =
            Physical::open(&self.path, self.transport, self.instance_id, self.bluetooth)?;
        if self.transport == Transport::Bluetooth {
            bluetooth::initialize(&physical.control)?;
        }
        Ok((physical, self.descriptor))
    }
}
