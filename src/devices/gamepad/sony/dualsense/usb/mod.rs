//! 标准 DualSense 与 Edge 的 USB 身份与端点参数；读写和生命周期由家族总控管理。

/// DualSense 原始 USB 后端参数；不要求其他协议提供无意义的 HID 参数。
#[derive(Debug)]
pub(crate) struct DualSenseUsb {
    pub interface: &'static str,
    pub raw_create_symbol: &'static [u8],
    pub usb_speed: u32,
    pub usb_interval: u8,
}

#[cfg(windows)]
use crate::devices::gamepad::{
    BackendDefinition, DEVICES, DeviceDefinition, DeviceInstance, Transport,
};

/// 自动发现与接管复用同一身份条件，避免把本程序的虚拟接口识别成实体设备。
#[cfg(windows)]
pub(super) fn matches_hid(model: &DeviceDefinition, device: &hidapi::DeviceInfo) -> bool {
    let BackendDefinition::DualSense(usb) = &model.backend else {
        return false;
    };
    device.vendor_id() == model.vendor_id
        && device.product_id() == model.product_id
        && device.usage_page() == 1
        && device.usage() == 5
        && device
            .path()
            .to_string_lossy()
            .to_ascii_lowercase()
            .contains(usb.interface)
}

#[cfg(windows)]
pub(crate) fn discover() -> std::io::Result<Vec<DeviceInstance>> {
    let api = hidapi::HidApi::new().map_err(std::io::Error::other)?;
    let mut devices = Vec::new();
    for info in api.device_list() {
        if let Some(model) = DEVICES
            .iter()
            .copied()
            .find(|model| matches_hid(model, info))
        {
            devices.push(DeviceInstance {
                id: info
                    .path()
                    .to_str()
                    .map_err(std::io::Error::other)?
                    .to_owned(),
                model,
                transport: Transport::Usb,
            });
        }
    }
    Ok(devices)
}
