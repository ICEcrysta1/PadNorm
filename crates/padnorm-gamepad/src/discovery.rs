//! 已发现实体的标识、连接类型和抽象输入能力。

use serde::Deserialize;
use serde::Serialize;

use crate::models::DeviceDefinition;
use crate::models::InputCapabilities;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Battery {
    Unknown,
    NoBattery,
    Percent(u8),
    Estimated(u8),
    UnknownLevel,
}

impl Battery {
    pub fn with_previous(self, previous: Self) -> Self {
        match self {
            Self::Unknown => previous,
            reading => reading,
        }
    }
}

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
    /// 输入模式选定的映射配置。
    pub model: &'static DeviceDefinition,
    pub connection: Connection,
    pub capabilities: InputCapabilities,
}

/// 仅在首帧转发成功后记录。重连前的输入类型用于选配置，实际连接仍由 SDL 确认。
#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
pub struct RememberedDevice {
    pub name: String,
    pub model: String,
    pub targets: Vec<String>,
}
