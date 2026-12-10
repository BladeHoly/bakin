//! What the probe asks of Windows, always about **our own** window: a capture of it, messages
//! posted to it, its size and z-order (never activating it), and whether the foreground is ours.
//! Nothing here moves the cursor, injects input into the system or takes the foreground.

use windows::Win32::Foundation::{HWND, LPARAM, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    ClientToScreen, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, GetDC, GetDIBits, ReleaseDC,
    SelectObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS,
};
use windows::Win32::Storage::Xps::{PrintWindow, PRINT_WINDOW_FLAGS};
use windows::Win32::UI::WindowsAndMessaging::{
    GetClientRect, GetForegroundWindow, GetSystemMetrics, GetWindowRect, GetWindowThreadProcessId, IsIconic, IsWindowVisible,
    PostMessageW, SendMessageW, SetWindowPos, HWND_BOTTOM, WM_DPICHANGED, SM_CXVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, SWP_NOACTIVATE,
    SWP_NOMOVE, SWP_NOOWNERZORDER, SWP_NOSENDCHANGING, SWP_NOSIZE, SWP_NOZORDER,
    WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_RBUTTONDOWN, WM_RBUTTONUP,
};

/// `PrintWindow` flag: ask DWM for the composed content (DirectComposition / flip swap chains).
pub const PW_RENDERFULLCONTENT: u32 = 0x2;

pub fn hwnd(raw: isize) -> HWND {
    HWND(raw as *mut _)
}

