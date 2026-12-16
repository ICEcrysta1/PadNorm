//! 在窗口线程安装应用图标、DWM 原生标题按钮和边缘命中处理。

use std::io;
use std::mem::size_of;
use std::ptr;
use std::sync::atomic::AtomicIsize;
use std::sync::atomic::AtomicU64;
use std::sync::atomic::Ordering;

use raw_window_handle::HasWindowHandle;
use raw_window_handle::RawWindowHandle;
use windows_sys::Win32::Foundation::HANDLE;
use windows_sys::Win32::Foundation::HINSTANCE;
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::Foundation::LPARAM;
use windows_sys::Win32::Foundation::LRESULT;
use windows_sys::Win32::Foundation::POINT;
use windows_sys::Win32::Foundation::RECT;
use windows_sys::Win32::Foundation::WPARAM;
use windows_sys::Win32::Graphics::Dwm::DWMWA_CAPTION_BUTTON_BOUNDS;
use windows_sys::Win32::Graphics::Dwm::DWMWA_CAPTION_COLOR;
use windows_sys::Win32::Graphics::Dwm::DWMWA_CLOAK;
use windows_sys::Win32::Graphics::Dwm::DwmDefWindowProc;
use windows_sys::Win32::Graphics::Dwm::DwmExtendFrameIntoClientArea;
use windows_sys::Win32::Graphics::Dwm::DwmGetWindowAttribute;
use windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute;
use windows_sys::Win32::Graphics::Gdi::BLACK_BRUSH;
use windows_sys::Win32::Graphics::Gdi::ClientToScreen;
use windows_sys::Win32::Graphics::Gdi::DC_BRUSH;
use windows_sys::Win32::Graphics::Gdi::FillRect;
use windows_sys::Win32::Graphics::Gdi::GdiFlush;
use windows_sys::Win32::Graphics::Gdi::GetStockObject;
use windows_sys::Win32::Graphics::Gdi::HDC;
use windows_sys::Win32::Graphics::Gdi::RDW_INTERNALPAINT;
use windows_sys::Win32::Graphics::Gdi::RedrawWindow;
use windows_sys::Win32::Graphics::Gdi::SetDCBrushColor;
use windows_sys::Win32::UI::Controls::MARGINS;
use windows_sys::Win32::UI::HiDpi::AdjustWindowRectExForDpi;
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::HiDpi::GetSystemMetricsForDpi;
use windows_sys::Win32::UI::Shell::DefSubclassProc;
use windows_sys::Win32::UI::Shell::QUERY_USER_NOTIFICATION_STATE;
use windows_sys::Win32::UI::Shell::QUNS_BUSY;
use windows_sys::Win32::UI::Shell::QUNS_PRESENTATION_MODE;
use windows_sys::Win32::UI::Shell::QUNS_RUNNING_D3D_FULL_SCREEN;
use windows_sys::Win32::UI::Shell::RemoveWindowSubclass;
use windows_sys::Win32::UI::Shell::SHQueryUserNotificationState;
use windows_sys::Win32::UI::Shell::SetWindowSubclass;
use windows_sys::Win32::UI::WindowsAndMessaging::GWL_EXSTYLE;
use windows_sys::Win32::UI::WindowsAndMessaging::GWL_STYLE;
use windows_sys::Win32::UI::WindowsAndMessaging::GWLP_HINSTANCE;
use windows_sys::Win32::UI::WindowsAndMessaging::GetClientRect;
use windows_sys::Win32::UI::WindowsAndMessaging::GetMenu;
use windows_sys::Win32::UI::WindowsAndMessaging::GetPropW;
use windows_sys::Win32::UI::WindowsAndMessaging::GetWindowLongPtrW;
use windows_sys::Win32::UI::WindowsAndMessaging::GetWindowRect;
use windows_sys::Win32::UI::WindowsAndMessaging::HTCLOSE;
use windows_sys::Win32::UI::WindowsAndMessaging::HTMAXBUTTON;
use windows_sys::Win32::UI::WindowsAndMessaging::HTMINBUTTON;
use windows_sys::Win32::UI::WindowsAndMessaging::HTTOP;
use windows_sys::Win32::UI::WindowsAndMessaging::HTTOPLEFT;
use windows_sys::Win32::UI::WindowsAndMessaging::HTTOPRIGHT;
use windows_sys::Win32::UI::WindowsAndMessaging::ICON_BIG;
use windows_sys::Win32::UI::WindowsAndMessaging::ICON_SMALL;
use windows_sys::Win32::UI::WindowsAndMessaging::IsIconic;
use windows_sys::Win32::UI::WindowsAndMessaging::IsWindowVisible;
use windows_sys::Win32::UI::WindowsAndMessaging::IsZoomed;
use windows_sys::Win32::UI::WindowsAndMessaging::KillTimer;
use windows_sys::Win32::UI::WindowsAndMessaging::LoadIconW;
use windows_sys::Win32::UI::WindowsAndMessaging::MINMAXINFO;
use windows_sys::Win32::UI::WindowsAndMessaging::NCCALCSIZE_PARAMS;
use windows_sys::Win32::UI::WindowsAndMessaging::RemovePropW;
use windows_sys::Win32::UI::WindowsAndMessaging::SM_CXPADDEDBORDER;
use windows_sys::Win32::UI::WindowsAndMessaging::SM_CXSIZEFRAME;
use windows_sys::Win32::UI::WindowsAndMessaging::SM_CYSIZEFRAME;
use windows_sys::Win32::UI::WindowsAndMessaging::SWP_FRAMECHANGED;
use windows_sys::Win32::UI::WindowsAndMessaging::SWP_NOACTIVATE;
use windows_sys::Win32::UI::WindowsAndMessaging::SWP_NOMOVE;
use windows_sys::Win32::UI::WindowsAndMessaging::SWP_NOSIZE;
use windows_sys::Win32::UI::WindowsAndMessaging::SWP_NOZORDER;
use windows_sys::Win32::UI::WindowsAndMessaging::SendMessageW;
use windows_sys::Win32::UI::WindowsAndMessaging::SetPropW;
use windows_sys::Win32::UI::WindowsAndMessaging::SetTimer;
use windows_sys::Win32::UI::WindowsAndMessaging::SetWindowPos;
use windows_sys::Win32::UI::WindowsAndMessaging::TITLEBARINFOEX;
use windows_sys::Win32::UI::WindowsAndMessaging::WM_ACTIVATE;
use windows_sys::Win32::UI::WindowsAndMessaging::WM_DPICHANGED;
use windows_sys::Win32::UI::WindowsAndMessaging::WM_DWMCOMPOSITIONCHANGED;
use windows_sys::Win32::UI::WindowsAndMessaging::WM_ENTERSIZEMOVE;
use windows_sys::Win32::UI::WindowsAndMessaging::WM_ERASEBKGND;
use windows_sys::Win32::UI::WindowsAndMessaging::WM_EXITSIZEMOVE;
use windows_sys::Win32::UI::WindowsAndMessaging::WM_GETMINMAXINFO;
use windows_sys::Win32::UI::WindowsAndMessaging::WM_GETTITLEBARINFOEX;
use windows_sys::Win32::UI::WindowsAndMessaging::WM_NCACTIVATE;
use windows_sys::Win32::UI::WindowsAndMessaging::WM_NCCALCSIZE;
use windows_sys::Win32::UI::WindowsAndMessaging::WM_NCDESTROY;
use windows_sys::Win32::UI::WindowsAndMessaging::WM_NCHITTEST;
use windows_sys::Win32::UI::WindowsAndMessaging::WM_NCMOUSEHOVER;
use windows_sys::Win32::UI::WindowsAndMessaging::WM_NCMOUSELEAVE;
use windows_sys::Win32::UI::WindowsAndMessaging::WM_NCMOUSEMOVE;
use windows_sys::Win32::UI::WindowsAndMessaging::WM_NCPAINT;
use windows_sys::Win32::UI::WindowsAndMessaging::WM_NCXBUTTONDBLCLK;
use windows_sys::Win32::UI::WindowsAndMessaging::WM_SETICON;
use windows_sys::Win32::UI::WindowsAndMessaging::WM_SIZING;
use windows_sys::Win32::UI::WindowsAndMessaging::WM_TIMER;
use windows_sys::Win32::UI::WindowsAndMessaging::WS_MAXIMIZE;

