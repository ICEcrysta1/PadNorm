//! DualSense共用输入状态，兼容64字节USB布局，不重建序号、时间戳或触点ID。

use std::io;

/// DualSense 和 Edge 的完整 USB 输入报告，包含报告 ID。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct InputReport([u8; 64]);

impl InputReport {
    /// 仅接收 USB 扩展报告；蓝牙报文不能按 USB 布局解释。
    pub fn from_bytes(bytes: [u8; 64]) -> io::Result<Self> {
        if bytes[0] != 0x01 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                i18n!(err_device_dualsense_report),
            ));
        }
        Ok(Self(bytes))
    }

    /// 完整 64 字节；未参与映射的字段保持原始值。
    pub fn as_bytes(&self) -> &[u8; 64] {
        &self.0
    }

    /// 仅供报告字段所属模块及映射处理使用，不重新生成时间戳和触点信息。
    pub(crate) fn as_bytes_mut(&mut self) -> &mut [u8; 64] {
        &mut self.0
    }
}