/// Whether the foreground window belongs to this process.
pub fn foreground_is_ours() -> bool {
    // SAFETY: plain queries; a null foreground window gives pid 0.
    unsafe {
        let fg = GetForegroundWindow();
        if fg.0.is_null() {
            return false;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(fg, Some(&mut pid));
        pid == std::process::id()
    }
}

/// Shown and not minimized (a minimized window has nothing to print).
pub fn is_visible(h: HWND) -> bool {
    // SAFETY: queries on our own window handle.
    unsafe { IsWindowVisible(h).as_bool() && !IsIconic(h).as_bool() }
}

/// The client area in physical px: (screen x, screen y, width, height).
pub fn client_rect(h: HWND) -> (i32, i32, i32, i32) {
    // SAFETY: out-parameters for our own window.
    unsafe {
        let mut cr = RECT::default();
        let _ = GetClientRect(h, &mut cr);
        let mut o = POINT::default();
        let _ = ClientToScreen(h, &mut o);
        (o.x, o.y, cr.right - cr.left, cr.bottom - cr.top)
    }
}

pub fn window_rect(h: HWND) -> RECT {
    let mut r = RECT::default();
    // SAFETY: out-parameter for our own window.
    unsafe {
        let _ = GetWindowRect(h, &mut r);
    }
    r
}

/// Sends our window to the bottom of the z-order, without activating it: a test window never
/// covers what the user is looking at (a game in a window, a browser).
pub fn send_to_bottom(h: HWND) {
    // SAFETY: SetWindowPos on our own window with NOACTIVATE.
    unsafe {
        let _ = SetWindowPos(h, Some(HWND_BOTTOM), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER);
    }
}

/// `WS_EX_NOACTIVATE` on our window: when the user closes or minimizes the window they were in,
/// Windows hands the foreground to the next one in the z-order, and that could be the test window
/// (C176 failed that way while the user worked: 37 of 991 samples). With the style Windows skips
/// it; a call of ours that activates it (`SetForegroundWindow`, GPUI's `activate_window`) still
/// does, so C176 still catches Bakin taking the focus.
pub fn never_handed_the_foreground(h: HWND) {
    use windows::Win32::UI::WindowsAndMessaging::{GetWindowLongPtrW, SetWindowLongPtrW, GWL_EXSTYLE, WS_EX_NOACTIVATE};
    // SAFETY: reads and sets an extended style bit on our own window.
    unsafe {
        let ex = GetWindowLongPtrW(h, GWL_EXSTYLE);
        SetWindowLongPtrW(h, GWL_EXSTYLE, ex | WS_EX_NOACTIVATE.0 as isize);
    }
}

/// [`never_handed_the_foreground`] for every top-level window of this process (the mini, the
/// tray's, a dialog), as they come: C176 failed again on 2026-12-09 when the user closed their
/// own Bakin during a run with the mini open. The foreground watcher calls it every round.
pub fn mark_our_windows() {
    use windows::core::BOOL;
    use windows::Win32::UI::WindowsAndMessaging::{EnumWindows, GetWindowLongPtrW, GWL_EXSTYLE, WS_EX_NOACTIVATE};
    unsafe extern "system" fn each(h: HWND, _: LPARAM) -> BOOL {
        let mut pid = 0u32;
        // SAFETY: queries and a style bit on a window this process owns.
        unsafe {
            GetWindowThreadProcessId(h, Some(&mut pid));
            if pid == std::process::id() && GetWindowLongPtrW(h, GWL_EXSTYLE) & WS_EX_NOACTIVATE.0 as isize == 0 {
                never_handed_the_foreground(h);
            }
        }
        BOOL(1)
    }
    // SAFETY: the callback only touches windows of this process.
    unsafe {
        let _ = EnumWindows(Some(each), LPARAM(0));
    }
}

/// Another display scale for a test copy (B13: 150 % on a PC whose monitors are at 100 %): our
/// window gets the `WM_DPICHANGED` Windows sends when it moves to a monitor at `dpi`, with the
/// same place and the size scaled. GPUI takes the new scale factor from it; nothing changes on
/// the system. The caller sets the size it wants afterwards (`resize_client`).
pub fn emulate_dpi(h: HWND, dpi: u32, old_scale: f64) {
    let wr = window_rect(h);
    let k = dpi as f64 / 96.0 / old_scale;
    let r = RECT {
        left: wr.left,
        top: wr.top,
        right: wr.left + ((wr.right - wr.left) as f64 * k).round() as i32,
        bottom: wr.top + ((wr.bottom - wr.top) as f64 * k).round() as i32,
    };
    // SAFETY: our own window; `r` outlives the call (SendMessage returns once it's handled).
    unsafe {
        let _ = SendMessageW(h, WM_DPICHANGED, Some(WPARAM(((dpi << 16) | dpi) as usize)), Some(LPARAM(&r as *const RECT as isize)));
    }
}

/// Gives the client area `w`×`h` physical px, keeping the place, z-order and activation as they
/// are. (GPUI's `Window::resize` calls SetWindowPos without `SWP_NOACTIVATE`, which would
/// activate the window: never in a test.)
///
/// `SWP_NOSENDCHANGING`: no `WM_WINDOWPOSCHANGING`, so `DefWindowProc` doesn't clamp the size to
/// `MINMAXINFO.ptMaxTrackSize` (the virtual desktop plus the frame). A test window can then be
/// 1920 px wide on a PC whose only monitor is a vertical 1080 one (QA C730). GPUI doesn't handle
/// `WM_WINDOWPOSCHANGING` itself; it still gets `WM_WINDOWPOSCHANGED` and `WM_SIZE`.
pub fn resize_client(h: HWND, w: i32, hh: i32) {
    let wr = window_rect(h);
    let (_, _, cw, ch) = client_rect(h);
    let (dw, dh) = ((wr.right - wr.left) - cw, (wr.bottom - wr.top) - ch);
    // SAFETY: SetWindowPos on our own window, no activation, no z-order change.
    unsafe {
        let _ = SetWindowPos(
            h,
            None,
            0,
            0,
            w + dw,
            hh + dh,
            SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_NOSENDCHANGING,
        );
    }
}

/// Where [`move_off_desktop`] puts a window: 64 px to the right of the virtual desktop (every
/// monitor), at its top. Nothing of the window is on any screen, so it never shows over the
/// user's work whatever the monitors are.
pub fn off_desktop_origin(virtual_x: i32, virtual_y: i32, virtual_w: i32) -> (i32, i32) {
    (virtual_x + virtual_w + 64, virtual_y)
}

/// Moves our window off every monitor (QA C730), without activating it or changing the z-order.
/// Windows and GPUI keep drawing it (DirectComposition), and `PrintWindow` still captures it.
/// Without `SWP_NOSENDCHANGING`, nothing clamps a position anyway; it's there so the size stays
/// what it was.
pub fn move_off_desktop(h: HWND) {
    // SAFETY: plain metrics, and SetWindowPos on our own window with NOACTIVATE.
    unsafe {
        let (x, y) = off_desktop_origin(
            GetSystemMetrics(SM_XVIRTUALSCREEN),
            GetSystemMetrics(SM_YVIRTUALSCREEN),
            GetSystemMetrics(SM_CXVIRTUALSCREEN),
        );
        let _ = SetWindowPos(
            h,
            None,
            x,
            y,
            0,
            0,
            SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_NOSENDCHANGING,
        );
    }
}

/// What happens to the window from outside, as Windows would do it, never activating it (QA
/// C1001): `minimize` / `restore` (`SW_SHOWMINNOACTIVE` / `SW_SHOWNOACTIVATE`, with DWM's
/// transitions off for this window so nothing flies across the screen), `hide` / `show` (the
/// tray's: `SW_HIDE`, then Bakin's own `SetWindowPos` with `SWP_SHOWWINDOW`), `maximize` /
/// `unmaximize` (the `WS_MAXIMIZE` state and the `WM_SIZE` Windows sends for it, in place: a real
/// maximize would bring the window onto a monitor and activate it), and the system's own
/// messages `theme`, `settings`, `composition` (not `WM_DISPLAYCHANGE`: GPUI logs «No monitor
/// detected!» for a window off every monitor). Called from the probe's thread: the
/// messages are sent to the window's thread the way Windows sends them.
pub fn window_op(h: HWND, op: &str) -> Result<(), String> {
    use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_TRANSITIONS_FORCEDISABLED};
    use windows::Win32::UI::WindowsAndMessaging::{
        GetWindowLongPtrW, SetWindowLongPtrW, ShowWindow, GWL_STYLE, SWP_SHOWWINDOW, SW_HIDE, SW_SHOWMINNOACTIVE, SW_SHOWNOACTIVATE,
        WM_DWMCOMPOSITIONCHANGED, WM_SETTINGCHANGE, WM_THEMECHANGED, WS_MAXIMIZE,
    };
    let send = |m: u32, wp: usize, lp: isize| {
        // SAFETY: a message to our own window; `lp` points to data that outlives the call.
        unsafe { SendMessageW(h, m, Some(WPARAM(wp)), Some(LPARAM(lp))) };
    };
    let zoom = |on: bool| {
        let r = window_rect(h);
        // SAFETY: our own window's style and place, without activating or reordering it.
        unsafe {
            let style = GetWindowLongPtrW(h, GWL_STYLE);
            let max = WS_MAXIMIZE.0 as isize;
            SetWindowLongPtrW(h, GWL_STYLE, if on { style | max } else { style & !max });
            // a pixel taller (and back): Windows sends WM_SIZE only when the size changes, and
            // then with the new state (SIZE_MAXIMIZED while WS_MAXIMIZE is on)
            let grow = if on { 1 } else { -1 };
            let _ = SetWindowPos(h, None, r.left, r.top, r.right - r.left, r.bottom - r.top + grow, SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER);
        }
    };
    // SAFETY (each arm): our own window, nothing activated.
    match op {
        "minimize" => unsafe {
            let on = 1i32;
            let _ = DwmSetWindowAttribute(h, DWMWA_TRANSITIONS_FORCEDISABLED, &on as *const i32 as *const _, 4);
            let _ = ShowWindow(h, SW_SHOWMINNOACTIVE);
        },
        "restore" => unsafe {
            let _ = ShowWindow(h, SW_SHOWNOACTIVATE);
        },
        "hide" => unsafe {
            let _ = ShowWindow(h, SW_HIDE);
        },
        "show" => unsafe {
            let _ = SetWindowPos(h, None, 0, 0, 0, 0, SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_SHOWWINDOW);
        },
        "maximize" => zoom(true),
        "unmaximize" => zoom(false),
        "theme" => send(WM_THEMECHANGED, 0, 0),
        "settings" => {
            let area: Vec<u16> = "ImmersiveColorSet\0".encode_utf16().collect();
            send(WM_SETTINGCHANGE, 0, area.as_ptr() as isize);
        }
        "composition" => send(WM_DWMCOMPOSITIONCHANGED, 0, 0),
        other => return Err(format!("op desconocida: {other} (minimize, restore, hide, show, maximize, unmaximize, theme, settings, composition)")),
    }
    Ok(())
}

