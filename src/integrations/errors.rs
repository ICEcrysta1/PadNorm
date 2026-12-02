//! 将核心错误保留为可在显示出口翻译的消息。

use std::io;

use padnorm_message::Text;
use padnorm_message::ToText;

pub(crate) fn to_text(error: &io::Error) -> Text {
    let Some(inner) = error.get_ref() else {
        return Text::from_io(error);
    };
    if let Some(error) = inner.downcast_ref::<crate::CleanupError>() {
        return error.to_text();
    }
    if let Some(error) = inner.downcast_ref::<crate::mapping::ValidationError>() {
        return error.to_text();
    }
    #[cfg(padnorm_desktop)]
    {
        if let Some(error) = inner.downcast_ref::<crate::mapping::gamepad::DeviceError>() {
            return error.to_text();
        }
        if let Some(error) = inner.downcast_ref::<crate::mapping::gamepad::device::IsolationError>()
        {
            return error.to_text();
        }
        if let Some(error) = inner.downcast_ref::<crate::mapping::injection::OutputError>() {
            return error.to_text();
        }
    }
    if let Some(error) = inner.downcast_ref::<io::Error>() {
        return to_text(error);
    }
    Text::from_io(error)
}
