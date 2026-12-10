//! Bakin's windows on Windows (PLAN-1.0 A1, A6; desktop/proto/shell/RESULTS.md Z1, Z4).
//!
//! * [`options`]: frameless (`appears_transparent`: DWM keeps the shadow, snap and the 8 resize
//!   edges), opened **without focus**: GPUI shows it with `SW_SHOWNOACTIVATE` and draws the first
//!   frame inside `open_window`, so the foreground stays where the user has it (a game).
//!   Not `show: false` + showing it ourselves: GPUI keeps the requested place and size of a
//!   hidden window until `activate()` (the call we never make), so it appears at Windows'
//!   default place and size (found in α1; likely the black window of Z6 too).
//! * [`show_without_activating`]: shows again a window that was hidden (to the tray) with
//!   `SWP_NOACTIVATE`, keeping its size and place (the prototype's way, Z1).
//! * [`bring_to_front`]: **the only caller of `activate_window`** in Bakin (GPUI's activate
//!   injects an Alt keystroke and calls `SetForegroundWindow`: TEST §0.4, §2.3). Only after a
//!   gesture of the user (tray, hotkey, second instance) and **never when `BAKIN_HOME` is set**
//!   (test copies). A test greps the workspace so nobody else calls it (R40).

use gpui::{
    point, px, size, App, Bounds, Pixels, Size, TitlebarOptions, Window, WindowBackgroundAppearance, WindowBounds,
    WindowKind, WindowOptions,
};

/// Bakin's minimum window (DESIGN §4).
pub const MIN_W: f32 = 520.0;
pub const MIN_H: f32 = 560.0;

/// Options for a Bakin window: frameless with our own title bar, shown without activating.
pub fn options(bounds: Bounds<Pixels>, title: &str) -> WindowOptions {
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: Some(TitlebarOptions {
            title: Some(title.to_string().into()),
            appears_transparent: true,
            traffic_light_position: None,
        }),
        focus: false,
        show: true,
        kind: WindowKind::Normal,
        is_resizable: true,
        window_background: WindowBackgroundAppearance::Opaque,
        window_min_size: Some(size(px(MIN_W), px(MIN_H))),
        ..Default::default()
    }
}

/// A window of `w`×`h` logical px, centered on the primary display's area if GPUI knows it.
pub fn centered(cx: &App, w: f32, h: f32) -> Bounds<Pixels> {
    let sz: Size<Pixels> = size(px(w), px(h));
    match cx.primary_display() {
        Some(d) => Bounds::centered_at(d.bounds().center(), sz),
        None => Bounds { origin: point(px(80.), px(80.)), size: sz },
    }
}

/// Whether this is a test copy (`BAKIN_HOME` set): it never takes the foreground.
pub fn is_test_copy() -> bool {
    std::env::var_os("BAKIN_HOME").is_some_and(|v| !v.is_empty())
}

/// Why Bakin may come to the front: only something the user just did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gesture {
    /// Clicked the tray icon or its «Mostrar Bakin».
    Tray,
    /// Pressed Bakin's global hotkey.
    Hotkey,
    /// Opened Bakin again (or a `bakin://` link) while it was running.
    SecondInstance,
}

/// What [`bring_to_front`] did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrontOutcome {
    Activated,
    /// `BAKIN_HOME` is set: shown without activating instead.
    TestCopy,
}

/// The decision, apart from the window, so it can be tested.
pub fn may_activate(_gesture: Gesture, test_copy: bool) -> bool {
    !test_copy
}

/// What [`bring_to_front`] does, in order (tested apart from a window).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrontStep {
    /// [`show_without_activating`]: a window hidden in the tray is on screen again
    Show,
    /// GPUI's `activate_window`: restored if minimized, focused, in front
    Activate,
}

/// The steps for a gesture. Showing always comes first (QA C1007): GPUI's activate restores a
/// *minimized* window but never shows a *hidden* one (`SetActiveWindow` / `SetForegroundWindow`
/// on a window Windows doesn't show), so «Abrir Bakin», a click on the icon and a second launch
/// did nothing at all with Bakin in the tray — only in the user's Bakin, since a test copy
/// always took the show-only path.
pub fn front_steps(gesture: Gesture, test_copy: bool) -> &'static [FrontStep] {
    if may_activate(gesture, test_copy) {
        &[FrontStep::Show, FrontStep::Activate]
    } else {
        &[FrontStep::Show]
    }
}

