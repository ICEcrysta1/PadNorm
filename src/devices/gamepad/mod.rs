//! 手柄型号、实例身份及接管会话。

#[cfg(windows)]
pub(crate) mod hiding;
#[cfg(windows)]
mod session;
#[cfg(windows)]
pub(crate) use session::DeviceBackend;
#[cfg(windows)]
pub use session::DualSensePassthrough;

/// HID/XUSB 接口路径转换为统一大写的实例 ID；蓝牙内嵌服务 GUID 保留，只剥离末尾接口 GUID。
#[cfg(windows)]
pub(crate) fn interface_instance(path: &str) -> std::io::Result<String> {
    path.strip_prefix(r"\\?\")
        .and_then(|path| path.rsplit_once("#{"))
        .map(|(instance, _)| instance.replace('#', "\\").to_ascii_uppercase())
        .ok_or_else(|| std::io::Error::other(i18n!(err_device_hid_path)))
}

use crate::mapping::GamepadButton;

/// DualSense 原始 USB 后端参数；不要求其他协议提供无意义的 HID 参数。
#[derive(Debug)]
pub(crate) struct DualSenseUsb {
    pub raw_create_symbol: &'static [u8],
    pub usb_speed: u32,
    pub usb_interval: u8,
}

#[derive(Debug)]
pub(crate) enum BackendDefinition {
    DualSense(DualSenseUsb),
    Xbox360,
}

/// 设备型号、控件能力和原生输出所需的身份参数。
#[derive(Debug)]
pub(crate) struct DeviceDefinition {
    pub id: &'static str,
    pub name: &'static str,
    pub vendor_id: u16,
    pub product_id: u16,
    pub buttons: &'static [GamepadButton],
    pub backend: BackendDefinition,
    pub passthrough_supported: bool,
}

impl DeviceDefinition {
    /// 物理控件能力归设备所有；插件注册层只枚举这些抽象身份。
    pub(crate) fn controls(&self) -> impl Iterator<Item = padnorm_plugin_api::Control> + '_ {
        use padnorm_plugin_api::{Control, Stick};
        self.buttons
            .iter()
            .map(|button| button.control())
            .chain([Control::Stick(Stick::Left), Control::Stick(Stick::Right)])
    }

    pub(crate) fn is_xbox(&self) -> bool {
        matches!(self.backend, BackendDefinition::Xbox360)
    }
}

pub(crate) const DEVICES: &[&DeviceDefinition] = &[&DUALSENSE_EDGE, &DUALSENSE_5, &XBOX_360];

pub(crate) fn find(id: &str) -> Option<&'static DeviceDefinition> {
    DEVICES.iter().copied().find(|device| device.id == id)
}

static DUALSENSE_EDGE: DeviceDefinition = DeviceDefinition {
    id: "dualsense_edge",
    name: "DualSense Edge",
    vendor_id: 0x054c,
    product_id: 0x0df2,
    buttons: &GamepadButton::ALL,
    backend: BackendDefinition::DualSense(DualSenseUsb {
        raw_create_symbol: b"CreateDualSenseEdgeRawDevice\0",
        usb_speed: 2,
        usb_interval: 1,
    }),
    passthrough_supported: true,
};
static DUALSENSE_5: DeviceDefinition = DeviceDefinition {
    id: "dualsense_5",
    name: "DualSense 5",
    vendor_id: 0x054c,
    product_id: 0x0ce6,
    buttons: GamepadButton::ALL
        .split_at(GamepadButton::LeftFunction.index())
        .0,
    backend: BackendDefinition::DualSense(DualSenseUsb {
        raw_create_symbol: b"CreateDualSenseRawDevice\0",
        // 实体USB描述符：high-speed，bInterval=6，即4ms（250Hz）。
        usb_speed: 3,
        usb_interval: 6,
    }),
    passthrough_supported: true,
};
static XBOX_360: DeviceDefinition = DeviceDefinition {
    id: "xbox_360",
    name: "Xbox 360",
    vendor_id: 0x045e,
    product_id: 0x028e,
    buttons: crate::mapping::gamepad::reports::xbox::BUTTONS,
    backend: BackendDefinition::Xbox360,
    passthrough_supported: true,
};

/// 实体连接方式，与虚拟输出使用的协议分开。
#[cfg(windows)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Transport {
    Usb,
    Bluetooth,
}

/// 已发现的实体实例；运行状态由外围设备线程维护。
#[cfg(windows)]
pub(crate) struct DeviceInstance {
    pub id: String,
    pub model: &'static DeviceDefinition,
    pub transport: Transport,
}

#[cfg(all(test, windows))]
#[path = "../../../tests/src/devices/gamepad/mod_test.rs"]
mod tests;
