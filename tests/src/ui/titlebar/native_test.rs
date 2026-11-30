use windows_sys::Win32::Graphics::Gdi::CreateCompatibleBitmap;
use windows_sys::Win32::Graphics::Gdi::CreateCompatibleDC;
use windows_sys::Win32::Graphics::Gdi::DeleteDC;
use windows_sys::Win32::Graphics::Gdi::DeleteObject;
use windows_sys::Win32::Graphics::Gdi::GetDC;
use windows_sys::Win32::Graphics::Gdi::GetPixel;
use windows_sys::Win32::Graphics::Gdi::ReleaseDC;
use windows_sys::Win32::Graphics::Gdi::SelectObject;
use windows_sys::Win32::UI::WindowsAndMessaging::CreateWindowExW;
use windows_sys::Win32::UI::WindowsAndMessaging::DestroyWindow;
use windows_sys::Win32::UI::WindowsAndMessaging::WS_POPUP;

use super::*;

#[test]
fn native_background_uses_the_palette_before_the_first_gpu_frame() {
    // 隐藏窗口使用真实窗口过程，擦除直接进入内存位图，测试不依赖桌面内容。
    unsafe {
        let hwnd = CreateWindowExW(
            0,
            windows_sys::w!("STATIC"),
            ptr::null(),
            WS_POPUP,
            0,
            0,
            128,
            128,
            ptr::null_mut(),
            ptr::null_mut(),
            ptr::null_mut(),
            ptr::null(),
        );
        assert!(!hwnd.is_null());
        let dpi = GetDpiForWindow(hwnd);
        assert_ne!(
            SetWindowSubclass(hwnd, Some(subclass), SUBCLASS_ID, dpi as usize),
            0
        );
        let screen = GetDC(hwnd);
        let dc = CreateCompatibleDC(screen);
        let bitmap = CreateCompatibleBitmap(screen, 128, 128);
        let previous = SelectObject(dc, bitmap);
        let mut palette = Palette::default();
        palette.background = palette.panel;
        apply_theme(palette, hwnd).unwrap();
        let [r, g, b, _] = palette.background.into_rgba8();
        let expected = u32::from_le_bytes([r, g, b, 0]);
        SendMessageW(hwnd, WM_ERASEBKGND, dc as WPARAM, 0);
        let body = GetPixel(dc, 64, 127);
        let title = GetPixel(dc, 64, 1);
        palette.background = iced::Color::BLACK;
        apply_theme(palette, hwnd).unwrap();
        SendMessageW(hwnd, WM_ERASEBKGND, dc as WPARAM, 0);
        let black = GetPixel(dc, 64, 127);
        SelectObject(dc, previous);
        DeleteObject(bitmap);
        DeleteDC(dc);
        ReleaseDC(hwnd, screen);
        DestroyWindow(hwnd);
        assert_eq!(body, expected);
        assert_eq!(title, 0);
        assert_eq!(black, 0);
    }
}
