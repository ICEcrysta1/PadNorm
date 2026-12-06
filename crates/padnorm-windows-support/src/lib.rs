//! PadNorm 的 Windows 原生服务。

#![cfg(target_os = "windows")]

pub mod dialogs;
pub mod directory_watch;
pub mod discovery;
pub mod filesystem;
pub mod hiding;
pub mod input;
pub mod locale;
pub mod notification;
pub mod process;
pub mod virtual_usb;
pub mod wait;
pub mod window;
