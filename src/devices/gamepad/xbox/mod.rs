//! Xbox 厂商入口；各型号复用 Xbox 报告和 XUSB 生命周期。

#[allow(clippy::module_inception)]
pub mod xbox;
pub mod xbox_360;

pub use xbox::InputReport;
pub(crate) use xbox::{BUTTONS, TRIGGER_THRESHOLD};
#[cfg(windows)]
pub(crate) use xbox::{Passthrough, discover};
#[cfg(test)]
pub(crate) use xbox::{decode_i16, encode_position};
