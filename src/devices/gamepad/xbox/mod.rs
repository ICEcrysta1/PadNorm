//! Xbox 厂商入口；各型号复用 Xbox 报告和 XUSB 生命周期。

#[allow(clippy::module_inception)]
pub mod xbox;
pub mod xbox_360;

pub use xbox::InputReport;
#[cfg(windows)]
pub(crate) use xbox::{Passthrough, discover};
