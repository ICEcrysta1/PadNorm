//! 发现快照与 Windows 实体查询入口。

pub(super) mod native;
mod state;

pub(crate) use state::Connection;
pub(crate) use state::DeviceInfo;