/// Brings the window to the front after a user gesture. **The only place in Bakin that calls
/// `activate_window`** (see the module docs). In a test copy it just shows the window without
/// activating it.
///
/// Nothing here runs synchronously against the window (QA C1013): the show is posted
/// ([`show_without_activating`]) and the activation waits on a task until Windows really shows
/// it, so no window message reaches GPUI while the caller holds the app.
pub fn bring_to_front(window: &mut Window, cx: &mut App, gesture: Gesture) -> FrontOutcome {
    let steps = front_steps(gesture, is_test_copy());
    if steps.contains(&FrontStep::Show) {
        show_without_activating(window);
    }
    if !steps.contains(&FrontStep::Activate) {
        return FrontOutcome::TestCopy;
    }
    #[cfg(windows)]
    let raw = hwnd(window).map(|h| h.0 as isize);
    #[cfg(not(windows))]
    let raw: Option<isize> = None;
    window
        .spawn(cx, async move |cx| {
            // GPUI's activate restores a minimized window but never shows a hidden one (C1007):
            // the posted show first (a few frames at most)
            for _ in 0..30 {
                if raw.is_none_or(is_visible) {
                    break;
                }
                cx.background_executor().timer(std::time::Duration::from_millis(16)).await;
            }
            let _ = cx.update(|window, _| window.activate_window());
        })
        .detach();
    FrontOutcome::Activated
}

/// Whether Windows shows the window (minimized counts: GPUI's activate restores that).
fn is_visible(raw: isize) -> bool {
    #[cfg(windows)]
    {
        use windows::Win32::UI::WindowsAndMessaging::IsWindowVisible;
        // SAFETY: IsWindowVisible takes any value; a stale handle is just «no»
        unsafe { IsWindowVisible(windows::Win32::Foundation::HWND(raw as *mut _)).as_bool() }
    }
    #[cfg(not(windows))]
    {
        let _ = raw;
        true
    }
}

/// The window's HWND.
#[cfg(windows)]
pub fn hwnd(window: &Window) -> Option<windows::Win32::Foundation::HWND> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    match HasWindowHandle::window_handle(window).ok()?.as_raw() {
        RawWindowHandle::Win32(h) => Some(windows::Win32::Foundation::HWND(h.hwnd.get() as *mut _)),
        _ => None,
    }
}

/// Whether a logged error is GPUI's own redraw or post to a window that was already closed
/// (QA C510): `Invalid window handle` (`0x80070578`) from `gpui-pre-windows`' `platform.rs`.
///
/// GPUI destroys a removed window's HWND later, in a task, and drops it from its list of windows
/// only when a message posted at `WM_DESTROY` comes round. Its VSync thread (`RedrawWindow` on every
/// listed window, `platform.rs:502` in 0.3.11) and its broadcasts (`post_message`, e.g. a cursor
/// change) still reach the dead HWND in that gap and `log_err` it. Nothing of Bakin's is redrawn
/// and nothing is lost (the call simply fails), and our code can't close that gap: it's GPUI's
/// thread and list. So the shell log and the probe's «sin pánicos ni errores» leave exactly this
/// record out; any other error, or this code from anywhere else, still counts. Matched by the
/// HRESULT, not the message, which Windows translates.
pub fn is_gpui_redraw_of_a_closed_window(file: Option<&str>, text: &str) -> bool {
    let Some(file) = file else { return false };
    let file = file.replace('\\', "/");
    file.contains("gpui-pre-windows") && file.ends_with("/platform.rs") && text.contains("0x80070578")
}

/// Removes `window` and runs `then` only once GPUI has let go of it: until the HWND is gone, then
/// one more turn, which runs after GPUI's own `WM_DESTROY` message, so the next window (the full
/// one after the mini's ⤢) never shares a frame with a half-closed one. (The «Invalid window
/// handle» of C510 is GPUI's VSync, not this: see [`is_gpui_redraw_of_a_closed_window`].)
pub fn remove_then(window: &mut Window, cx: &mut App, then: impl FnOnce(&mut App) + 'static) {
    #[cfg(windows)]
    let raw = hwnd(window).map(|h| h.0 as isize);
    #[cfg(not(windows))]
    let raw: Option<isize> = None;
    window.remove_window();
    cx.spawn(async move |cx| {
        for _ in 0..150 {
            cx.background_executor().timer(std::time::Duration::from_millis(16)).await;
            if !raw.is_some_and(is_window) {
                break;
            }
        }
        cx.background_executor().timer(std::time::Duration::from_millis(16)).await;
        let _ = cx.update(then);
    })
    .detach();
}

fn is_window(raw: isize) -> bool {
    #[cfg(windows)]
    {
        use windows::Win32::UI::WindowsAndMessaging::IsWindow;
        // SAFETY: IsWindow takes any value; a stale handle is just «no»
        unsafe { IsWindow(Some(windows::Win32::Foundation::HWND(raw as *mut _))).as_bool() }
    }
    #[cfg(not(windows))]
    {
        let _ = raw;
        false
    }
}

/// Shows a hidden window again without activating it: it keeps its size, place and state
/// (`SW_SHOWNA`) and the foreground doesn't move.
///
/// Posted (`ShowWindowAsync`), never done on the spot (QA C1013): a synchronous show sends the
/// window its size, position and visibility messages right away, and GPUI answers each one by
/// borrowing the app — which the caller (a click, the tray's task, the mini's ⤢) still holds:
/// «RefCell already borrowed» in the log for that burst. Posted, Windows shows it on the next turn
/// of the message loop, outside any update.
pub fn show_without_activating(window: &Window) {
    #[cfg(windows)]
    if let Some(h) = hwnd(window) {
        use windows::Win32::UI::WindowsAndMessaging::{ShowWindowAsync, SW_SHOWNA};
        // SAFETY: our own window's handle; the call only posts
        unsafe {
            let _ = ShowWindowAsync(h, SW_SHOWNA);
        }
    }
    #[cfg(not(windows))]
    let _ = window;
}

