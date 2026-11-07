//! DualSense映射模块入口，按键、配置、报告执行和触摸板分别由所属模块维护。

mod buttons;
mod mapper;
mod profile;
mod touchpad;

pub(crate) use buttons::Button;
pub(crate) use mapper::Mapper;
pub(crate) use profile::Profile;
pub(crate) use touchpad::{TouchpadAction, TouchpadConfig, TouchpadSide};
