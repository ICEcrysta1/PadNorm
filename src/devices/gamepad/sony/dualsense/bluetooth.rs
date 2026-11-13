//! DualSense 经典蓝牙 HID：设备识别、报告转换及 CRC，不管理虚拟 USB 生命周期。

use std::{collections::BTreeMap, io};

use hidapi::{BusType, DeviceInfo};

use super::InputReport;
use crate::devices::gamepad::{
    BackendDefinition, DEVICES, DeviceDefinition, DeviceInstance, Transport,
};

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
mod tests {
    use super::*;

    #[test]
    fn bluetooth_input_preserves_common_state_and_rejects_corruption() {
        let mut bytes = [0; 78];
        bytes[0] = 0x31;
        for (index, byte) in bytes[2..65].iter_mut().enumerate() {
            *byte = index as u8;
        }
        sign(0xa1, &mut bytes);
        let input = decode_input(&bytes).unwrap();
        assert_eq!(&input.as_bytes()[1..], &bytes[2..65]);
        bytes[10] ^= 0x80;
        assert!(decode_input(&bytes).is_err());
        bytes[0] = 1;
        sign(0xa1, &mut bytes);
        assert!(decode_input(&bytes).is_err());
        assert!(decode_input(&bytes[..64]).is_err());
    }

    #[test]
    fn feedback_wraps_usb_payload_and_signs_the_bluetooth_frame() {
        let mut usb = [0; 64];
        usb[0] = 2;
        usb[1] = 3;
        usb[3] = 0x42;
        let output = encode_output(&usb, 17).unwrap();
        assert_eq!(&output[..3], &[0x31, 0x10, 0x10]);
        assert_eq!(&output[3..66], &usb[1..]);
        assert!(check_crc(0xa2, &output));
        assert!(!check_crc(0xa1, &output));
        // 独立已知CRC向量，避免编解码共用错误的算法却互相通过。
        assert_eq!(crc32(b'1', b"23456789"), 0xcbf4_3926);
    }

    #[test]
    fn virtual_pairing_address_is_distinct_and_keeps_other_feature_data() {
        let mut report = [0; 20];
        report[0] = 9;
        report[1..7].copy_from_slice(&[0x2e, 0xce, 0x3f, 0x3a, 0x47, 0xe8]);
        report[7..16].fill(0x42);
        sign(0xa3, &mut report);
        let original = report;
        virtual_feature(&mut report);
        assert_ne!(&report[1..7], &original[1..7]);
        assert_eq!(report[6] & 3, 2);
        assert_eq!(&report[7..16], &original[7..16]);
        assert!(check_crc(0xa3, &report));
        let mut firmware = [0; 64];
        firmware[0] = 0x20;
        let original = firmware;
        virtual_feature(&mut firmware);
        assert_eq!(firmware, original);
    }

    #[test]
    fn feature_sizes_keep_report_ids_and_global_push_pop() {
        let descriptor = [
            0x85, 9, 0x75, 8, 0x95, 19, 0xb1, 2, 0xa4, 0x85, 0x20, 0x95, 63, 0xb1, 2, 0xb4, 0x85,
            0x31, 0x95, 77, 0x91, 2,
        ];
        let (features, output) = report_sizes(&descriptor).unwrap();
        assert_eq!(features[&9], 20);
        assert_eq!(features[&0x20], 64);
        assert_eq!(output, 78);
        assert!(report_sizes(&descriptor[..3]).is_err());
    }
}