/// The window's edge (DESIGN §3; the Tauri app's `quiet_window_border`, PAR §1): Windows 11 draws
/// a 1 px border around a frameless window that has a shadow; Bakin makes it a quiet hairline that
/// matches the glass rims, rgb(42, 44, 50). The 8 resize edges and the snap layouts are Windows'
/// own (the frameless window keeps them: Z1), so there's nothing else to draw.
pub const BORDER_RGB: (u8, u8, u8) = (42, 44, 50);

/// A Windows COLORREF (0x00BBGGRR).
pub fn colorref((r, g, b): (u8, u8, u8)) -> u32 {
    r as u32 | (g as u32) << 8 | (b as u32) << 16
}

/// Sets the window's edge to [`BORDER_RGB`]. Fails quietly before Windows 11 (no such attribute).
pub fn quiet_border(window: &Window) {
    #[cfg(windows)]
    if let Some(h) = hwnd(window) {
        use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_BORDER_COLOR};
        let c = colorref(BORDER_RGB);
        // SAFETY: our own window's HWND; the value outlives the call.
        unsafe {
            let _ = DwmSetWindowAttribute(h, DWMWA_BORDER_COLOR, &c as *const u32 as *const _, std::mem::size_of::<u32>() as u32);
        }
    }
    #[cfg(not(windows))]
    let _ = window;
}

/// Takes the opaque fill off the root `gpui_kit::open_window` wraps every view in (QA C980).
///
/// gpui-component's `Root` paints the whole window in its theme's background (`#0a0a0a`) under the
/// view: invisible while Bakin paints its own opaque background, but with Apariencia's see-through
/// window it was all that showed — the flat dark grey of «Transparente», with nothing of the
/// desktop. (PrintWindow captures never show what's behind a window, so the smoke couldn't see
/// it.) Bakin paints its own background, so the root paints nothing; the Root's own style is
/// applied after its plugins' (gpui-base `Root::render`), so this wins.
pub fn clear_kit_root(window: &mut Window, cx: &mut App) {
    if let Some(Some(root)) = window.root::<gpui_kit::base::Root>() {
        root.update(cx, |root, cx| {
            use gpui::Styled as _;
            root.style().background = Some(gpui::transparent_black().into());
            cx.notify();
        });
    }
}

/// Whether the window's kit root paints nothing under the view (QA C980; true without a kit root).
pub fn kit_root_is_clear(window: &mut Window, cx: &mut App) -> bool {
    let Some(Some(root)) = window.root::<gpui_kit::base::Root>() else { return true };
    root.update(cx, |root, _| {
        use gpui::Styled as _;
        root.style().background.as_ref().is_some_and(|f| f.color().is_some_and(|c| c.is_transparent()))
    })
}

/// What Windows draws behind a see-through window (Apariencia › «Ventana»).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SystemBackdrop {
    /// Nothing: the window is opaque (Bakin paints all of it).
    None,
    /// The desktop as it is, sharp.
    Clear,
    /// The desktop lightly blurred (the accent's plain blur-behind).
    Soft,
    /// The desktop blurred and frosted (the accent's acrylic blur-behind).
    Acrylic,
}

/// `ACCENT_STATE` (user32's `SetWindowCompositionAttribute`).
pub const ACCENT_DISABLED: u32 = 0;
pub const ACCENT_BLURBEHIND: u32 = 3;
pub const ACCENT_ACRYLIC: u32 = 4;

/// The accent for each backdrop: (state, gradient colour as 0xAABBGGRR). Acrylic needs some alpha
/// in its colour or Windows draws it black; Bakin paints its own tint, so it's the least (1/255).
///
/// Measured on screen (QA C981, 2026-12-07): the frame is **not** extended
/// (`DwmExtendFrameIntoClientArea` with -1 margins paints Windows' dark frame colour under the whole client
/// area and draws a second set of caption buttons over Bakin's), and there's no
/// `DWMWA_SYSTEMBACKDROP_TYPE` (Windows 11's acrylic and Mica go flat whenever the window isn't
/// the active one, and Bakin plays music in the background most of the time). The accent keeps
/// blurring with the window inactive.
pub fn accent_for(kind: SystemBackdrop) -> (u32, u32) {
    match kind {
        SystemBackdrop::None | SystemBackdrop::Clear => (ACCENT_DISABLED, 0),
        SystemBackdrop::Soft => (ACCENT_BLURBEHIND, 0),
        SystemBackdrop::Acrylic => (ACCENT_ACRYLIC, 0x0114_0c0d),
    }
}

