//! What GPUI doesn't do, on the HWND it exposes: show without activating,
//! topmost, click-through (subclass + HTTRANSPARENT, or WS_EX_LAYERED |
//! WS_EX_TRANSPARENT), hit-test probing with messages (no real input),
//! foreground checks, monitor DPI, PrintWindow capture, private working set.
//!
//! Never: SetForegroundWindow, SetActiveWindow, SendInput, SetCursorPos.

use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use serde_json::{json, Value};
use windows::core::BOOL;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, EnumDisplayMonitors,
    GetDC, GetDIBits, GetMonitorInfoW, ReleaseDC, SelectObject, BITMAPINFO, BITMAPINFOHEADER,
    BI_RGB, DIB_RGB_COLORS, HDC, HMONITOR, MONITORINFOEXW,
};
use windows::Win32::Storage::Xps::{PrintWindow, PRINT_WINDOW_FLAGS};
use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX2};
use windows::Win32::System::Threading::GetCurrentProcess;
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::*;

pub fn hwnd_of(window: &gpui_kit::Window) -> HWND {
    match HasWindowHandle::window_handle(window).map(|h| h.as_raw()) {
        Ok(RawWindowHandle::Win32(h)) => HWND(h.hwnd.get() as *mut _),
        _ => HWND::default(),
    }
}

pub fn foreground() -> HWND {
    unsafe { GetForegroundWindow() }
}

pub fn ex_style(hwnd: HWND) -> u32 {
    unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32 }
}

pub fn style(hwnd: HWND) -> u32 {
    unsafe { GetWindowLongPtrW(hwnd, GWL_STYLE) as u32 }
}

pub fn window_rect(hwnd: HWND) -> RECT {
    let mut r = RECT::default();
    unsafe { GetWindowRect(hwnd, &mut r).ok() };
    r
}

pub fn client_rect_screen(hwnd: HWND) -> RECT {
    let mut r = RECT::default();
    unsafe {
        let _ = GetClientRect(hwnd, &mut r);
        let mut p = POINT { x: 0, y: 0 };
        let _ = windows::Win32::Graphics::Gdi::ClientToScreen(hwnd, &mut p);
        r.left += p.x;
        r.right += p.x;
        r.top += p.y;
        r.bottom += p.y;
    }
    r
}

/// Positions (physical px) and shows without activating: the window GPUI
/// created hidden (`show: false`) becomes visible after its first frame and
/// never takes the foreground. GPUI's own `activate()` would SendInput(Alt)
/// + SetForegroundWindow, so we never call it.
pub fn show_no_activate(hwnd: HWND, x: i32, y: i32, w: i32, h: i32) {
    unsafe {
        let _ = SetWindowPos(
            hwnd,
            None,
            x,
            y,
            w,
            h,
            SWP_NOACTIVATE | SWP_NOZORDER | SWP_SHOWWINDOW,
        );
    }
}

pub fn is_visible(hwnd: HWND) -> bool {
    unsafe { IsWindowVisible(hwnd).as_bool() }
}

pub fn set_topmost(hwnd: HWND, on: bool) -> bool {
    let after = if on { HWND_TOPMOST } else { HWND_NOTOPMOST };
    unsafe {
        SetWindowPos(
            hwnd,
            Some(after),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        )
        .is_ok()
    }
}

pub fn is_topmost(hwnd: HWND) -> bool {
    ex_style(hwnd) & WS_EX_TOPMOST.0 != 0
}

fn make_lparam(x: i32, y: i32) -> LPARAM {
    LPARAM(((y as u16 as u32) << 16 | (x as u16 as u32)) as isize)
}

/// WM_NCHITTEST sent to our own window at a screen point (no cursor moves).
pub fn nc_hit_test(hwnd: HWND, x: i32, y: i32) -> i32 {
    unsafe { SendMessageW(hwnd, WM_NCHITTEST, Some(WPARAM(0)), Some(make_lparam(x, y))).0 as i32 }
}

