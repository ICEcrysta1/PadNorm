//! Xbox映射模块入口，按键、配置和报告执行分别由所属模块维护。

mod buttons;
mod mapper;
mod profile;

pub(crate) use buttons::Button;
pub(crate) use mapper::Mapper;
pub(crate) use profile::Profile;
