//! Linux 窗口由桌面环境绘制原生装饰，缩放和尺寸事件由窗口库交付。

use std::io;

use raw_window_handle::HasWindowHandle;
use raw_window_handle::RawWindowHandle;

pub const TITLEBAR_HEIGHT: f32 = 40.0;
pub const CLIENT_TITLEBAR: bool = false;
pub const DECORATIONS: bool = true;

#[derive(Debug)]
pub enum Error {
    UnsupportedHandle,
    Frame(io::Error),
    System(io::Error),
}

/// Hyprland 可能无法导入 VMware SVGA3D 的 DMA-BUF，改用共享内存提交画面。
pub fn avoid_adapter(name: &str, is_cpu: bool) -> bool {
    is_cpu
        || (name.contains("SVGA3D")
            && std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE").is_some_and(|id| !id.is_empty())
            && std::env::var_os("WAYLAND_DISPLAY").is_some_and(|display| !display.is_empty()))
}

pub fn move_state() -> (u64, bool) {
    // 移动由桌面环境处理，应用没有原生拖窗循环。
    (0, false)
}

pub fn resize_state() -> (u64, bool) {
    // Linux 的窗口循环单独发布尺寸事件，不需要 Windows 原生拖窗计时器。
    (0, false)
}

pub fn minimized() -> Option<bool> {
    // 最小化状态由前端的窗口接口在所属线程查询。
    None
}

pub fn foreground_busy() -> bool {
    // Linux 桌面环境没有统一的全局忙碌状态。
    false
}

pub fn install(window: &dyn HasWindowHandle, _: [f32; 3]) -> Result<bool, Error> {
    let handle = window
        .window_handle()
        .map_err(|error| Error::System(io::Error::other(error)))?;
    match handle.as_raw() {
        RawWindowHandle::Xlib(_) | RawWindowHandle::Xcb(_) | RawWindowHandle::Wayland(_) => {
            Ok(false)
        }
        _ => Err(Error::UnsupportedHandle),
    }
}

pub fn reveal(_: &dyn HasWindowHandle) -> Result<(), Error> {
    Ok(())
}

pub fn measure(window: &dyn HasWindowHandle, color: [f32; 3]) -> Result<Option<(f32, f32)>, Error> {
    install(window, color)?;
    // 原生按钮都在客户区外，无需为它们保留客户区空间。
    Ok(None)
}