/// A WM_MOUSEMOVE message at a client point, so GPUI updates its hover hit
/// test (window control areas depend on it). Only a message to our window:
/// the real cursor doesn't move.
pub fn post_mouse_move(hwnd: HWND, cx: i32, cy: i32) {
    unsafe {
        let _ = PostMessageW(Some(hwnd), WM_MOUSEMOVE, WPARAM(0), make_lparam(cx, cy));
    }
}

pub fn ht_name(code: i32) -> &'static str {
    match code as u32 {
        x if x == HTCLIENT => "HTCLIENT",
        x if x == HTCAPTION => "HTCAPTION",
        x if x == HTCLOSE => "HTCLOSE",
        x if x == HTMAXBUTTON => "HTMAXBUTTON",
        x if x == HTMINBUTTON => "HTMINBUTTON",
        x if x == HTLEFT => "HTLEFT",
        x if x == HTRIGHT => "HTRIGHT",
        x if x == HTTOP => "HTTOP",
        x if x == HTBOTTOM => "HTBOTTOM",
        x if x == HTTOPLEFT => "HTTOPLEFT",
        x if x == HTTOPRIGHT => "HTTOPRIGHT",
        x if x == HTBOTTOMLEFT => "HTBOTTOMLEFT",
        x if x == HTBOTTOMRIGHT => "HTBOTTOMRIGHT",
        x if x == HTNOWHERE => "HTNOWHERE",
        _ if code == -1 => "HTTRANSPARENT",
        _ => "other",
    }
}

// ---------- click-through ----------

/// Width (physical px) of the mini window's left region that passes clicks.
static PASS_WIDTH: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(0);

unsafe extern "system" fn pass_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _id: usize,
    _data: usize,
) -> LRESULT {
    if msg == WM_NCHITTEST {
        let x = (lparam.0 & 0xffff) as i16 as i32;
        let r = window_rect(hwnd);
        if x - r.left < PASS_WIDTH.load(std::sync::atomic::Ordering::Relaxed) {
            return LRESULT(HTTRANSPARENT as isize);
        }
    }
    unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) }
}

/// Subclass (runs before GPUI's wndproc): HTTRANSPARENT on the left region.
pub fn subclass_pass_region(hwnd: HWND, width_px: i32) -> bool {
    PASS_WIDTH.store(width_px, std::sync::atomic::Ordering::Relaxed);
    unsafe { SetWindowSubclass(hwnd, Some(pass_proc), 0xBA4, 0).as_bool() }
}

pub fn remove_subclass(hwnd: HWND) -> bool {
    unsafe { RemoveWindowSubclass(hwnd, Some(pass_proc), 0xBA4).as_bool() }
}

/// Whole-window click-through: WS_EX_LAYERED | WS_EX_TRANSPARENT (+ alpha 255
/// so a layered window keeps drawing). Returns the ex-style after.
pub fn set_whole_click_through(hwnd: HWND, on: bool) -> u32 {
    unsafe {
        let mut ex = ex_style(hwnd);
        if on {
            ex |= WS_EX_LAYERED.0 | WS_EX_TRANSPARENT.0;
        } else {
            ex &= !(WS_EX_LAYERED.0 | WS_EX_TRANSPARENT.0);
        }
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex as isize);
        if on {
            let _ = SetLayeredWindowAttributes(
                hwnd,
                windows::Win32::Foundation::COLORREF(0),
                255,
                LWA_ALPHA,
            );
        }
        let _ = SetWindowPos(
            hwnd,
            None,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
        );
    }
    ex_style(hwnd)
}

/// WindowFromPoint from THIS thread (same-thread HTTRANSPARENT is honoured).
pub fn window_from_point(x: i32, y: i32) -> HWND {
    unsafe { WindowFromPoint(POINT { x, y }) }
}

pub fn root_of(hwnd: HWND) -> HWND {
    unsafe { GetAncestor(hwnd, GA_ROOT) }
}

// ---------- monitors ----------

