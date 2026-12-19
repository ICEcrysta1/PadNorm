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
fn native_window_paints_before_the_first_gpu_frame_and_tracks_dragging() {
    // 拦下测试窗口的系统命令，核对点击结果且不实际显示窗口。
    static COMMAND: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    unsafe extern "system" fn record_command(
        hwnd: HWND,
        message: u32,
        wparam: WPARAM,
        lparam: LPARAM,
        _: usize,
        _: usize,
    ) -> LRESULT {
        if message == WM_SYSCOMMAND {
            COMMAND.store(wparam, Ordering::Relaxed);
            return 0;
        }
        unsafe { DefSubclassProc(hwnd, message, wparam, lparam) }
    }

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
        apply_theme([0.25, 0.5, 0.75], hwnd).unwrap();
        let expected = u32::from_le_bytes([64, 128, 191, 0]);
        SendMessageW(hwnd, WM_ERASEBKGND, dc as WPARAM, 0);
        let body = GetPixel(dc, 64, 127);
        let title = GetPixel(dc, 64, 1);
        apply_theme([0.0; 3], hwnd).unwrap();
        SendMessageW(hwnd, WM_ERASEBKGND, dc as WPARAM, 0);
        let black = GetPixel(dc, 64, 127);
        SelectObject(dc, previous);
        DeleteObject(bitmap);
        DeleteDC(dc);
        ReleaseDC(hwnd, screen);
        assert_eq!(body, expected);
        assert_eq!(title, expected);
        assert_eq!(black, 0);

        // 在真实窗口过程中验证整条按钮区域，最大化和还原共用系统贴靠命中。
        let scale = dpi as f32 / 96.0;
        set_caption_button_size(24.0 / scale, 36.0 / scale);
        let hit = |x: isize, y: isize| SendMessageW(hwnd, WM_NCHITTEST, 0, (y << 16) | x);
        for y in [0, 1, 20, 35] {
            assert_eq!(hit(72, y), HTCLIENT as LRESULT);
            assert_eq!(hit(92, y), HTMAXBUTTON as LRESULT);
            for x in [104, 112, 127] {
                assert_eq!(hit(x, y), HTCLIENT as LRESULT);
            }
        }
        assert_ne!(hit(92, 36), HTMAXBUTTON as LRESULT);
        assert_ne!(SetWindowSubclass(hwnd, Some(record_command), 1, 0), 0);
        // 非客户区移出消息可能紧跟按下。仅在同一按钮内松手时才最大化。
        for (y, command) in [(36, 0), (35, SC_MAXIMIZE as usize)] {
            SendMessageW(
                hwnd,
                WM_NCLBUTTONDOWN,
                HTMAXBUTTON as WPARAM,
                (20 << 16) | 92,
            );
            assert!(maximize_pressed());
            SendMessageW(hwnd, WM_NCMOUSELEAVE, 0, 0);
            SendMessageW(hwnd, WM_LBUTTONUP, 0, (y << 16) | 92);
            assert!(!maximize_pressed());
            assert_eq!(COMMAND.swap(0, Ordering::Relaxed), command);
        }
        RemoveWindowSubclass(hwnd, Some(record_command), 1);
        set_caption_button_size(0.0, 0.0);

        // 同一窗口完整移动一次，中间不重绘，松手后仍能识别这次暂停。
        let (movement, _) = move_state();
        let resize = resize_state();
        SendMessageW(hwnd, WM_ENTERSIZEMOVE, 0, 0);
        assert_eq!(move_state(), (movement + 1, true));
        SendMessageW(hwnd, WM_EXITSIZEMOVE, 0, 0);
        assert_eq!(move_state(), (movement + 2, false));
        assert_eq!(resize_state(), resize);

        // 拖边切换到实时缩放，后续尺寸消息不能反复切换计时状态。
        SendMessageW(hwnd, WM_ENTERSIZEMOVE, 0, 0);
        let mut rect = RECT::default();
        for _ in 0..2 {
            SendMessageW(hwnd, WM_SIZING, 1, (&mut rect as *mut RECT) as LPARAM);
            assert_eq!(move_state(), (movement + 4, false));
            assert_eq!(resize_state(), (resize.0 + 1, true));
        }
        DestroyWindow(hwnd);
        assert_eq!(resize_state(), (resize.0 + 2, false));
    }
}
