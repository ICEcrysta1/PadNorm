//! 用 SDL 已识别的设备信息关联内置型号配置。

use sdl3_sys::gamepad::SDL_GAMEPAD_TYPE_XBOX360;
use sdl3_sys::gamepad::SDL_GamepadType;

use super::device::models;
use super::device::models::DeviceDefinition;
use super::device::models::InputCapabilities;

pub(super) mod windows;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Connection {
    Wired,
    Wireless,
    Unknown,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct DeviceInfo {
    /// 已定位的实体以 Windows 接口路径标识，其余设备使用 SDL 连接 ID。
    pub id: String,
    pub arrival: u64,
    pub can_takeover: bool,
    pub name: String,
    pub model: Option<&'static DeviceDefinition>,
    pub connection: Connection,
    pub capabilities: InputCapabilities,
}

pub(super) fn model(
    vendor: u16,
    product: u16,
    kind: SDL_GamepadType,
) -> Option<&'static DeviceDefinition> {
    let id = match (vendor, product) {
        (0x054c, 0x0ce6) => "dualsense_5",
        (0x054c, 0x0df2) => "dualsense_edge",
        (0x045e, 0x028e | 0x0719) => "xbox_360",
        _ if kind == SDL_GAMEPAD_TYPE_XBOX360 => "xbox_360",
        _ => return None,
    };
    models::find(id)
}