unsafe extern "system" fn monitor_cb(m: HMONITOR, _: HDC, _: *mut RECT, data: LPARAM) -> BOOL {
    let out = unsafe { &mut *(data.0 as *mut Vec<Value>) };
    let mut info = MONITORINFOEXW::default();
    info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
    let (mut dx, mut dy) = (0u32, 0u32);
    unsafe {
        let _ = GetMonitorInfoW(m, &mut info as *mut _ as *mut _);
        let _ = GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
    }
    let r = info.monitorInfo.rcMonitor;
    let wk = info.monitorInfo.rcWork;
    let name = String::from_utf16_lossy(&info.szDevice).trim_end_matches('\0').to_string();
    out.push(json!({
        "device": name,
        "primary": info.monitorInfo.dwFlags & 1 != 0,
        "rect_px": [r.left, r.top, r.right - r.left, r.bottom - r.top],
        "work_px": [wk.left, wk.top, wk.right - wk.left, wk.bottom - wk.top],
        "dpi": dx,
        "scale": dx as f32 / 96.0,
    }));
    BOOL(1)
}

pub fn monitors() -> Vec<Value> {
    let mut out: Vec<Value> = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(monitor_cb), LPARAM(&mut out as *mut _ as isize));
    }
    out
}

pub fn window_dpi(hwnd: HWND) -> u32 {
    unsafe { windows::Win32::UI::HiDpi::GetDpiForWindow(hwnd) }
}

// ---------- capture ----------

pub struct Capture {
    pub w: u32,
    pub h: u32,
    pub rgba: Vec<u8>,
    pub ok: bool,
}

impl Capture {
    /// Share of pixels that are not (near) black.
    pub fn non_black_ratio(&self) -> f32 {
        if self.rgba.is_empty() {
            return 0.0;
        }
        let n = self.rgba.len() / 4;
        let lit = self
            .rgba
            .chunks_exact(4)
            .filter(|p| p[0] as u32 + p[1] as u32 + p[2] as u32 > 24)
            .count();
        lit as f32 / n as f32
    }

    pub fn png(&self) -> Vec<u8> {
        let mut buf = Vec::new();
        {
            let mut enc = png::Encoder::new(&mut buf, self.w, self.h);
            enc.set_color(png::ColorType::Rgba);
            enc.set_depth(png::BitDepth::Eight);
            if let Ok(mut wr) = enc.write_header() {
                let _ = wr.write_image_data(&self.rgba);
            }
        }
        buf
    }
}

pub const PW_RENDERFULLCONTENT: u32 = 0x2;

/// PrintWindow of our own window only.
pub fn print_window(hwnd: HWND, flags: u32) -> Capture {
    let r = window_rect(hwnd);
    let (w, h) = ((r.right - r.left).max(1), (r.bottom - r.top).max(1));
    unsafe {
        let screen = GetDC(None);
        let mem = CreateCompatibleDC(Some(screen));
        let bmp = CreateCompatibleBitmap(screen, w, h);
        let old = SelectObject(mem, bmp.into());
        let ok = PrintWindow(hwnd, mem, PRINT_WINDOW_FLAGS(flags)).as_bool();
        let mut bi = BITMAPINFO::default();
        bi.bmiHeader = BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        };
        let mut px = vec![0u8; (w * h * 4) as usize];
        GetDIBits(mem, bmp, 0, h as u32, Some(px.as_mut_ptr() as *mut _), &mut bi, DIB_RGB_COLORS);
        SelectObject(mem, old);
        let _ = DeleteObject(bmp.into());
        let _ = DeleteDC(mem);
        ReleaseDC(None, screen);
        // BGRA → RGBA, opaque
        for p in px.chunks_exact_mut(4) {
            p.swap(0, 2);
            p[3] = 255;
        }
        Capture { w: w as u32, h: h as u32, rgba: px, ok }
    }
}

// ---------- memory ----------

/// (private working set, working set, private bytes) in MB.
pub fn memory_mb() -> (f64, f64, f64) {
    unsafe {
        let mut c = PROCESS_MEMORY_COUNTERS_EX2::default();
        c.cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX2>() as u32;
        let _ = GetProcessMemoryInfo(
            GetCurrentProcess(),
            &mut c as *mut _ as *mut PROCESS_MEMORY_COUNTERS,
            c.cb,
        );
        let mb = |b: usize| b as f64 / 1_048_576.0;
        (mb(c.PrivateWorkingSetSize), mb(c.WorkingSetSize), mb(c.PrivateUsage))
    }
}
