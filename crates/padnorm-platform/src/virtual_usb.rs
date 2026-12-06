//! 虚拟手柄挂接的跨平台入口。

use std::fmt;
use std::io;

pub use backend::cancel_reconnect;

use crate::backend::virtual_usb as backend;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum OutputError {
    CapacityExhausted,
    ReadyTimeout,
}

impl fmt::Display for OutputError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::CapacityExhausted => "没有可用的虚拟手柄输出容量",
            Self::ReadyTimeout => "等待虚拟手柄输出就绪超时",
        })
    }
}

impl std::error::Error for OutputError {}

#[cfg(target_os = "windows")]
pub fn attach<T>(is_xbox: bool, open: impl FnOnce() -> io::Result<T>) -> io::Result<T> {
    if !is_xbox {
        return open();
    }
    backend::attach_xbox(open).map_err(|error| {
        let kind = error.kind();
        match error.downcast::<backend::OutputError>() {
            Ok(backend::OutputError::CapacityExhausted) => {
                io::Error::new(kind, OutputError::CapacityExhausted)
            }
            Ok(backend::OutputError::ReadyTimeout) => {
                io::Error::new(kind, OutputError::ReadyTimeout)
            }
            Err(error) => error,
        }
    })
}

#[cfg(target_os = "linux")]
pub fn attach<T>(_: bool, open: impl FnOnce() -> io::Result<T>) -> io::Result<T> {
    backend::prepare()?;
    open()
}
