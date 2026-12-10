//! What the mini needs of Windows that GPUI doesn't have (desktop/proto/shell/RESULTS.md Z4):
//! on top of other windows or not, clicks going through the whole window (the gaming mode:
//! `WS_EX_LAYERED | WS_EX_TRANSPARENT`, the only way that reaches other apps), and moving or
//! sizing the window **without activating it** (GPUI's own `resize` activates). Nothing here
//! takes the foreground. Off Windows every call does nothing.

#[cfg(windows)]
use windows::Win32::Foundation::HWND;

/// A window handle kept as a number (Send, Copy).
pub type Hwnd = isize;

#[cfg(windows)]
fn h(raw: Hwnd) -> HWND {
    HWND(raw as *mut _)
}

/// The window's HWND.
pub fn hwnd_of(window: &gpui::Window) -> Option<Hwnd> {
    #[cfg(windows)]
    {
        crate::window::hwnd(window).map(|h| h.0 as isize)
    }
    #[cfg(not(windows))]
    {
        let _ = window;
        None
    }
}

/// On top of every window (`true`) or a normal one, without activating it.
pub fn set_topmost(raw: Hwnd, on: bool) {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::UI::WindowsAndMessaging::{
            SetWindowPos, HWND_NOTOPMOST, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
        };
        let after = if on { HWND_TOPMOST } else { HWND_NOTOPMOST };
        let _ = SetWindowPos(h(raw), Some(after), 0, 0, 0, 0, SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE);
    }
    #[cfg(not(windows))]
    let _ = (raw, on);
}

/// Whether the window is on top of the others.
pub fn is_topmost(raw: Hwnd) -> bool {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::UI::WindowsAndMessaging::{GetWindowLongPtrW, GWL_EXSTYLE, WS_EX_TOPMOST};
        (GetWindowLongPtrW(h(raw), GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0) != 0
    }
    #[cfg(not(windows))]
    {
        let _ = raw;
        false
    }
}

/// Clicks go through the whole window to what's behind it (another app, a game) or not.
/// `WS_EX_LAYERED` (at full opacity) with `WS_EX_TRANSPARENT`: it keeps drawing with
/// DirectComposition (Z4 variant c).
pub fn set_click_through(raw: Hwnd, on: bool) {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::Foundation::COLORREF;
        use windows::Win32::UI::WindowsAndMessaging::{
            GetWindowLongPtrW, SetLayeredWindowAttributes, SetWindowLongPtrW, GWL_EXSTYLE, LWA_ALPHA, WS_EX_LAYERED,
            WS_EX_TRANSPARENT,
        };
        let ex = GetWindowLongPtrW(h(raw), GWL_EXSTYLE) as u32;
        let both = WS_EX_LAYERED.0 | WS_EX_TRANSPARENT.0;
        let next = if on { ex | both } else { ex & !both };
        if next != ex {
            SetWindowLongPtrW(h(raw), GWL_EXSTYLE, next as isize);
            if on {
                let _ = SetLayeredWindowAttributes(h(raw), COLORREF(0), 255, LWA_ALPHA);
            }
        }
    }
    #[cfg(not(windows))]
    let _ = (raw, on);
}

/// Whether clicks go through it now.
pub fn is_click_through(raw: Hwnd) -> bool {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::UI::WindowsAndMessaging::{GetWindowLongPtrW, GWL_EXSTYLE, WS_EX_TRANSPARENT};
        (GetWindowLongPtrW(h(raw), GWL_EXSTYLE) as u32 & WS_EX_TRANSPARENT.0) != 0
    }
    #[cfg(not(windows))]
    {
        let _ = raw;
        false
    }
}

/// The window's rectangle on screen, physical px: (x, y, w, h).
pub fn rect(raw: Hwnd) -> Option<(i32, i32, i32, i32)> {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::Foundation::RECT;
        use windows::Win32::UI::WindowsAndMessaging::GetWindowRect;
        let mut r = RECT::default();
        GetWindowRect(h(raw), &mut r).ok()?;
        Some((r.left, r.top, r.right - r.left, r.bottom - r.top))
    }
    #[cfg(not(windows))]
    {
        let _ = raw;
        None
    }
}

/// Moves and sizes the window (physical px, its whole rectangle) without activating it or
/// changing its place among the others. Call it from a task, not inside a GPUI update: the
/// window gets `WM_SIZE` at once.
///
/// Then it paints at once at the new size: GPUI resizes its swap chain on `WM_SIZE` but draws
/// on the next vsync, and in between Windows shows the old frame stretched to the new rectangle
/// (the song bar pulled tall when ⋯ opened, C770). `RDW_UPDATENOW` sends the `WM_PAINT` now, so
/// the new frame is usually there before the screen is composed again.
pub fn set_rect(raw: Hwnd, x: i32, y: i32, w: i32, hh: i32) {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::Graphics::Gdi::{RedrawWindow, RDW_INVALIDATE, RDW_UPDATENOW};
        use windows::Win32::UI::WindowsAndMessaging::{SetWindowPos, SWP_NOACTIVATE, SWP_NOZORDER};
        let _ = SetWindowPos(h(raw), None, x, y, w.max(1), hh.max(1), SWP_NOACTIVATE | SWP_NOZORDER);
        let _ = RedrawWindow(Some(h(raw)), None, None, RDW_INVALIDATE | RDW_UPDATENOW);
    }
    #[cfg(not(windows))]
    let _ = (raw, x, y, w, hh);
}