/// Sets what Windows draws behind the window, live (called whenever the look changes). GPUI's own
/// `set_background_appearance` picks how the swap chain clears (a see-through window must clear
/// to transparent) and sets an accent of its own, which this replaces (its acrylic colour has no
/// alpha).
///
/// The accent is also **kept** (QA C1001). It used to be set once, when the look changed, and
/// never again; but it's DWM's, per window, and DWM may let it go when the window changes state
/// (the user, α1.0.0·8: «cuando minimizo pasa a ser como transparente totalmente, aunque lo tenga
/// en modo Cristal»: GPUI's swap chain stays see-through, and with the blur gone under it the
/// desktop shows sharp). So the window is subclassed once and the same accent goes back on after
/// every message that changes its state or the system's look ([`reapply_reason`]).
/// Returns the accent Windows took (None: it refused, or not on Windows).
pub fn set_system_backdrop(window: &Window, kind: SystemBackdrop) -> Option<u32> {
    #[cfg(windows)]
    if let Some(h) = hwnd(window) {
        let (state, gradient) = accent_for(kind);
        keeper::keep(h, state, gradient);
        return set_accent(h, state, gradient).then_some(state);
    }
    #[cfg(not(windows))]
    let _ = (window, kind);
    None
}

/// The accent the window has now: the last one Windows took for it (`SetWindowCompositionAttribute`
/// said yes), whoever set it — the look, the keeper, the probe's stand-in for DWM. (Windows doesn't
/// answer `GetWindowCompositionAttribute` for the accent: measured, it fails.) None before any.
pub fn read_accent(window: &Window) -> Option<u32> {
    #[cfg(windows)]
    if let Some(h) = hwnd(window) {
        return TAKEN.lock().unwrap_or_else(|e| e.into_inner()).as_ref().and_then(|m| m.get(&(h.0 as isize)).copied());
    }
    let _ = window;
    None
}

/// The last accent Windows took, per window ([`read_accent`]).
#[cfg(windows)]
static TAKEN: std::sync::Mutex<Option<std::collections::HashMap<isize, u32>>> = std::sync::Mutex::new(None);

/// The probe's stand-in for DWM letting the accent go (QA C1001): none, set behind the keeper's
/// back (what's kept stays).
#[cfg(feature = "probe")]
pub fn drop_accent(window: &Window) {
    #[cfg(windows)]
    if let Some(h) = hwnd(window) {
        set_accent(h, ACCENT_DISABLED, 0);
    }
    #[cfg(not(windows))]
    let _ = window;
}

/// How many times the kept accent went back on, and after what (the last time): the probe's
/// `window_look` (QA C1001).
pub fn accent_reapplied(window: &Window) -> (u64, Option<&'static str>) {
    #[cfg(windows)]
    if let Some(h) = hwnd(window) {
        return keeper::stats(h);
    }
    let _ = window;
    (0, None)
}

/// How a window stands, for [`reapply_reason`]'s `WM_SIZE` (only a change of state counts, not
/// every step of a drag).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum SizeState {
    #[default]
    Normal,
    Minimized,
    Maximized,
}

/// The window messages the accent follows (winuser.h), here so the rule below is plain data.
pub mod msg {
    pub const WM_SIZE: u32 = 0x0005;
    pub const WM_ACTIVATE: u32 = 0x0006;
    pub const WM_SHOWWINDOW: u32 = 0x0018;
    pub const WM_SETTINGCHANGE: u32 = 0x001A;
    pub const WM_WINDOWPOSCHANGED: u32 = 0x0047;
    pub const WM_DISPLAYCHANGE: u32 = 0x007E;
    pub const WM_DPICHANGED: u32 = 0x02E0;
    pub const WM_THEMECHANGED: u32 = 0x031A;
    pub const WM_DWMCOMPOSITIONCHANGED: u32 = 0x031E;
    pub const SIZE_RESTORED: usize = 0;
    pub const SIZE_MINIMIZED: usize = 1;
    pub const SIZE_MAXIMIZED: usize = 2;
    /// `WINDOWPOS.flags`: the window was shown by this move (Bakin's own show, from the tray or
    /// the mini, is a `SetWindowPos` with it: no `WM_SHOWWINDOW` comes).
    pub const SWP_SHOWWINDOW: u32 = 0x0040;
}

/// After which window message the kept accent goes back on, and why (QA C1001). `size` is how the
/// window stood before (the second value is how it stands after, for the next `WM_SIZE`);
/// `pos_flags` is `WINDOWPOS.flags` for `WM_WINDOWPOSCHANGED`. A `WM_SIZE` counts only when the
/// state changes (restored from the taskbar, maximized, back from maximized), never on each step
/// of a resize; activation counts only when the window becomes active (a restore from the
/// taskbar activates it).
pub fn reapply_reason(m: u32, wparam: usize, pos_flags: u32, size: SizeState) -> (Option<&'static str>, SizeState) {
    use msg::*;
    match m {
        WM_SIZE => {
            let now = match wparam {
                SIZE_MINIMIZED => SizeState::Minimized,
                SIZE_MAXIMIZED => SizeState::Maximized,
                SIZE_RESTORED => SizeState::Normal,
                _ => return (None, size),
            };
            let why = match (size, now) {
                (SizeState::Minimized, SizeState::Normal | SizeState::Maximized) => Some("restore"),
                (SizeState::Normal, SizeState::Maximized) => Some("maximize"),
                (SizeState::Maximized, SizeState::Normal) => Some("unmaximize"),
                _ => None,
            };
            (why, now)
        }
        WM_SHOWWINDOW if wparam != 0 => (Some("show"), size),
        WM_WINDOWPOSCHANGED if pos_flags & SWP_SHOWWINDOW != 0 => (Some("show"), size),
        WM_ACTIVATE if wparam & 0xffff != 0 => (Some("activate"), size),
        WM_DPICHANGED => (Some("dpi"), size),
        WM_DISPLAYCHANGE => (Some("display"), size),
        WM_DWMCOMPOSITIONCHANGED => (Some("composition"), size),
        WM_THEMECHANGED => (Some("theme"), size),
        WM_SETTINGCHANGE => (Some("settings"), size),
        _ => (None, size),
    }
}

