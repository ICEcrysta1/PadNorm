//! 手柄发现、设备会话和原生输出的错误。

use std::fmt;

use padnorm_message::Text;
use padnorm_message::ToText;
use padnorm_message::message;
use padnorm_platform::discovery::Error as DiscoveryError;
use padnorm_platform::virtual_usb::OutputError;
use padnorm_viiper::Error as ViiperError;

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

impl ToText for DeviceError {
    fn to_text(&self) -> Text {
        match self {
            Self::Discovery(error) => match error {
                DiscoveryError::InvalidIdentity => message::err_device_identity(),
                DiscoveryError::InvalidProperty => message::err_device_property(),
                DiscoveryError::UnsupportedDevice => message::err_device_unsupported(),
                DiscoveryError::InvalidUsbPort => message::err_device_usb_port(),
            },
            Self::Output(error) => match error {
                OutputError::CapacityExhausted => message::err_device_xbox_capacity(),
                OutputError::ReadyTimeout => message::err_device_xbox_ready_timeout(),
            },
            Self::PluginReaperPanicked => message::err_plugin_reaper_panicked(),
            Self::Viiper(error) => match error {
                ViiperError::UsbIpPort => message::err_device_usbip_port(),
                ViiperError::BusCreate => message::err_device_bus_create(),
                ViiperError::FeedbackLock => message::err_device_feedback_lock(),
                ViiperError::XboxAttach => message::err_device_xbox_attach(),
                ViiperError::XboxFeedback => message::err_device_xbox_feedback(),
                ViiperError::XboxSubmit => message::err_device_xbox_submit(),
                ViiperError::DualSenseAttach => message::err_device_dualsense_attach(),
                ViiperError::DualSenseFeedback => message::err_device_dualsense_feedback(),
                ViiperError::DualSenseSubmit => message::err_device_dualsense_submit(),
                ViiperError::UsbIpStart(address) => message::err_device_usbip_start(address),
            },
            Self::Disconnected(model) => message::err_device_disconnected(model),
            Self::Library(path, error) => message::err_device_library(
                &path.display(),
                &crate::integrations::errors::to_text(error),
            ),
            Self::SdlLoad(path, error) => message::err_device_sdl_load(
                &path.display(),
                &crate::integrations::errors::to_text(error),
            ),
        }
    }
}

impl fmt::Display for DeviceError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.to_text().fmt(formatter)
    }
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
