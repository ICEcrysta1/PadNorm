//! 所选 Xbox 实体的 XUSB 连接与传输。

use crate::mapping::gamepad::reports::xbox::InputReport;

mod physical;
pub(in crate::mapping::gamepad) mod xusb;
pub(in crate::mapping::gamepad) use physical::Physical;