/// The accent each window keeps, and the subclass that puts it back (QA C1001).
#[cfg(windows)]
mod keeper {
    use std::cell::Cell;
    use std::collections::HashMap;
    use std::sync::Mutex;

    use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
    use windows::Win32::UI::WindowsAndMessaging::{IsIconic, IsZoomed, WINDOWPOS, WM_NCDESTROY};

    use super::{msg, reapply_reason, set_accent, SizeState};

    struct Kept {
        state: u32,
        gradient: u32,
        size: SizeState,
        reapplied: u64,
        last: Option<&'static str>,
    }

    static KEPT: Mutex<Option<HashMap<isize, Kept>>> = Mutex::new(None);
    /// This subclass's id on the window.
    const ID: usize = 0xC1001;

    thread_local! {
        /// Inside our own `SetWindowCompositionAttribute`: whatever it sends doesn't re-apply.
        static BUSY: Cell<bool> = const { Cell::new(false) };
    }

    fn with<R>(f: impl FnOnce(&mut HashMap<isize, Kept>) -> R) -> R {
        let mut g = KEPT.lock().unwrap_or_else(|e| e.into_inner());
        f(g.get_or_insert_with(HashMap::new))
    }

    fn size_now(h: HWND) -> SizeState {
        // SAFETY: plain queries on a window handle.
        unsafe {
            if IsIconic(h).as_bool() {
                SizeState::Minimized
            } else if IsZoomed(h).as_bool() {
                SizeState::Maximized
            } else {
                SizeState::Normal
            }
        }
    }

    /// Keeps `state`/`gradient` for the window, subclassing it the first time.
    pub fn keep(h: HWND, state: u32, gradient: u32) {
        let new = with(|m| match m.get_mut(&(h.0 as isize)) {
            Some(k) => {
                k.state = state;
                k.gradient = gradient;
                false
            }
            None => {
                m.insert(h.0 as isize, Kept { state, gradient, size: size_now(h), reapplied: 0, last: None });
                true
            }
        });
        if new {
            // SAFETY: our own window, from its own thread (the frame that set the look).
            unsafe {
                let _ = SetWindowSubclass(h, Some(subclass), ID, 0);
            }
        }
    }

    pub fn stats(h: HWND) -> (u64, Option<&'static str>) {
        with(|m| m.get(&(h.0 as isize)).map(|k| (k.reapplied, k.last)).unwrap_or((0, None)))
    }

    unsafe extern "system" fn subclass(h: HWND, m: u32, wp: WPARAM, lp: LPARAM, _id: usize, _data: usize) -> LRESULT {
        // GPUI handles the message first; the accent goes back on after it
        // SAFETY: the subclass chain of our own window, with the message as it came.
        let r = unsafe { DefSubclassProc(h, m, wp, lp) };
        if m == WM_NCDESTROY {
            with(|map| map.remove(&(h.0 as isize)));
            if let Some(m) = super::TAKEN.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
                m.remove(&(h.0 as isize));
            }
            // SAFETY: our own subclass, off our own window.
            unsafe {
                let _ = RemoveWindowSubclass(h, Some(subclass), ID);
            }
            return r;
        }
        // every other message (the mouse's, the frames') goes straight through
        let watched = matches!(
            m,
            msg::WM_SIZE
                | msg::WM_SHOWWINDOW
                | msg::WM_WINDOWPOSCHANGED
                | msg::WM_ACTIVATE
                | msg::WM_DPICHANGED
                | msg::WM_DISPLAYCHANGE
                | msg::WM_DWMCOMPOSITIONCHANGED
                | msg::WM_THEMECHANGED
                | msg::WM_SETTINGCHANGE
        );
        if !watched || BUSY.with(Cell::get) {
            return r;
        }
        let flags = if m == msg::WM_WINDOWPOSCHANGED && lp.0 != 0 {
            // SAFETY: WM_WINDOWPOSCHANGED's lParam points to a WINDOWPOS for the whole call.
            unsafe { (*(lp.0 as *const WINDOWPOS)).flags.0 }
        } else {
            0
        };
        let again = with(|map| {
            let k = map.get_mut(&(h.0 as isize))?;
            let (why, size) = reapply_reason(m, wp.0, flags, k.size);
            k.size = size;
            let why = why?;
            k.reapplied += 1;
            k.last = Some(why);
            Some((k.state, k.gradient))
        });
        if let Some((state, gradient)) = again {
            BUSY.with(|b| b.set(true));
            set_accent(h, state, gradient);
            BUSY.with(|b| b.set(false));
        }
        r
    }
}

