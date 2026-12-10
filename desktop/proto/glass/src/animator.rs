//! «Something moving behind»: a small generated window (GDI, ~60 fps) that the glass process
//! places right under its own windows. Never activated, never focused, click-through; it closes
//! itself after `seconds` even if the glass process dies.

use std::time::Instant;

use windows::{
    core::w,
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        System::LibraryLoader::GetModuleHandleW,
        UI::WindowsAndMessaging::*,
    },
};

static mut START: Option<Instant> = None;
static mut STILL: bool = false;

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_NCHITTEST => LRESULT(HTTRANSPARENT as isize),
            WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
            WM_TIMER => {
                let _ = InvalidateRect(Some(hwnd), None, false);
                LRESULT(0)
            }
            WM_ERASEBKGND => LRESULT(1),
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let hdc = BeginPaint(hwnd, &mut ps);
                let mut rc = RECT::default();
                let _ = GetClientRect(hwnd, &mut rc);
                let t = if STILL { 1.3 } else { (*std::ptr::addr_of!(START)).map(|s| s.elapsed().as_secs_f32()).unwrap_or(0.0) };
                let bg = CreateSolidBrush(COLORREF(0x00302020));
                FillRect(hdc, &rc, bg);
                let _ = DeleteObject(bg.into());
                // Bright bars sweeping across: large, high-contrast motion.
                let colors = [0x0000C8FFu32, 0x00FF7A3C, 0x0050E070, 0x00F0F0F0];
                for (i, c) in colors.iter().enumerate() {
                    let w = rc.right / 6;
                    let span = rc.right + w;
                    let x = ((t * 220.0 + i as f32 * span as f32 / 4.0) as i32 % span) - w;
                    let r = RECT { left: x, top: rc.bottom * i as i32 / 4, right: x + w, bottom: rc.bottom * (i as i32 + 1) / 4 + rc.bottom / 8 };
                    let b = CreateSolidBrush(COLORREF(*c));
                    FillRect(hdc, &r, b);
                    let _ = DeleteObject(b.into());
                }
                let _ = EndPaint(hwnd, &ps);
                LRESULT(0)
            }
            WM_DESTROY => {
                PostQuitMessage(0);
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wp, lp),
        }
    }
}

/// `insert_after`: the bottom-most of the glass process' windows; this one goes right under it.
/// `still`: paint once and never again (a static backdrop for the «screen still» runs).
pub fn run(insert_after: isize, x: i32, y: i32, w: i32, h: i32, seconds: u64, still: bool) {
    unsafe {
        START = Some(Instant::now());
        STILL = still;
        let hinst = GetModuleHandleW(None).unwrap();
        let class = w!("BakinProtoAnimator");
        let wc = WNDCLASSW { lpfnWndProc: Some(wndproc), hInstance: hinst.into(), lpszClassName: class, ..Default::default() };
        RegisterClassW(&wc);
        let hwnd = CreateWindowExW(
            WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TRANSPARENT,
            class,
            w!("Bakin proto animator"),
            WS_POPUP,
            x,
            y,
            w,
            h,
            None,
            None,
            Some(hinst.into()),
            None,
        )
        .unwrap();
        let _ = SetWindowPos(hwnd, Some(HWND(insert_after as *mut _)), x, y, w, h, SWP_NOACTIVATE | SWP_SHOWWINDOW);
        if !still {
            SetTimer(Some(hwnd), 1, 16, None);
        }
        SetTimer(Some(hwnd), 2, (seconds * 1000) as u32, None);
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            if msg.message == WM_TIMER && msg.wParam.0 == 2 {
                let _ = DestroyWindow(hwnd);
                continue;
            }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}
