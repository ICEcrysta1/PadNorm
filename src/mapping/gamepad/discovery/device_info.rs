//! 已发现实体的标识、连接类型和抽象输入能力。

use crate::mapping::gamepad::device::models::DeviceDefinition;
use crate::mapping::gamepad::device::models::InputCapabilities;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Connection {
    Wired,
    Wireless,
    Unknown,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct DeviceInfo {
    /// 已定位的实体以 Windows 接口路径标识，其余设备使用 SDL 连接 ID。
    pub id: String,
    pub arrival: u64,
    pub can_takeover: bool,
    pub name: String,
    pub model: Option<&'static DeviceDefinition>,
    pub connection: Connection,
    pub capabilities: InputCapabilities,
}
