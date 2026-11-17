//! DualSense 经典蓝牙 HID：身份、完整报告初始化、输入与反馈转换及 feature/CRC。

use std::{collections::BTreeMap, io, sync::Mutex};

use hidapi::{BusType, DeviceInfo};

use super::{
    InputReport,
    physical::{HidControl, PhysicalControl},
};
use crate::devices::gamepad::{
    BackendDefinition, DEVICES, DeviceDefinition, DeviceInstance, Transport,
};

// 蓝牙来源使用内置虚拟 USB 布局，端点按 1ms 轮询。
pub(super) const VIRTUAL_ENDPOINT: (u32, u8) = (2, 1);

pub(super) fn initialize(control: &Mutex<PhysicalControl>) -> io::Result<()> {
    // 读取固件 feature 启用完整报告，随后再创建虚拟设备并清空输入队列。
    let mut firmware = [0; 64];
    firmware[0] = 0x20;
    control
        .lock()
        .map_err(|_| io::Error::other(i18n!(err_device_bluetooth_report)))?
        .get_feature_report(&mut firmware)?;
    Ok(())
}

/// 蓝牙专有的报告长度和反馈序号；底层 HID 请求由共用 I/O 执行。
#[derive(Clone)]
pub(super) struct Control {
    feature_lengths: BTreeMap<u8, usize>,
    output_length: usize,
    sequence: u8,
}

impl Control {
    pub(super) fn from_descriptor(descriptor: &[u8]) -> io::Result<Self> {
        let (feature_lengths, output_length) = report_sizes(descriptor)?;
        Ok(Self {
            feature_lengths,
            output_length,
            sequence: 0,
        })
    }

    pub(super) fn write(&mut self, io: &HidControl, bytes: &[u8]) -> io::Result<usize> {
        let frame = encode_output(bytes, self.sequence)?;
        // HID WriteFile 缓冲按集合的最大输出长度填充，CRC 仍位于 78 字节帧末尾。
        let mut output = vec![0; self.output_length.max(frame.len())];
        output[..frame.len()].copy_from_slice(&frame);
        if io.write(&output)? != output.len() {
            return Err(io::Error::new(
                io::ErrorKind::WriteZero,
                i18n!(err_device_bluetooth_report),
            ));
        }
        self.sequence = self.sequence.wrapping_add(1) & 15;
        Ok(bytes.len())
    }

    pub(super) fn get_feature_report(
        &self,
        io: &HidControl,
        bytes: &mut [u8],
    ) -> io::Result<usize> {
        let id = *bytes
            .first()
            .ok_or_else(|| io::Error::other(i18n!(err_device_report_id)))?;
        let length = *self.feature_lengths.get(&id).ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::Unsupported,
                i18n!(err_device_bluetooth_report),
            )
        })?;
        let mut report = vec![0; length];
        report[0] = id;
        let received = io.get_feature_report(&mut report)?;
        if received != length
            || report[0] != id
            || (matches!(id, 0x05 | 0x09 | 0x20) && !check_crc(0xa3, &report))
        {
            return Err(invalid_report());
        }
        virtual_feature(&mut report);
        let copied = bytes.len().min(report.len());
        bytes[..copied].copy_from_slice(&report[..copied]);
        Ok(copied)
    }

    pub(super) fn send_feature_report(&self, io: &HidControl, bytes: &[u8]) -> io::Result<()> {
        let id = *bytes
            .first()
            .ok_or_else(|| io::Error::other(i18n!(err_device_report_id)))?;
        let length = *self.feature_lengths.get(&id).ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::Unsupported,
                i18n!(err_device_bluetooth_report),
            )
        })?;
        if length < 5 || bytes.len() > length {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                i18n!(err_device_bluetooth_report),
            ));
        }
        let mut report = vec![0; length];
        report[..bytes.len()].copy_from_slice(bytes);
        sign(0xa3, &mut report);
        io.send_feature_report(&report)
    }
}

pub(super) fn matches_hid(model: &DeviceDefinition, device: &DeviceInfo) -> bool {
    matches!(model.backend, BackendDefinition::DualSense(_))
        && matches!(device.bus_type(), BusType::Bluetooth)
        && device.vendor_id() == model.vendor_id
        && device.product_id() == model.product_id
        && device.usage_page() == 1
        && device.usage() == 5
}

pub(super) fn discover() -> io::Result<Vec<DeviceInstance>> {
    let api = hidapi::HidApi::new().map_err(io::Error::other)?;
    let mut devices = Vec::new();
    for info in api.device_list() {
        if let Some(model) = DEVICES
            .iter()
            .copied()
            .find(|model| matches_hid(model, info))
        {
            devices.push(DeviceInstance {
                id: info.path().to_str().map_err(io::Error::other)?.to_owned(),
                model,
                transport: Transport::Bluetooth,
            });
        }
    }
    Ok(devices)
}

