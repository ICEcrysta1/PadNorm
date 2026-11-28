//! DualSense 蓝牙报告封装、Feature 帧与校验。

use crate::mapping::gamepad::DeviceError;
use std::collections::BTreeMap;
use std::io;

use super::HidDevice;
use super::Report;

/// 蓝牙专有的报告长度和反馈序号；底层 HID 请求由共用 I/O 执行。
pub(super) struct Control {
    feature_lengths: BTreeMap<u8, usize>,
    feature_cache: BTreeMap<u8, Vec<u8>>,
    output_length: usize,
    sequence: u8,
    /// 输出缓冲按最大输出长度复用，不在每份报告写出时重新分配。
    output: Vec<u8>,
}

impl Control {
    pub(super) fn from_descriptor(
        descriptor: &[u8],
        mut read: impl FnMut(&mut [u8]) -> io::Result<usize>,
    ) -> io::Result<Self> {
        let (feature_lengths, output_length) = report_sizes(descriptor)?;
        let mut control = Self {
            feature_lengths,
            feature_cache: BTreeMap::new(),
            output_length,
            sequence: 0,
            output: Vec::new(),
        };
        // 固件查询可开启增强报告。挂载前预读静态 Feature，避免宿主探测时等待蓝牙往返。
        for id in [0x20, 0x09, 0x05] {
            if let Ok(report) = control.read_feature(id, &mut read) {
                control.feature_cache.insert(id, report);
            }
        }
        Ok(control)
    }

    pub(super) fn write(&mut self, io: &HidDevice, bytes: &[u8]) -> io::Result<usize> {
        let frame = encode_output(bytes, self.sequence)?;
        // Windows HID 输出缓冲按集合的最大输出长度填充，CRC 仍位于 78 字节帧末尾。
        self.output.clear();
        self.output.resize(self.output_length.max(frame.len()), 0);
        self.output[..frame.len()].copy_from_slice(&frame);
        if io.write(&self.output)? != self.output.len() {
            return Err(io::Error::new(
                io::ErrorKind::WriteZero,
                DeviceError::BluetoothReport,
            ));
        }
        self.sequence = self.sequence.wrapping_add(1) & 15;
        Ok(bytes.len())
    }

    pub(super) fn get_feature_report(
        &self,
        bytes: &mut [u8],
        read: impl FnOnce(&mut [u8]) -> io::Result<usize>,
    ) -> io::Result<usize> {
        let id = *bytes
            .first()
            .ok_or_else(|| io::Error::other(DeviceError::ReportId))?;
        let uncached;
        let report = if let Some(cached) = self.feature_cache.get(&id) {
            cached
        } else {
            uncached = self.read_feature(id, read)?;
            &uncached
        };
        let copied = bytes.len().min(report.len());
        bytes[..copied].copy_from_slice(&report[..copied]);
        Ok(copied)
    }

    fn read_feature(
        &self,
        id: u8,
        read: impl FnOnce(&mut [u8]) -> io::Result<usize>,
    ) -> io::Result<Vec<u8>> {
        let length = *self.feature_lengths.get(&id).ok_or_else(|| {
            io::Error::new(io::ErrorKind::Unsupported, DeviceError::BluetoothReport)
        })?;
        let mut report = vec![0; length];
        report[0] = id;
        let received = read(&mut report)?;
        if received != length
            || report[0] != id
            || (id == 0x09 && length < 11)
            || (matches!(id, 0x05 | 0x09 | 0x20) && !check_crc(0xa3, &report))
        {
            return Err(invalid_report());
        }
        virtual_feature(&mut report);
        Ok(report)
    }

    pub(super) fn send_feature_report(
        &mut self,
        bytes: &[u8],
        send: impl FnOnce(&[u8]) -> io::Result<()>,
    ) -> io::Result<()> {
        let id = *bytes
            .first()
            .ok_or_else(|| io::Error::other(DeviceError::ReportId))?;
        // 有线宿主要求关闭蓝牙时，由虚拟 USB 端确认，保留它依赖的实体连接。
        if bytes.len() == 48 && bytes.starts_with(&[0x08, 0x02]) {
            return Ok(());
        }
        let length = *self.feature_lengths.get(&id).ok_or_else(|| {
            io::Error::new(io::ErrorKind::Unsupported, DeviceError::BluetoothReport)
        })?;
        if length < 5 || bytes.len() > length {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                DeviceError::BluetoothReport,
            ));
        }
        let mut report = vec![0; length];
        report[..bytes.len()].copy_from_slice(bytes);
        // HID SET_REPORT 与设备返回的 Feature DATA 使用不同事务头。
        sign(0x53, &mut report);
        send(&report)?;
        self.feature_cache.remove(&id);
        Ok(())
    }
}

fn invalid_report() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, DeviceError::BluetoothReport)
}

pub(super) fn decode_input(bytes: &[u8]) -> Option<Report> {
    // 短报告和损坏的报告都无法用于映射，丢弃单帧后继续读取。
    if bytes.len() != 78 || bytes[0] != 0x31 || !check_crc(0xa1, bytes) {
        return None;
    }
    // 两种传输共享 63 字节状态，保留序号、触点和时间戳。
    let mut report = [0; 64];
    report[0] = 1;
    report[1..].copy_from_slice(&bytes[2..65]);
    // 报告的连接状态应与虚拟 USB 传输一致，保留耳机等其他状态位。
    report[54] |= 0x08;
    Report::from_bytes(report).ok()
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

/// 反射多项式 0xEDB88320 的逐字节查表；千赫兹级报告率下避免逐位迭代。
const CRC_TABLE: [u32; 256] = {
    let mut table = [0; 256];
    let mut index = 0;
    while index < 256 {
        let mut crc = index as u32;
        let mut bit = 0;
        while bit < 8 {
            crc = (crc >> 1) ^ (0xedb8_8320 & 0_u32.wrapping_sub(crc & 1));
            bit += 1;
        }
        table[index] = crc;
        index += 1;
    }
    table
};

fn crc32(seed: u8, bytes: &[u8]) -> u32 {
    let mut crc = u32::MAX;
    for byte in std::iter::once(&seed).chain(bytes) {
        crc = (crc >> 8) ^ CRC_TABLE[((crc ^ u32::from(*byte)) & 0xff) as usize];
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
#[path = "../../../../../tests/src/mapping/gamepad/device/sdl_hid/bluetooth_test.rs"]
mod tests;
