//! 手柄发现、设备会话和原生输出的错误。

#[derive(Debug)]
pub(crate) enum DeviceError {
    Discovery(padnorm_platform::discovery::Error),
    Output(padnorm_platform::virtual_usb::OutputError),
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
            Self::Discovery(error) => Some(error),
            Self::Output(error) => Some(error),
            Self::Viiper(error) => Some(error),
            _ => None,
        }
    }
}