pub const TITLEBAR_HEIGHT: f32 = 32.0;
pub const CLIENT_TITLEBAR: bool = true;
pub const DECORATIONS: bool = true;

#[derive(Debug)]
pub enum Error {
    UnsupportedHandle,
    Frame(io::Error),
    System(io::Error),
}

impl From<io::Error> for Error {
    fn from(error: io::Error) -> Self {
        Self::System(error)
    }
}
const SUBCLASS_ID: usize = 0x4544_4745;
const RESIZE_TIMER: usize = 0x504E_525A;
const BACKGROUND_PROPERTY: windows_sys::core::PCWSTR = windows_sys::w!("PadNorm.BackgroundColor");
// 安装原生边框时缓存窗口句柄，供后台态轮询跨线程查询最小化状态。
static WINDOW_HWND: AtomicIsize = AtomicIsize::new(0);
static MOVE_GENERATION: AtomicU64 = AtomicU64::new(0);
static RESIZE_GENERATION: AtomicU64 = AtomicU64::new(0);

/// Windows 沿用渲染器的适配器能力检查。
pub fn avoid_adapter(_: &str, _: bool) -> bool {
    false
}

pub fn move_state() -> (u64, bool) {
    let generation = MOVE_GENERATION.load(Ordering::Relaxed);
    (generation, generation & 1 == 1)
}