/// Whether the window is minimized / maximized / shown.
pub fn window_state(h: HWND) -> (bool, bool, bool) {
    use windows::Win32::UI::WindowsAndMessaging::IsZoomed;
    // SAFETY: queries on our own window.
    unsafe { (IsIconic(h).as_bool(), IsZoomed(h).as_bool(), IsWindowVisible(h).as_bool()) }
}

/// The hit-test code our window answers at a client point (physical px): what Windows asks before
/// it picks the pointer (`WM_NCHITTEST`, screen coordinates). From the probe's thread, the way
/// Windows sends it (GPUI answers it with its own state, outside any update).
pub fn hit_test(h: HWND, x: i32, y: i32) -> isize {
    use windows::Win32::UI::WindowsAndMessaging::WM_NCHITTEST;
    let (sx, sy, _, _) = client_rect(h);
    // SAFETY: a message to our own window.
    unsafe { SendMessageW(h, WM_NCHITTEST, Some(WPARAM(0)), Some(lparam(sx + x, sy + y))).0 }
}

/// The pointer our window sets for a hit-test code (QA C1003): its `WM_SETCURSOR` answer, read back
/// with `GetCursor`. **On the window's own thread** (the cursor is per thread): the thread's cursor
/// changes, the screen's doesn't (the user's mouse is never over a test window, which is off every
/// monitor). The name is GPUI's `CursorStyle` for that system cursor.
pub fn cursor_for_hit(h: HWND, ht: isize) -> String {
    use windows::Win32::UI::WindowsAndMessaging::{
        GetCursor, LoadCursorW, IDC_APPSTARTING, IDC_ARROW, IDC_CROSS, IDC_HAND, IDC_IBEAM, IDC_NO, IDC_SIZEALL, IDC_SIZENESW, IDC_SIZENS,
        IDC_SIZENWSE, IDC_SIZEWE, WM_MOUSEMOVE, WM_SETCURSOR,
    };
    // SAFETY: a message to our own window on its own thread (GPUI answers WM_SETCURSOR from its
    // state cells only), then plain cursor queries.
    unsafe {
        let lp = ((WM_MOUSEMOVE as isize) << 16) | (ht & 0xffff);
        SendMessageW(h, WM_SETCURSOR, Some(WPARAM(h.0 as usize)), Some(LPARAM(lp)));
        let now = GetCursor();
        if now.0.is_null() {
            return "None".into();
        }
        for (id, name) in [
            (IDC_HAND, "PointingHand"),
            (IDC_IBEAM, "IBeam"),
            (IDC_ARROW, "Arrow"),
            (IDC_SIZEWE, "ResizeLeftRight"),
            (IDC_SIZENS, "ResizeUpDown"),
            (IDC_SIZENWSE, "ResizeUpLeftDownRight"),
            (IDC_SIZENESW, "ResizeUpRightDownLeft"),
            (IDC_SIZEALL, "ResizeAll"),
            (IDC_CROSS, "Crosshair"),
            (IDC_NO, "OperationNotAllowed"),
            (IDC_APPSTARTING, "AppStarting"),
        ] {
            if LoadCursorW(None, id).is_ok_and(|c| c.0 == now.0) {
                return name.into();
            }
        }
        // not one of the system's (GPUI only loads those)
        format!("{:p}", now.0)
    }
}

