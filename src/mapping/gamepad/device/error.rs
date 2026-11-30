//! 手柄发现、设备会话和原生输出的错误。

#[derive(Debug)]
pub(crate) enum DeviceError {
    HidPath,
    Property,
    InstanceKind,
    UsbPort,
    XInputSlots,
    XInputReady,
    PluginReaperPanicked,
    Viiper(padnorm_viiper::Error),
    Disconnected(&'static str),
    Library(std::path::PathBuf, std::io::Error),
    SdlLoad(std::path::PathBuf, std::io::Error),
}

impl std::error::Error for DeviceError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Library(_, error) | Self::SdlLoad(_, error) => Some(error),
            Self::Viiper(error) => Some(error),
            _ => None,
        }
    }
}