pub fn resize_state() -> (u64, bool) {
    let generation = RESIZE_GENERATION.load(Ordering::Relaxed);
    (generation, generation & 1 == 1)
}

fn hwnd(window: &dyn HasWindowHandle) -> Result<HWND, Error> {
    match window.window_handle().map_err(io::Error::other)?.as_raw() {
        RawWindowHandle::Win32(handle) => Ok(handle.hwnd.get() as HWND),
        _ => Err(Error::UnsupportedHandle),
    }
}

/// 查询原生窗口是否最小化，尚未安装窗口句柄时返回 None。
pub fn minimized() -> Option<bool> {
    let hwnd = WINDOW_HWND.load(Ordering::Relaxed);
    (hwnd != 0).then(|| unsafe { IsIconic(hwnd as HWND) } != 0)
}

/// 查询系统是否报告忙碌、全屏应用或演示状态。
pub fn foreground_busy() -> bool {
    let mut state: QUERY_USER_NOTIFICATION_STATE = 0;
    let result = unsafe { SHQueryUserNotificationState(&mut state) };
    result == 0
        && matches!(
            state,
            QUNS_BUSY | QUNS_RUNNING_D3D_FULL_SCREEN | QUNS_PRESENTATION_MODE
        )
}

/// 在窗口所属线程安装原生边框、设置图标，并尝试遮住首次重绘。
pub fn install(window: &dyn HasWindowHandle, color: [f32; 3]) -> Result<bool, Error> {
    let hwnd = hwnd(window)?;
    WINDOW_HWND.store(hwnd as isize, Ordering::Relaxed);
    let mut client = RECT::default();
    if unsafe { GetClientRect(hwnd, &mut client) } == 0 {
        return Err(io::Error::last_os_error().into());
    }
    let dpi = unsafe { GetDpiForWindow(hwnd) };
    if dpi == 0 {
        return Err(io::Error::last_os_error().into());
    }
    if unsafe { SetWindowSubclass(hwnd, Some(subclass), SUBCLASS_ID, dpi as usize) } == 0 {
        return Err(io::Error::last_os_error().into());
    }
    extend(hwnd)?;
    apply_theme(color, hwnd)?;
    if unsafe {
        SetWindowPos(
            hwnd,
            ptr::null_mut(),
            0,
            0,
            0,
            0,
            SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
        )
    } == 0
    {
        return Err(io::Error::last_os_error().into());
    }
    // 仅移除原生标题区，不改变应用最初请求的客户区高度。
    set_client_height(hwnd, client.bottom)?;
    install_icon(hwnd);
    // DWM 遮住画面，但窗口进入 Windowed 后仍能收到 WM_PAINT。
    Ok(set_cloaked(hwnd, true).is_ok())
}

pub fn reveal(window: &dyn HasWindowHandle) -> Result<(), Error> {
    let hwnd = hwnd(window)?;
    // 软件渲染用 GDI 绘制，解除遮蔽前先执行窗口线程上的绘图批次。
    unsafe { GdiFlush() };
    set_cloaked(hwnd, false)
}

fn set_cloaked(hwnd: HWND, cloaked: bool) -> Result<(), Error> {
    let cloaked = i32::from(cloaked);
    check(unsafe {
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_CLOAK as u32,
            (&cloaked as *const i32).cast(),
            size_of::<i32>() as u32,
        )
    })
}