fn lparam(x: i32, y: i32) -> LPARAM {
    LPARAM((((y as u32 & 0xffff) << 16) | (x as u32 & 0xffff)) as isize)
}

/// Mouse messages posted to our window at client coordinates (physical px): the window's own
/// hit-testing runs, the real cursor doesn't move and nothing is activated. A press is always
/// followed by its release (GPUI captures the mouse on the press and releases it on the release).
pub fn post_mouse(h: HWND, kind: &str, x: i32, y: i32, wheel: i32) -> Result<(), String> {
    const MK_LBUTTON: usize = 0x1;
    const MK_RBUTTON: usize = 0x2;
    let at = lparam(x, y);
    let post = |msg, wp: usize, lp: LPARAM| {
        // SAFETY: posting a message to our own window.
        unsafe { PostMessageW(Some(h), msg, WPARAM(wp), lp) }.map_err(|e| e.to_string())
    };
    match kind {
        "move" => post(WM_MOUSEMOVE, 0, at),
        "click" => {
            post(WM_MOUSEMOVE, 0, at)?;
            post(WM_LBUTTONDOWN, MK_LBUTTON, at)?;
            post(WM_LBUTTONUP, 0, at)
        }
        "right" => {
            post(WM_MOUSEMOVE, 0, at)?;
            post(WM_RBUTTONDOWN, MK_RBUTTON, at)?;
            post(WM_RBUTTONUP, 0, at)
        }
        "wheel" => {
            post(WM_MOUSEMOVE, 0, at)?;
            // WM_MOUSEWHEEL carries screen coordinates; delta in the high word of wParam
            let (sx, sy, _, _) = client_rect(h);
            let wp = (wheel as i16 as u16 as usize) << 16;
            post(WM_MOUSEWHEEL, wp, lparam(sx + x, sy + y))
        }
        "double" => {
            // two clicks in a row: GPUI counts them itself (click_count 2)
            post(WM_MOUSEMOVE, 0, at)?;
            post(WM_LBUTTONDOWN, MK_LBUTTON, at)?;
            post(WM_LBUTTONUP, 0, at)?;
            post(WM_LBUTTONDOWN, MK_LBUTTON, at)?;
            post(WM_LBUTTONUP, 0, at)
        }
        // WM_MOUSELEAVE (in KeyboardAndMouse, which this crate doesn't bind)
        "leave" => post(0x02A3, 0, LPARAM(0)),
        other => Err(format!("kind desconocido: {other} (move, click, double, right, wheel, leave)")),
    }
}