#[cfg(windows)]
#[repr(C)]
struct AccentPolicy {
    state: u32,
    flags: u32,
    gradient: u32,
    animation: u32,
}

/// user32's SetWindowCompositionAttribute(WCA_ACCENT_POLICY), looked up by name the way GPUI
/// does; true when the call succeeded.
#[cfg(windows)]
fn composition(h: windows::Win32::Foundation::HWND, name: &std::ffi::CStr, policy: &mut AccentPolicy) -> bool {
    use windows::core::PCSTR;
    use windows::Win32::Foundation::HWND;
    use windows::Win32::System::LibraryLoader::{GetModuleHandleA, GetProcAddress};
    #[repr(C)]
    struct CompositionData {
        attrib: u32,
        data: *mut std::ffi::c_void,
        size: usize,
    }
    type Wca = unsafe extern "system" fn(HWND, *mut CompositionData) -> i32;
    // SAFETY: user32's own functions, both with this shape; our own HWND; the policy outlives the
    // call.
    unsafe {
        let Ok(user32) = GetModuleHandleA(PCSTR(c"user32.dll".as_ptr() as *const u8)) else { return false };
        let Some(f) = GetProcAddress(user32, PCSTR(name.as_ptr() as *const u8)) else { return false };
        let f: Wca = std::mem::transmute(f);
        // WCA_ACCENT_POLICY
        let mut data = CompositionData { attrib: 0x13, data: policy as *mut _ as *mut _, size: std::mem::size_of::<AccentPolicy>() };
        f(h, &mut data) != 0
    }
}

/// Sets the accent; true when Windows took it.
#[cfg(windows)]
fn set_accent(h: windows::Win32::Foundation::HWND, state: u32, gradient: u32) -> bool {
    let mut policy = AccentPolicy { state, flags: 0, gradient, animation: 0 };
    let took = composition(h, c"SetWindowCompositionAttribute", &mut policy);
    let mut g = TAKEN.lock().unwrap_or_else(|e| e.into_inner());
    let m = g.get_or_insert_with(std::collections::HashMap::new);
    if took {
        m.insert(h.0 as isize, state);
    } else {
        m.remove(&(h.0 as isize));
    }
    took
}

/// Hides the window (closing to the tray), without touching the foreground. Posted like
/// [`show_without_activating`] (QA C1013).
pub fn hide(window: &Window) {
    #[cfg(windows)]
    if let Some(h) = hwnd(window) {
        use windows::Win32::UI::WindowsAndMessaging::{ShowWindowAsync, SW_HIDE};
        // SAFETY: our own window's handle; the call only posts
        unsafe {
            let _ = ShowWindowAsync(h, SW_HIDE);
        }
    }
    #[cfg(not(windows))]
    let _ = window;
}