fn install_icon(hwnd: HWND) {
    let instance = unsafe { GetWindowLongPtrW(hwnd, GWLP_HINSTANCE) } as HINSTANCE;
    // 图标由可执行程序嵌入，LoadIconW 返回由系统管理的共享句柄。
    let icon = unsafe { LoadIconW(instance, windows_sys::w!("PADNORM_ICON")) };
    if !icon.is_null() {
        unsafe {
            SendMessageW(hwnd, WM_SETICON, ICON_BIG as WPARAM, icon as LPARAM);
            SendMessageW(hwnd, WM_SETICON, ICON_SMALL as WPARAM, icon as LPARAM);
        }
    }
}

fn apply_theme([red, green, blue]: [f32; 3], hwnd: HWND) -> io::Result<()> {
    let color = (red * 255.0).round() as u32
        | ((green * 255.0).round() as u32) << 8
        | ((blue * 255.0).round() as u32) << 16;
    // 用加一编码区分全黑（0）和尚未设置的窗口属性。
    if unsafe { SetPropW(hwnd, BACKGROUND_PROPERTY, (color as usize + 1) as HANDLE) } == 0 {
        return Err(io::Error::last_os_error());
    }
    // 仅影响外观；不支持颜色属性的系统仍使用原生默认颜色。
    unsafe {
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_CAPTION_COLOR as u32,
            (&color as *const u32).cast(),
            4,
        );
    }
    Ok(())
}

fn set_client_height(hwnd: HWND, height: i32) -> io::Result<()> {
    let mut client = RECT::default();
    let mut outer = RECT::default();
    if unsafe { GetClientRect(hwnd, &mut client) } == 0
        || unsafe { GetWindowRect(hwnd, &mut outer) } == 0
    {
        return Err(io::Error::last_os_error());
    }
    if height != client.bottom
        && unsafe {
            SetWindowPos(
                hwnd,
                ptr::null_mut(),
                0,
                0,
                outer.right - outer.left,
                outer.bottom - outer.top + height - client.bottom,
                SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
            )
        } == 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// 在窗口所属线程更新底色，并读取客户区中原生标题按钮占用的高度和宽度。
pub fn measure(window: &dyn HasWindowHandle, color: [f32; 3]) -> Result<Option<(f32, f32)>, Error> {
    let hwnd = hwnd(window)?;
    apply_theme(color, hwnd)?;
    // DWM 在隐藏或最小化时不保证按钮边界有效，保留上次可见布局。
    if unsafe { IsWindowVisible(hwnd) } == 0 || unsafe { IsIconic(hwnd) } != 0 {
        return Ok(None);
    }
    let mut buttons = RECT::default();
    check(unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_CAPTION_BUTTON_BOUNDS as u32,
            (&mut buttons as *mut RECT).cast(),
            size_of::<RECT>() as u32,
        )
    })?;
    let mut window = RECT::default();
    let mut client = RECT::default();
    let mut origin = POINT::default();
    if unsafe { GetWindowRect(hwnd, &mut window) } == 0
        || unsafe { GetClientRect(hwnd, &mut client) } == 0
        || unsafe { ClientToScreen(hwnd, &mut origin) } == 0
    {
        return Err(io::Error::last_os_error().into());
    }
    // 遮住画面时 DWM 可能尚未给出有效的原生按钮范围。
    if buttons.left < 0
        || buttons.left >= buttons.right
        || buttons.right > window.right - window.left
        || buttons.top < 0
        || buttons.top >= buttons.bottom
        || buttons.bottom > window.bottom - window.top
    {
        return Ok(None);
    }
    let scale = unsafe { GetDpiForWindow(hwnd) } as f32 / 96.0;
    // DWM 返回相对外框的物理坐标，Iced 使用相对客户区的逻辑坐标。
    Ok(Some((
        TITLEBAR_HEIGHT.max((window.top + buttons.bottom - origin.y) as f32 / scale),
        (client.right - (window.left + buttons.left - origin.x)).max(0) as f32 / scale,
    )))
}

fn check(status: i32) -> Result<(), Error> {
    if status < 0 {
        Err(Error::Frame(io::Error::from_raw_os_error(status)))
    } else {
        Ok(())
    }
}