fn invalid_report() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        i18n!(err_device_bluetooth_report),
    )
}

pub(super) fn decode_input(bytes: &[u8]) -> io::Result<InputReport> {
    if bytes.len() != 78 || bytes[0] != 0x31 || !check_crc(0xa1, bytes) {
        return Err(invalid_report());
    }
    // 两种传输共享63字节状态；仅替换传输包头，不重建序号、触点或时间戳。
    let mut report = [0; 64];
    report[0] = 1;
    report[1..].copy_from_slice(&bytes[2..65]);
    InputReport::from_bytes(report)
}

pub(super) fn encode_output(bytes: &[u8], sequence: u8) -> io::Result<[u8; 78]> {
    if !(48..=64).contains(&bytes.len()) || bytes[0] != 2 {
        return Err(invalid_report());
    }
    let mut report = [0; 78];
    report[0] = 0x31;
    report[1] = (sequence & 15) << 4;
    report[2] = 0x10;
    report[3..bytes.len() + 2].copy_from_slice(&bytes[1..]);
    sign(0xa2, &mut report);
    Ok(report)
}

fn crc32(seed: u8, bytes: &[u8]) -> u32 {
    let mut crc = u32::MAX;
    for byte in std::iter::once(&seed).chain(bytes) {
        crc ^= u32::from(*byte);
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xedb8_8320 & 0_u32.wrapping_sub(crc & 1));
        }
    }
    !crc
}

pub(super) fn check_crc(seed: u8, bytes: &[u8]) -> bool {
    let Some(offset) = bytes.len().checked_sub(4) else {
        return false;
    };
    crc32(seed, &bytes[..offset]) == u32::from_le_bytes(bytes[offset..].try_into().unwrap())
}

pub(super) fn sign(seed: u8, bytes: &mut [u8]) {
    let offset = bytes.len() - 4;
    let crc = crc32(seed, &bytes[..offset]);
    bytes[offset..].copy_from_slice(&crc.to_le_bytes());
}

pub(super) fn virtual_feature(report: &mut [u8]) {
    if report[0] == 0x09 {
        // 配对地址按小端存储；虚拟USB使用独立的本地单播地址，避免宿主将实体蓝牙当成同一USB设备。
        report[6] = (report[6] | 0x02) & 0xfe;
        report[1] ^= 0x80;
        sign(0xa3, report);
    }
}

/// 按实体描述符取得各feature的实际长度以及Windows要求的最大输出缓冲长度。
pub(super) fn report_sizes(descriptor: &[u8]) -> io::Result<(BTreeMap<u8, usize>, usize)> {
    let mut features = BTreeMap::<u8, usize>::new();
    let mut outputs = BTreeMap::<u8, usize>::new();
    let mut global = (0_u8, 0_usize, 0_usize);
    let mut stack = Vec::new();
    let mut index = 0;
    while index < descriptor.len() {
        let prefix = descriptor[index];
        index += 1;
        if prefix == 0xfe {
            let length = *descriptor.get(index).ok_or_else(invalid_report)? as usize;
            index += 2 + length;
            if index > descriptor.len() {
                return Err(invalid_report());
            }
            continue;
        }
        let length = match prefix & 3 {
            3 => 4,
            value => value as usize,
        };
        let data = descriptor
            .get(index..index + length)
            .ok_or_else(invalid_report)?;
        let value = data
            .iter()
            .enumerate()
            .fold(0_usize, |value, (shift, byte)| {
                value | (usize::from(*byte) << (shift * 8))
            });
        index += length;
        match prefix & 0xfc {
            0x74 => global.1 = value,
            0x84 => global.0 = u8::try_from(value).map_err(|_| invalid_report())?,
            0x94 => global.2 = value,
            0xa4 => stack.push(global),
            0xb4 => global = stack.pop().ok_or_else(invalid_report)?,
            0x90 | 0xb0 => {
                let counts = if prefix & 0xfc == 0x90 {
                    &mut outputs
                } else {
                    &mut features
                };
                let bits = global.1.checked_mul(global.2).ok_or_else(invalid_report)?;
                let entry = counts.entry(global.0).or_default();
                *entry = entry
                    .checked_add(bits)
                    .filter(|bits| *bits <= 65535 * 8)
                    .ok_or_else(invalid_report)?;
            }
            _ => {}
        }
    }
    for size in features.values_mut().chain(outputs.values_mut()) {
        *size = size.div_ceil(8) + 1;
    }
    let output = outputs.values().copied().max().ok_or_else(invalid_report)?;
    Ok((features, output))
}

#[cfg(test)]
#[path = "../../../../../../tests/src/devices/gamepad/sony/dualsense/connect/bluetooth_test.rs"]
mod tests;
