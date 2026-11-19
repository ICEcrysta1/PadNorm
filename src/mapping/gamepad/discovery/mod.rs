//! 用 SDL 已识别的设备信息关联内置型号配置。

use sdl3_sys::gamepad::{SDL_GAMEPAD_TYPE_XBOX360, SDL_GamepadType};

use super::device::models::{self, DeviceDefinition};

pub(super) mod windows;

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