/// No frame at all, like the Tauri mini (`shadow: false`): GPUI opens a pop-up as an overlapped
/// window with a caption it hides, and Windows 11 draws its 1 px border, rounded corners and
/// shadow around the **whole** rectangle. At rest that is the bar's own edge; with ⋯ open the
/// window also holds the see-through room beside and around the menu, and the outline wrapped it
/// all: the «tab that grows too much» the user saw (QA C750). A plain `WS_POPUP` keeps only what
/// the view draws. The client area keeps its place and size on screen. From a task (like
/// [`set_rect`]): the window gets `WM_NCCALCSIZE`/`WM_SIZE` at once.
pub fn make_frameless(raw: Hwnd) {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::Foundation::{POINT, RECT};
        use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND};
        use windows::Win32::Graphics::Gdi::ClientToScreen;
        use windows::Win32::UI::WindowsAndMessaging::{
            GetClientRect, GetWindowLongPtrW, SetWindowLongPtrW, SetWindowPos, GWL_EXSTYLE, GWL_STYLE, SWP_FRAMECHANGED,
            SWP_NOACTIVATE, SWP_NOZORDER, WS_EX_CLIENTEDGE, WS_EX_DLGMODALFRAME, WS_EX_WINDOWEDGE, WS_POPUP,
        };
        if !has_frame(raw) {
            return;
        }
        let mut c = RECT::default();
        if GetClientRect(h(raw), &mut c).is_err() {
            return;
        }
        let mut at = POINT { x: 0, y: 0 };
        let _ = ClientToScreen(h(raw), &mut at);
        let style = GetWindowLongPtrW(h(raw), GWL_STYLE) as u32;
        SetWindowLongPtrW(h(raw), GWL_STYLE, ((style & !FRAME) | WS_POPUP.0) as isize);
        let ex = GetWindowLongPtrW(h(raw), GWL_EXSTYLE) as u32;
        let edges = WS_EX_WINDOWEDGE.0 | WS_EX_CLIENTEDGE.0 | WS_EX_DLGMODALFRAME.0;
        SetWindowLongPtrW(h(raw), GWL_EXSTYLE, (ex & !edges) as isize);
        let square = DWMWCP_DONOTROUND;
        let _ = DwmSetWindowAttribute(h(raw), DWMWA_WINDOW_CORNER_PREFERENCE, &square as *const _ as *const _, std::mem::size_of_val(&square) as u32);
        let _ = SetWindowPos(h(raw), None, at.x, at.y, c.right - c.left, c.bottom - c.top, SWP_FRAMECHANGED | SWP_NOACTIVATE | SWP_NOZORDER);
    }
    #[cfg(not(windows))]
    let _ = raw;
}

/// The styles that make Windows draw a frame (border, shadow, caption, resize edges).
#[cfg(windows)]
const FRAME: u32 = {
    use windows::Win32::UI::WindowsAndMessaging::{WS_BORDER, WS_CAPTION, WS_DLGFRAME, WS_SYSMENU, WS_THICKFRAME};
    WS_CAPTION.0 | WS_BORDER.0 | WS_DLGFRAME.0 | WS_THICKFRAME.0 | WS_SYSMENU.0
};

/// Whether Windows draws a frame around the window (see [`make_frameless`]).
pub fn has_frame(raw: Hwnd) -> bool {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::UI::WindowsAndMessaging::{GetWindowLongPtrW, GWL_STYLE};
        (GetWindowLongPtrW(h(raw), GWL_STYLE) as u32 & FRAME) != 0
    }
    #[cfg(not(windows))]
    {
        let _ = raw;
        false
    }
}

/// Whether Windows' display language is Spanish (for «auto»).
pub fn system_spanish() -> bool {
    #[cfg(windows)]
    {
        #[link(name = "kernel32")]
        extern "system" {
            fn GetUserDefaultUILanguage() -> u16;
        }
        // the primary language is the low 10 bits; LANG_SPANISH = 0x0a
        // SAFETY: a plain query without arguments or pointers
        unsafe { GetUserDefaultUILanguage() & 0x3ff == 0x0a }
    }
    #[cfg(not(windows))]
    {
        std::env::var("LANG").map(|l| l.starts_with("es")).unwrap_or(true)
    }
}