/// One capture of our window.
pub struct Capture {
    pub w: u32,
    pub h: u32,
    pub rgba: Vec<u8>,
    pub printed: bool,
}

impl Capture {
    /// Share of pixels that aren't (near) black.
    pub fn lit(&self) -> f64 {
        let n = (self.rgba.len() / 4).max(1);
        let lit = self.rgba.as_chunks::<4>().0.iter().filter(|p| p[0] as u32 + p[1] as u32 + p[2] as u32 > 24).count();
        lit as f64 / n as f64
    }

    /// The (x, y, w, h) part, clamped.
    pub fn crop(&self, x: u32, y: u32, w: u32, h: u32) -> Capture {
        let (x, y) = (x.min(self.w), y.min(self.h));
        let (w, h) = (w.min(self.w - x), h.min(self.h - y));
        let mut rgba = Vec::with_capacity((w * h * 4) as usize);
        for row in y..y + h {
            let s = ((row * self.w + x) * 4) as usize;
            rgba.extend_from_slice(&self.rgba[s..s + (w * 4) as usize]);
        }
        Capture { w, h, rgba, printed: self.printed }
    }

    pub fn png(&self) -> Vec<u8> {
        let mut out = std::io::Cursor::new(Vec::new());
        if let Some(img) = image::RgbaImage::from_raw(self.w, self.h, self.rgba.clone()) {
            let _ = img.write_to(&mut out, image::ImageFormat::Png);
        }
        out.into_inner()
    }
}

/// `PrintWindow` of our window (with `flags`), cropped to the client area. Called off the UI
/// thread: PrintWindow sends our window a message and waits for it.
pub fn print_client(h: HWND, flags: u32) -> Capture {
    let wr = window_rect(h);
    let (cx, cy, cw, ch) = client_rect(h);
    let (w, hh) = ((wr.right - wr.left).max(1), (wr.bottom - wr.top).max(1));
    // SAFETY: a memory DC and bitmap of the window's size, released below; GetDIBits reads
    // exactly w×h 32-bit pixels into a buffer of that size.
    let (px, printed) = unsafe {
        let screen = GetDC(None);
        let mem = CreateCompatibleDC(Some(screen));
        let bmp = CreateCompatibleBitmap(screen, w, hh);
        let old = SelectObject(mem, bmp.into());
        let printed = PrintWindow(h, mem, PRINT_WINDOW_FLAGS(flags)).as_bool();
        let mut bi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -hh,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut px = vec![0u8; (w * hh * 4) as usize];
        GetDIBits(mem, bmp, 0, hh as u32, Some(px.as_mut_ptr() as *mut _), &mut bi, DIB_RGB_COLORS);
        SelectObject(mem, old);
        let _ = DeleteObject(bmp.into());
        let _ = DeleteDC(mem);
        ReleaseDC(None, screen);
        (px, printed)
    };
    let mut rgba = px;
    for p in rgba.as_chunks_mut::<4>().0 {
        p.swap(0, 2);
        p[3] = 255;
    }
    let full = Capture { w: w as u32, h: hh as u32, rgba, printed };
    // the window rect includes DWM's invisible resize frame: keep the client area only
    let (x0, y0) = ((cx - wr.left).max(0) as u32, (cy - wr.top).max(0) as u32);
    full.crop(x0, y0, cw.max(0) as u32, ch.max(0) as u32)
}
