//! 手柄抽象输入、映射与原生协议边界。

pub(crate) mod controls;
pub(crate) mod device;
#[cfg(windows)]
pub(crate) mod discovery;
pub(crate) mod inputs;
mod mapper;
pub(crate) mod outputs;
mod target;

#[cfg(windows)]
pub use device::run_guardian_if_requested;
#[cfg(windows)]
pub(crate) use device::{Command, DeviceStatus, Phase, Status, run};

pub(crate) use controls::{
    NumberParameter,
    axes::{Curve, StickConfig, TriggerConfig, TriggerOutput},
    buttons::ButtonBinding,
    touchpad::{TouchpadAction, TouchpadSide},
};
pub(crate) use mapper::{GamepadOutput, Input, Mapper, RawInput};
pub(super) use mapper::{SOURCE_COUNT, Sources};
pub(crate) use target::{GamepadButton, Target};

#[cfg(windows)]
#[derive(Debug)]
pub(crate) enum DeviceError {
    BluetoothReport,
    ReportId,
    HidDescriptor,
    HidPath,
    Property,
    InstanceKind,
    UsbPort,
    UsbIpPort,
    BusCreate,
    XInputSlots,
    XboxAttach,
    XboxFeedback,
    XInputReady,
    XboxFeedbackLock,
    XboxSubmit,
    DualSenseBackend,
    RawQueue,
    PluginReaperPanicked,
    UsbIpStart(String),
    RawAttach(&'static str),
    Disconnected(&'static str),
    Library(std::path::PathBuf, std::io::Error),
    SdlLoad(std::path::PathBuf, std::io::Error),
}

#[cfg(windows)]
impl std::error::Error for DeviceError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Library(_, error) | Self::SdlLoad(_, error) => Some(error),
            _ => None,
        }
    }
}