/// Whether the window is on screen (shown and not minimized).
pub fn is_shown(window: &Window) -> bool {
    #[cfg(windows)]
    if let Some(h) = hwnd(window) {
        use windows::Win32::UI::WindowsAndMessaging::{IsIconic, IsWindowVisible};
        return unsafe { IsWindowVisible(h).as_bool() && !IsIconic(h).as_bool() };
    }
    let _ = window;
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_edge_is_the_tauri_apps_hairline() {
        // the 0.x Tauri shell's quiet_window_border: 0x00322C2A
        assert_eq!(colorref(BORDER_RGB), 0x0032_2C2A);
    }

    /// C510: only GPUI's redraw/post to a closed window is left out; the same code from anywhere
    /// else, or any other error of GPUI's, still counts.
    #[test]
    fn only_gpuis_redraw_of_a_closed_window_is_left_out() {
        let at = r"D:\cargo\registry\src\index.crates.io-1\gpui-pre-windows-0.3.11\src\platform.rs";
        assert!(is_gpui_redraw_of_a_closed_window(Some(at), "Invalid window handle. (0x80070578)"));
        assert!(is_gpui_redraw_of_a_closed_window(Some(at), "Identificador de ventana no válido. (0x80070578)"));
        let unix = "/home/x/.cargo/registry/src/i/gpui-pre-windows-0.3.12/src/platform.rs";
        assert!(is_gpui_redraw_of_a_closed_window(Some(unix), "x (0x80070578)"));
        assert!(!is_gpui_redraw_of_a_closed_window(Some(at), "Device removed (0x887A0005)"));
        assert!(!is_gpui_redraw_of_a_closed_window(None, "Invalid window handle. (0x80070578)"));
        let window_rs = at.replace("platform.rs", "window.rs");
        assert!(!is_gpui_redraw_of_a_closed_window(Some(&window_rs), "(0x80070578)"));
        assert!(!is_gpui_redraw_of_a_closed_window(Some("desktop/app/src/platform.rs"), "(0x80070578)"));
    }

    /// C981: what each see-through mode asks Windows for. Acrylic's colour has alpha (an all-zero
    /// one draws black); none of them extends the frame or sets a system backdrop.
    #[test]
    fn each_backdrop_is_one_accent() {
        assert_eq!(accent_for(SystemBackdrop::None), (ACCENT_DISABLED, 0));
        assert_eq!(accent_for(SystemBackdrop::Clear), (ACCENT_DISABLED, 0));
        assert_eq!(accent_for(SystemBackdrop::Soft), (ACCENT_BLURBEHIND, 0));
        let (state, colour) = accent_for(SystemBackdrop::Acrylic);
        assert_eq!(state, ACCENT_ACRYLIC);
        assert!(colour >> 24 > 0, "acrylic needs some alpha");
        let src = std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src").join("window.rs")).unwrap();
        for call in [["DwmExtend", "FrameIntoClientArea("].concat(), ["DWMWA_SYSTEM", "BACKDROP_TYPE,"].concat()] {
            assert!(!src.contains(&call), "{call}: measured on screen, it hides the desktop (QA C981)");
        }
    }

    /// C1001: the accent goes back on after each change of the window's state or the system's
    /// look, and never on each step of a drag or on any other message.
    #[test]
    fn the_accent_goes_back_after_every_change_of_state() {
        use msg::*;
        use SizeState::*;
        let r = |m, wp, flags, size| reapply_reason(m, wp, flags, size);
        // minimize: nothing yet; restored (to normal or to maximized): back on
        assert_eq!(r(WM_SIZE, SIZE_MINIMIZED, 0, Normal), (None, Minimized));
        assert_eq!(r(WM_SIZE, SIZE_RESTORED, 0, Minimized), (Some("restore"), Normal));
        assert_eq!(r(WM_SIZE, SIZE_MAXIMIZED, 0, Minimized), (Some("restore"), Maximized));
        // maximize and back
        assert_eq!(r(WM_SIZE, SIZE_MAXIMIZED, 0, Normal), (Some("maximize"), Maximized));
        assert_eq!(r(WM_SIZE, SIZE_RESTORED, 0, Maximized), (Some("unmaximize"), Normal));
        // a resize drag: a WM_SIZE per step, none of them re-applies
        assert_eq!(r(WM_SIZE, SIZE_RESTORED, 0, Normal), (None, Normal));
        assert_eq!(r(WM_SIZE, SIZE_MAXIMIZED, 0, Maximized), (None, Maximized));
        assert_eq!(r(WM_SIZE, 3, 0, Normal), (None, Normal), "SIZE_MAXSHOW: another window");
        // shown again: by ShowWindow, or by Bakin's SetWindowPos from the tray / the mini
        assert_eq!(r(WM_SHOWWINDOW, 1, 0, Normal).0, Some("show"));
        assert_eq!(r(WM_SHOWWINDOW, 0, 0, Normal).0, None, "hiding");
        assert_eq!(r(WM_WINDOWPOSCHANGED, 0, SWP_SHOWWINDOW, Normal).0, Some("show"));
        assert_eq!(r(WM_WINDOWPOSCHANGED, 0, 0x0001 | 0x0002, Normal).0, None, "a move or a resize");
        // active again (the taskbar's restore), not when it goes inactive
        assert_eq!(r(WM_ACTIVATE, 1, 0, Normal).0, Some("activate"));
        assert_eq!(r(WM_ACTIVATE, 2, 0, Normal).0, Some("activate"), "WA_CLICKACTIVE");
        assert_eq!(r(WM_ACTIVATE, 0, 0, Normal).0, None);
        // the system: another monitor or scale, the composition, the theme, the colours
        for (m, why) in [(WM_DPICHANGED, "dpi"), (WM_DISPLAYCHANGE, "display"), (WM_DWMCOMPOSITIONCHANGED, "composition"), (WM_THEMECHANGED, "theme"), (WM_SETTINGCHANGE, "settings")] {
            assert_eq!(r(m, 0, 0, Maximized), (Some(why), Maximized));
        }
        // anything else goes straight through
        for m in [0x0200 /* WM_MOUSEMOVE */, 0x000F /* WM_PAINT */, 0x0003 /* WM_MOVE */, 0x0086 /* WM_NCACTIVATE */] {
            assert_eq!(r(m, 1, SWP_SHOWWINDOW, Normal), (None, Normal));
        }
    }

    /// C1013: showing, hiding and bringing to the front only post to the window (no window
    /// message reaches GPUI while the caller holds the app), and the app's own layers never show
    /// or hide a Bakin window synchronously.
    #[test]
    fn showing_and_hiding_only_post_to_the_window() {
        let src = std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src").join("window.rs")).unwrap();
        let body = |name: &str| {
            let b = &src[src.find(&format!("pub fn {name}(")).unwrap()..];
            b[..b.find("\n}\n").unwrap()].to_string()
        };
        let sync = [["SetWindow", "Pos("].concat(), ["ShowWindow", "(h"].concat()];
        for f in ["show_without_activating", "hide", "bring_to_front"] {
            let b = body(f);
            for call in &sync {
                assert!(!b.contains(call.as_str()), "{f} calls {call} on the spot");
            }
        }
        assert!(body("show_without_activating").contains("ShowWindowAsync(h, SW_SHOWNA)"));
        assert!(body("hide").contains("ShowWindowAsync(h, SW_HIDE)"));
        // the activation runs on a task, after the posted show
        let front = body("bring_to_front");
        assert!(front.find("show_without_activating(window)").unwrap() < front.find(".spawn(cx").unwrap());
        // nobody else shows or hides a window synchronously (the probe's /window is the test's own)
        let desktop = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_path_buf();
        let calls = [["ShowWindow", "(h"].concat(), ["ShowWindow", "(hwnd"].concat(), ["SWP_SHOW", "WINDOW"].concat()];
        let mut found = Vec::new();
        for dir in ["gui/src", "app/src"] {
            for file in crate::registry::tests_support::rust_files(&desktop.join(dir)) {
                // the probe's /window (the test's own steps) and the component gallery's capture
                if file.components().any(|c| c.as_os_str() == "probe" || c.as_os_str() == "kit_gallery.rs") {
                    continue;
                }
                let text = std::fs::read_to_string(&file).unwrap();
                // the code, not its tests (the accent's rule is tested with SWP_SHOWWINDOW)
                let code = text.split("#[cfg(test)]").next().unwrap_or("");
                for (n, line) in code.lines().enumerate() {
                    if calls.iter().any(|c| line.contains(c.as_str())) && !line.trim_start().starts_with("//") && !line.contains("pub const SWP_SHOWWINDOW") && !line.contains("& SWP_SHOWWINDOW") && !line.contains("Async") {
                        found.push(format!("{}:{}", file.display(), n + 1));
                    }
                }
            }
        }
        assert!(found.is_empty(), "synchronous show/hide: {found:?}");
    }

    #[test]
    fn a_test_copy_never_activates() {
        for g in [Gesture::Tray, Gesture::Hotkey, Gesture::SecondInstance] {
            assert!(!may_activate(g, true));
            assert!(may_activate(g, false));
        }
    }

    /// C1007: a window hidden in the tray is shown before it's activated (GPUI's activate alone
    /// never shows it), for every gesture; a test copy only shows it.
    #[test]
    fn a_hidden_window_is_shown_before_it_is_activated() {
        for g in [Gesture::Tray, Gesture::Hotkey, Gesture::SecondInstance] {
            assert_eq!(front_steps(g, false), [FrontStep::Show, FrontStep::Activate], "{g:?}");
            assert_eq!(front_steps(g, true), [FrontStep::Show], "{g:?} in a test copy");
        }
    }

    /// R40 / A6: `activate_window` (and the raw Win32 calls that steal the foreground) appear
    /// only in `bring_to_front`, in this file, in the whole Rust tree of the new app.
    #[test]
    fn bring_to_front_is_the_only_caller_of_activate_window() {
        let desktop = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_path_buf();
        let me = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src").join("window.rs");
        // built from pieces so this test doesn't count itself
        let calls = [
            [".activate", "_window("].concat(),
            ["SetForeground", "Window"].concat(),
            ["SetActive", "Window"].concat(),
            ["Send", "Input("].concat(),
            ["SetCursor", "Pos"].concat(),
        ];
        let mut found = Vec::new();
        for dir in ["gui", "app", "core"] {
            for file in crate::registry::tests_support::rust_files(&desktop.join(dir)) {
                let text = std::fs::read_to_string(&file).unwrap();
                for call in &calls {
                    for (n, line) in text.lines().enumerate() {
                        // `AllowSetForegroundWindow` takes nothing: a launch the user made (a click on
                        // a toast) hands the running Bakin its right to come forward (links.rs)
                        let allow = ["Allow", "SetForeground", "Window"].concat();
                        if line.contains(call.as_str()) && !line.contains(allow.as_str()) && !line.trim_start().starts_with("//") {
                            found.push((file.clone(), n + 1, call.clone()));
                        }
                    }
                }
            }
        }
        // exactly one: window.activate_window() inside bring_to_front
        let ours: Vec<_> = found.iter().filter(|(f, _, c)| *f == me && c.starts_with(".activate")).collect();
        assert_eq!(ours.len(), 1, "{found:?}");
        let others: Vec<_> = found.iter().filter(|(f, _, c)| !(*f == me && c.starts_with(".activate"))).collect();
        assert!(others.is_empty(), "foreground-stealing calls outside bring_to_front: {others:?}");
        let src = std::fs::read_to_string(&me).unwrap();
        let body = &src[src.find("pub fn bring_to_front").unwrap()..];
        let body = &body[..body.find("\n}\n").unwrap()];
        assert!(body.contains(&calls[0]), "the call lives in bring_to_front");
    }
}
