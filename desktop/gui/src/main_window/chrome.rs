//! The window's chrome (PAR §1): Bakin's own caption buttons (`.win-controls`: round chips, no
//! pill behind them; «Cerrar» red on hover), the drag areas, where it opens and how it remembers
//! its place.
//!
//! The buttons are window-control areas: Windows hit-tests them as `HTMINBUTTON`, `HTMAXBUTTON`
//! (Windows 11's snap layouts) and `HTCLOSE`, the rest of the top row as `HTCAPTION` (drag, double
//! click maximizes, Alt+Space); the frameless window keeps DWM's shadow and its 8 resize edges
//! (Z1). They aren't tab stops, like any window's caption buttons.

use gpui::{div, prelude::*, px, AnyElement, App, Bounds, Pixels, SharedString, Window, WindowControlArea};

use super::prefs::Placement;
use crate::bakin::{icon, icons, REM};
use crate::registry::{self, Meta, Role};
use crate::{color, tokens};

/// The main window's size the first time (`tauri.conf.json`).
pub const DEFAULT_W: f32 = 1280.0;
pub const DEFAULT_H: f32 = 840.0;

/// `.win-controls .gm-chip-round { width: 2.3rem }` (2rem under 640 px), `--tb-h` tall.
pub fn caption_w(tiny: bool) -> f32 {
    if tiny {
        2.0 * REM
    } else {
        2.3 * REM
    }
}

/// «Minimizar», «Maximizar»/«Restaurar» (its icon follows the window) and «Cerrar».
pub fn controls(maximized: bool, tiny: bool) -> AnyElement {
    let w = caption_w(tiny);
    let (max_svg, max_label) = if maximized { (icons::WIN_RESTORE, crate::main_window::t("Restaurar")) } else { (icons::WIN_MAX, crate::main_window::t("Maximizar")) };
    div()
        .id("win-controls")
        .flex()
        .flex_none()
        .items_center()
        .gap(px(tokens::SP_2))
        // the drag layer under the bar must not take these (they're areas of their own)
        .occlude()
        .child(glyph_caption("win-min", icons::WIN_MIN, crate::main_window::t("Minimizar"), WindowControlArea::Min, false, w))
        .child(glyph_caption("win-max", max_svg, max_label, WindowControlArea::Max, false, w))
        .child(glyph_caption("win-close", icons::WIN_CLOSE, crate::main_window::t("Cerrar"), WindowControlArea::Close, true, w))
        .into_any_element()
}

/// A caption button whose icon takes the hover's ink (white on «Cerrar»'s red).
fn glyph_caption(id: &'static str, svg: &'static str, label: SharedString, area: WindowControlArea, close: bool, w: f32) -> AnyElement {
    let group: SharedString = format!("{id}#g").into();
    div()
        .id(id)
        .accessibility_id(id)
        .aria_label(label.clone())
        .group(group.clone())
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .w(px(w))
        .h(px(2.5 * REM))
        .rounded(px(tokens::R_PILL))
        .when(!close, |d| d.hover(|s| s.bg(color(tokens::GM_CHIP_FILL_HOVER))))
        .when(close, |d| d.hover(|s| s.bg(color(tokens::C_CLOSE))))
        .window_control_area(area)
        .child(
            icon(svg, 15.0, tokens::GM_INK).when(close, |s| s.group_hover(group.clone(), |st| st.text_color(color(tokens::C_WHITE)))),
        )
        .child(registry::overlay(Meta::new(id, Role::Caption).label(label)))
        .into_any_element()
}

/// A drag area (`data-tauri-drag-region`): everything of the top row that isn't a control.
pub fn drag_layer() -> AnyElement {
    div()
        .id("top-drag")
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .window_control_area(WindowControlArea::Drag)
        .child(registry::overlay(Meta::new("top-drag", Role::Caption).label("Bakin")))
        .into_any_element()
}

/// Where the main window opens: the remembered place if it's still on a screen, else centred at
/// 1280×840 (`size` from `--size`, `at` from `--at`: test runs).
pub fn initial_bounds(saved: Option<Placement>, size: Option<(f32, f32)>, at: Option<(f32, f32)>, cx: &App) -> (Bounds<Pixels>, bool) {
    if size.is_none() && at.is_none() {
        if let Some(p) = saved {
            let on_screen = cx.displays().iter().any(|d| d.bounds().contains(&p.bounds.center()));
            if on_screen {
                return (p.bounds, p.maximized);
            }
        }
    }
    let (w, h) = size.unwrap_or((DEFAULT_W, DEFAULT_H));
    let b = match at {
        Some((x, y)) => Bounds { origin: gpui::point(px(x), px(y)), size: gpui::size(px(w), px(h)) },
        None => crate::window::centered(cx, w, h),
    };
    (b, false)
}

/// The window's place now, to remember: its restored bounds and whether it's maximized.
pub fn placement(window: &Window) -> Placement {
    match window.window_bounds() {
        gpui::WindowBounds::Windowed(b) => Placement { bounds: b, maximized: false },
        gpui::WindowBounds::Maximized(b) | gpui::WindowBounds::Fullscreen(b) => Placement { bounds: b, maximized: true },
    }
}

/// Maximizes the window **without activating it**: GPUI's `zoom_window` (and any `ShowWindow`
/// with `SW_MAXIMIZE`) activates, which would take the foreground from a game (A6). Windows
/// counts a window with `WS_MAXIMIZE` that covers its monitor's work area as maximized
/// (`IsZoomed`, the restore button, snap); its restored place stays the one it had.
pub fn maximize_quietly(window: &Window) {
    #[cfg(windows)]
    if let Some(h) = crate::window::hwnd(window) {
        use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST};
        use windows::Win32::UI::WindowsAndMessaging::{
            GetWindowLongPtrW, SetWindowLongPtrW, SetWindowPos, GWL_STYLE, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOZORDER,
            WS_MAXIMIZE,
        };
        // SAFETY: our own window's HWND; plain Win32 calls with stack values.
        unsafe {
            let mon = MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST);
            let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
            if !GetMonitorInfoW(mon, &mut mi).as_bool() {
                return;
            }
            // a maximized window's rect overhangs the work area by its resize frame (GPUI's
            // WM_NCCALCSIZE takes it back off when the window is zoomed)
            let f = frame_px(window);
            let w = mi.rcWork;
            let style = GetWindowLongPtrW(h, GWL_STYLE);
            SetWindowLongPtrW(h, GWL_STYLE, style | WS_MAXIMIZE.0 as isize);
            let _ = SetWindowPos(
                h,
                None,
                w.left - f,
                w.top - f,
                w.right - w.left + 2 * f,
                w.bottom - w.top + 2 * f,
                SWP_NOACTIVATE | SWP_NOZORDER | SWP_FRAMECHANGED,
            );
        }
    }
    #[cfg(not(windows))]
    let _ = window;
}

/// The resize frame + padded border at the window's scale (8 px at 100 %).
#[cfg(windows)]
fn frame_px(window: &Window) -> i32 {
    use windows::Win32::UI::HiDpi::GetSystemMetricsForDpi;
    use windows::Win32::UI::WindowsAndMessaging::{SM_CXPADDEDBORDER, SM_CXSIZEFRAME};
    let dpi = (96.0 * window.scale_factor()).round() as u32;
    // SAFETY: plain metric queries.
    unsafe { GetSystemMetricsForDpi(SM_CXSIZEFRAME, dpi) + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi) }
}
