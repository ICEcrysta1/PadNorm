//! Xbox 连接入口；USB/XUSB 接管、实体输入和虚拟输出分别由子模块负责。

mod native;
mod physical;
mod usb;

use super::InputReport;
pub(crate) use usb::{Passthrough, discover};
