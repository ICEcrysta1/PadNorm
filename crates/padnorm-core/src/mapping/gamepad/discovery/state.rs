//! 已发现实体的标识、连接类型和抽象输入能力。

use crate::mapping::gamepad::device::models::DeviceDefinition;
use crate::mapping::gamepad::device::models::InputCapabilities;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Connection {
    Wired,
    Wireless,
    Unknown,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DeviceInfo {
    /// 已定位的实体使用系统接口路径标识，其余设备使用 SDL 连接 ID。
    pub id: String,
    pub arrival: u64,
    pub can_takeover: bool,
    pub name: String,
    /// SDL 模式选定的映射配置。
    pub model: &'static DeviceDefinition,
    pub connection: Connection,
    pub capabilities: InputCapabilities,
}
