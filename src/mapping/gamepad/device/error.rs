//! 手柄发现、设备会话和原生输出的错误。

#[derive(Debug)]
pub(crate) enum DeviceError {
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
    FeedbackLock,
    XboxSubmit,
    DualSenseAttach,
    DualSenseFeedback,
    DualSenseSubmit,
    PluginReaperPanicked,
    UsbIpStart(String),
    Disconnected(&'static str),
    Library(std::path::PathBuf, std::io::Error),
    SdlLoad(std::path::PathBuf, std::io::Error),
}

impl std::error::Error for DeviceError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Library(_, error) | Self::SdlLoad(_, error) => Some(error),
            _ => None,
        }
    }
}