fn extend(hwnd: HWND) -> Result<(), Error> {
    let margins = MARGINS {
        cyTopHeight: (TITLEBAR_HEIGHT * unsafe { GetDpiForWindow(hwnd) } as f32 / 96.0).ceil()
            as i32,
        ..MARGINS::default()
    };
    check(unsafe { DwmExtendFrameIntoClientArea(hwnd, &margins) })
}

unsafe extern "system" fn subclass(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _: usize,
    previous_dpi: usize,
) -> LRESULT {
    match message {
        WM_ENTERSIZEMOVE | WM_SIZING | WM_EXITSIZEMOVE | WM_NCDESTROY => {
            // 进入拖动循环时先按移动处理，收到 WM_SIZING 才切到实时缩放。
            let moving = message == WM_ENTERSIZEMOVE;
            let resizing = message == WM_SIZING;
            if move_state().1 != moving {
                MOVE_GENERATION.fetch_add(1, Ordering::Relaxed);
            }
            if resize_state().1 != resizing {
                RESIZE_GENERATION.fetch_add(1, Ordering::Relaxed);
                if resizing {
                    unsafe { SetTimer(hwnd, RESIZE_TIMER, 16, None) };
                } else {
                    unsafe { KillTimer(hwnd, RESIZE_TIMER) };
                }
            }
            // 移动时流光已停止请求下一帧，松手后主动唤醒 winit 的绘制路径。
            if message == WM_EXITSIZEMOVE {
                unsafe { RedrawWindow(hwnd, ptr::null(), ptr::null_mut(), RDW_INTERNALPAINT) };
            }
        }
        WM_TIMER if wparam == RESIZE_TIMER => {
            if resize_state().1 {
                unsafe { RedrawWindow(hwnd, ptr::null(), ptr::null_mut(), RDW_INTERNALPAINT) };
            }
            return 0;
        }
        _ => {}
    }
    if message == WM_NCDESTROY {
        unsafe {
            RemovePropW(hwnd, BACKGROUND_PROPERTY);
            RemoveWindowSubclass(hwnd, Some(subclass), SUBCLASS_ID);
        }
        return unsafe { DefSubclassProc(hwnd, message, wparam, lparam) };
    }
    if message == WM_ERASEBKGND {
        let mut body = RECT::default();
        unsafe { GetClientRect(hwnd, &mut body) };
        body.top = ((TITLEBAR_HEIGHT * unsafe { GetDpiForWindow(hwnd) } as f32 / 96.0).ceil()
            as i32)
            .min(body.bottom);
        // 客户区用主题色；玻璃顶栏保留 alpha=0，由 DWM 绘制原生按钮。
        let title = RECT {
            top: 0,
            bottom: body.top,
            ..body
        };
        let dc = wparam as HDC;
        return unsafe {
            let mut filled = FillRect(dc, &title, GetStockObject(BLACK_BRUSH));
            let color = GetPropW(hwnd, BACKGROUND_PROPERTY) as u32;
            if color != 0 {
                let previous = SetDCBrushColor(dc, color - 1);
                filled |= FillRect(dc, &body, GetStockObject(DC_BRUSH));
                SetDCBrushColor(dc, previous);
            }
            filled
        } as LRESULT;
    }
    if message == WM_NCCALCSIZE && wparam != 0 {
        let params = unsafe { &mut *(lparam as *mut NCCALCSIZE_PARAMS) };
        let top = params.rgrc[0].top;
        // 保留系统计算的左右、底部边框，只把客户区扩展到标题区域。
        unsafe { DefSubclassProc(hwnd, message, wparam, lparam) };
        let dpi = unsafe { GetDpiForWindow(hwnd) };
        params.rgrc[0].top = top
            + if unsafe { IsZoomed(hwnd) } != 0 {
                unsafe {
                    GetSystemMetricsForDpi(SM_CYSIZEFRAME, dpi)
                        + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi)
                }
            } else {
                0
            };
        return 0;
    }
    let mut result = 0;
    if message == WM_NCHITTEST {
        if unsafe { DwmDefWindowProc(hwnd, message, wparam, lparam, &mut result) } != 0 {
            return result;
        }
        // 符号扩展屏幕坐标，兼容位于主屏左上方的显示器。
        let x = lparam as i16 as i32;
        let y = (lparam >> 16) as i16 as i32;
        // 部分系统最大化后 DWM 不处理命中，改用系统报告的各按钮矩形。
        let mut info = TITLEBARINFOEX {
            cbSize: size_of::<TITLEBARINFOEX>() as u32,
            ..TITLEBARINFOEX::default()
        };
        unsafe {
            SendMessageW(
                hwnd,
                WM_GETTITLEBARINFOEX,
                0,
                (&mut info as *mut TITLEBARINFOEX) as LPARAM,
            )
        };
        for (index, hit) in [(2, HTMINBUTTON), (3, HTMAXBUTTON), (5, HTCLOSE)] {
            let rect = info.rgrect[index];
            if info.rgstate[index] & (1 | 0x8000 | 0x10000) == 0
                && x >= rect.left
                && x < rect.right
                && y >= rect.top
                && y < rect.bottom
            {
                return hit as LRESULT;
            }
        }
        if unsafe { IsZoomed(hwnd) } == 0 {
            let mut rect = RECT::default();
            if unsafe { GetWindowRect(hwnd, &mut rect) } != 0 {
                let dpi = unsafe { GetDpiForWindow(hwnd) };
                let padding = unsafe { GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi) };
                let border_x = unsafe { GetSystemMetricsForDpi(SM_CXSIZEFRAME, dpi) } + padding;
                let border_y = unsafe { GetSystemMetricsForDpi(SM_CYSIZEFRAME, dpi) } + padding;
                // 顶边已扩进客户区；其余边缘继续使用系统原生命中。
                if y < rect.top + border_y {
                    return if x < rect.left + border_x {
                        HTTOPLEFT
                    } else if x >= rect.right - border_x {
                        HTTOPRIGHT
                    } else {
                        HTTOP
                    } as LRESULT;
                }
            }
        }
        return unsafe { DefSubclassProc(hwnd, message, wparam, lparam) };
    }
    if ((WM_NCMOUSEMOVE..=WM_NCXBUTTONDBLCLK).contains(&message)
        || matches!(message, WM_NCMOUSEHOVER | WM_NCMOUSELEAVE | WM_NCPAINT))
        && unsafe { DwmDefWindowProc(hwnd, message, wparam, lparam, &mut result) } != 0
    {
        return result;
    }
    if message == WM_NCACTIVATE {
        // 让 winit 继续更新焦点，不吞掉激活消息。
        unsafe { DwmDefWindowProc(hwnd, message, wparam, lparam, &mut result) };
    }
    // winit 的尺寸换算仍按完整标题栏计算；在 DPI 变化时保留其目标客户区高度。
    let target_height = if message == WM_DPICHANGED && wparam as u16 as usize != previous_dpi {
        let dpi = wparam as u16 as usize;
        let mut client = RECT::default();
        unsafe {
            GetClientRect(hwnd, &mut client);
            SetWindowSubclass(hwnd, Some(subclass), SUBCLASS_ID, dpi);
        }
        Some(if unsafe { IsZoomed(hwnd) } != 0 {
            client.bottom
        } else {
            (client.bottom as f64 * dpi as f64 / previous_dpi as f64).round() as i32
        })
    } else {
        None
    };
    let result = unsafe { DefSubclassProc(hwnd, message, wparam, lparam) };
    if message == WM_GETMINMAXINFO {
        let mut frame = RECT::default();
        // 最小拖动尺寸对应普通窗口，扣除系统计算中已被扩展的顶部区域。
        if unsafe {
            AdjustWindowRectExForDpi(
                &mut frame,
                GetWindowLongPtrW(hwnd, GWL_STYLE) as u32 & !WS_MAXIMIZE,
                (!GetMenu(hwnd).is_null()).into(),
                GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32,
                GetDpiForWindow(hwnd),
            )
        } != 0
        {
            unsafe { (*(lparam as *mut MINMAXINFO)).ptMinTrackSize.y += frame.top };
        }
    }
    if let Some(height) = target_height {
        let _ = set_client_height(hwnd, height);
    }
    if matches!(
        message,
        WM_ACTIVATE | WM_DPICHANGED | WM_DWMCOMPOSITIONCHANGED
    ) {
        // winit 先处理 DPI 和客户区，再更新 DWM 的物理高度。
        let _ = extend(hwnd);
    }
    result
}

#[cfg(test)]
#[path = "../tests/src/window_test.rs"]
mod tests;
