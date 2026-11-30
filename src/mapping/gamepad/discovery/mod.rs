//! 发现快照与 Windows 实体查询入口。

mod device_info;
pub(super) mod windows;

pub(crate) use device_info::Connection;
pub(crate) use device_info::DeviceInfo;
