//! What each frame drew, by test id (TEST §3.2): the bounds, role, tab index, focus, accessible
//! label, text, whether it's visible (inside the window and its scroll area) and enabled and, for
//! text, whether it was cut (`clipped`). Every component records itself with [`overlay`]: an empty
//! `canvas` laid over the element that writes here while the frame is prepared. Layer-1 tests
//! read [`snapshot`]; the probe (A5, `feature = "probe"`) serves it as `/tree`. Nothing here
//! draws, takes input or costs more than a vector push per element.

use std::cell::RefCell;
use std::collections::HashMap;

use gpui::{
    canvas, App, Bounds, FocusHandle, Font, IntoElement, Pixels, SharedString, Styled, TextRun, Window, WindowId,
};

/// What kind of thing a node is (the probe's and the accessibility rules' vocabulary).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Button,
    Chip,
    Segmented,
    Segment,
    Menu,
    MenuItem,
    Dialog,
    Toast,
    Label,
    Input,
    Surface,
    /// The title bar's drag area and its minimize / maximize / close buttons.
    Caption,
    Region,
    // the rest of the kit (components/*): interactive ones
    Select,
    Slider,
    Toggle,
    Check,
    Spin,
    Tab,
    Link,
    /// A row of a list that opened from something focused (a select's option, a search result):
    /// clickable and ≥ 24 px, but not a tab stop (the arrows move through them).
    Option,
    // ...and the ones that only show something
    Badge,
    Meter,
    Popover,
    Tooltip,
    Stat,
    Empty,
    Note,
    Log,
    ActionBar,
    Scrollbar,
    Field,
    /// A checkbox drawn inside something else that takes the click (a row's tick, a tile's):
    /// the kit's [`Check`](crate::components::Check) in its `mark()` look, not a tab stop.
    CheckMark,
}

impl Role {
    /// Whether the user can act on it: these need a tab index and ≥ 24 px (DESIGN §2).
    pub fn interactive(self) -> bool {
        matches!(
            self,
            Role::Button
                | Role::Chip
                | Role::Segment
                | Role::MenuItem
                | Role::Input
                | Role::Select
                | Role::Slider
                | Role::Toggle
                | Role::Check
                | Role::Spin
                | Role::Tab
                | Role::Link
        )
    }
}

/// One element of the last frame.
#[derive(Clone, Debug)]
pub struct Node {
    pub id: SharedString,
    pub role: Role,
    pub bounds: Bounds<Pixels>,
    pub tab_index: Option<isize>,
    pub focused: bool,
    pub label: Option<SharedString>,
    /// The text it shows, for text elements.
    pub text: Option<SharedString>,
    /// Some of it is on screen: inside the window and inside the scroll area / mask around it.
    pub visible: bool,
    /// Where it can be seen: the mask it was painted with (the window, or the scroll area /
    /// clipped parent around it), inside the window. The probe scrolls a node into it before a
    /// click, as a user's wheel would (QA C263).
    pub mask: Bounds<Pixels>,
    /// It takes input (a disabled button doesn't).
    pub enabled: bool,
    /// Text wider than its box (drawn with «…»): the full text goes in a tooltip (DESIGN §4).
    pub clipped: bool,
    /// Its focus handle (tab stops only): what the probe's «focus this» and the comparison's
    /// focus shots use, inside the window (the foreground never moves).
    pub focus: Option<FocusHandle>,
    /// The pointer over it ([`cursor_for`]): set by the registry's own overlay, so every control
    /// that registers gets it.
    pub cursor: Option<gpui::CursorStyle>,
    /// A switch's state as drawn (on / off), for the probe's clicks (QA C960).
    pub checked: Option<bool>,
}

/// The pointer a node shows: the hand on everything you click **or drag** (buttons, and the bars:
/// the progress, the volume, every slider, the EQ's bands), the text beam on a field; nothing
/// (the arrow) when disabled or only shown. The resize arrows are only for what really resizes
/// (the window's edges, which are Windows', and the mini's corner grip): the user, α1.0.0·8,
/// «cuando paso el mouse por ciertas barras se ve como el ícono de "resize" en vez del dedito
/// apuntando» (QA C1003; it used to be the arrows of the bar's axis).
pub fn cursor_for(role: Role, _bounds: Bounds<Pixels>, enabled: bool) -> Option<gpui::CursorStyle> {
    use gpui::CursorStyle::*;
    if !enabled || !role.interactive() {
        return None;
    }
    Some(match role {
        Role::Input => IBeam,
        _ => PointingHand,
    })
}

/// What a component says about itself; the bounds come from the frame.
#[derive(Clone)]
pub struct Meta {
    pub id: SharedString,
    pub role: Role,
    pub tab_index: Option<isize>,
    pub focus: Option<FocusHandle>,
    pub label: Option<SharedString>,
    /// For text: the text and its font, to measure it against the bounds.
    pub text: Option<(SharedString, Font, Pixels)>,
    /// The text wraps to its box (a paragraph): never clipped for being wider than one line.
    pub wraps: bool,
    pub enabled: bool,
    /// Another pointer than its role's (a queue row you drag: the open hand).
    pub cursor: Option<gpui::CursorStyle>,
    /// A switch's state as drawn.
    pub checked: Option<bool>,
}

impl Meta {
    pub fn new(id: impl Into<SharedString>, role: Role) -> Self {
        Self { id: id.into(), role, tab_index: None, focus: None, label: None, text: None, wraps: false, enabled: true, cursor: None, checked: None }
    }
    pub fn enabled(mut self, on: bool) -> Self {
        self.enabled = on;
        self
    }
    pub fn checked(mut self, on: bool) -> Self {
        self.checked = Some(on);
        self
    }
    pub fn tab(mut self, index: isize, focus: &FocusHandle) -> Self {
        self.tab_index = Some(index);
        self.focus = Some(focus.clone());
        self
    }
    pub fn cursor(mut self, c: gpui::CursorStyle) -> Self {
        self.cursor = Some(c);
        self
    }
    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }
    pub fn text(mut self, text: SharedString, font: Font, size: Pixels) -> Self {
        self.text = Some((text, font, size));
        self
    }
    /// See [Meta::wraps] (Label::wrap, C774).
    pub fn wraps(mut self) -> Self {
        self.wraps = true;
        self
    }
}

#[derive(Default)]
struct Frames {
    /// Per window: the nodes of the frame being prepared (complete once it's drawn)...
    windows: HashMap<WindowId, Vec<Node>>,
    /// ...and of the one before, for what a view decides while rendering (a cut label's tooltip).
    previous: HashMap<WindowId, Vec<Node>>,
    /// Frames rendered per window (the probe's `/metrics.frames`).
    count: HashMap<WindowId, u64>,
    /// When the frame being prepared started (its root's `render`)...
    started: HashMap<WindowId, std::time::Instant>,
    /// ...and how long the last frames took, render to the end of paint, in ms (the probe's
    /// `/metrics.frame_ms`: `scroll_frame_p95_ms`). The last [`WORK_KEEP`].
    work: HashMap<WindowId, std::collections::VecDeque<f32>>,
}

/// How many frames' work times are kept.
pub const WORK_KEEP: usize = 2000;

thread_local! {
    static FRAMES: RefCell<Frames> = RefCell::new(Frames::default());
}

/// Starts a new frame for this window: the root view calls it first thing in `render`.
pub fn begin_frame(window: &Window) {
    let id = window.window_handle().window_id();
    FRAMES.with(|f| {
        let mut f = f.borrow_mut();
        let last = f.windows.insert(id, Vec::new()).unwrap_or_default();
        if !last.is_empty() {
            f.previous.insert(id, last);
        }
        *f.count.entry(id).or_default() += 1;
        f.started.insert(id, std::time::Instant::now());
    });
}

/// The frame was painted (a window that measures itself paints a last, empty canvas that calls
/// this): its work time is kept, and returned (ms).
pub fn end_frame(window: &Window) -> Option<f32> {
    let id = window.window_handle().window_id();
    FRAMES.with(|f| {
        let mut f = f.borrow_mut();
        let t0 = f.started.remove(&id)?;
        let ms = t0.elapsed().as_secs_f32() * 1000.0;
        let w = f.work.entry(id).or_default();
        if w.len() >= WORK_KEEP {
            w.pop_front();
        }
        w.push_back(ms);
        Some(ms)
    })
}

/// The frame's work time so far, without keeping it among the probe's.
fn take_frame(window: &Window) -> Option<f32> {
    let id = window.window_handle().window_id();
    FRAMES.with(|f| f.borrow_mut().started.remove(&id).map(|t0| t0.elapsed().as_secs_f32() * 1000.0))
}

thread_local! {
    /// The last wheel turn and the last click or key anywhere in Bakin's windows (telemetry).
    static INPUT: std::cell::Cell<(Option<std::time::Instant>, Option<std::time::Instant>)> = const { std::cell::Cell::new((None, None)) };
}

/// A wheel turned (the frames that follow count as scrolling for a quarter of a second).
pub fn note_wheel() {
    INPUT.with(|c| c.set((Some(std::time::Instant::now()), c.get().1)));
}

/// A click or a key: a screen that opens next is timed from here.
pub fn note_input() {
    INPUT.with(|c| c.set((c.get().0, Some(std::time::Instant::now()))));
}

/// The window is scrolling now (a wheel turn in the last 250 ms).
pub fn scrolling() -> bool {
    INPUT.with(|c| c.get().0.is_some_and(|t| t.elapsed() < std::time::Duration::from_millis(250)))
}

/// Since when a screen opening now has been waited for: the last click or key if it came within a
/// second, else now.
pub fn opened_since() -> std::time::Instant {
    let now = std::time::Instant::now();
    INPUT.with(|c| c.get().1.filter(|t| now.duration_since(*t) < std::time::Duration::from_secs(1)).unwrap_or(now))
}

/// The last thing a window paints when it measures itself: ends the frame's work time, hands it to
/// the telemetry (`bakin_core::perf`, a no-op while it's off) as `name`'s, and listens for the
/// wheel and clicks (capture phase: the lists' own handlers don't hide them).
pub fn frame_end(name: &'static str) -> impl IntoElement {
    gpui::canvas(
        |_, _, _| {},
        move |_, _, w, _| {
            // the main window's work times are the probe's too (`/metrics`); another window's only
            // the telemetry's
            let ms = if name == "main" { end_frame(w) } else { take_frame(w) };
            if bakin_core::perf::enabled() {
                if let Some(ms) = ms {
                    bakin_core::perf::frame(name, ms as f64, scrolling());
                }
                w.on_mouse_event(|_: &gpui::ScrollEvent, phase, _, _| {
                    if phase == gpui::DispatchPhase::Capture {
                        note_wheel();
                    }
                });
                w.on_mouse_event(|_: &gpui::MouseUpEvent, phase, _, _| {
                    if phase == gpui::DispatchPhase::Capture {
                        note_input();
                    }
                });
            }
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_0()
}

/// The work times of this window's last frames (ms), oldest first; `clear` forgets them after.
pub fn frame_times(window: &Window, clear: bool) -> Vec<f32> {
    let id = window.window_handle().window_id();
    FRAMES.with(|f| {
        let mut f = f.borrow_mut();
        let v: Vec<f32> = f.work.get(&id).map(|w| w.iter().copied().collect()).unwrap_or_default();
        if clear {
            f.work.remove(&id);
        }
        v
    })
}

/// The `p`-th percentile (0–100) of `v`, nearest rank.
pub fn percentile(v: &[f32], p: f32) -> f32 {
    if v.is_empty() {
        return 0.0;
    }
    let mut s = v.to_vec();
    s.sort_by(f32::total_cmp);
    let rank = ((p / 100.0) * s.len() as f32).ceil().max(1.0) as usize;
    s[rank.min(s.len()) - 1]
}

/// How many frames this window has rendered.
pub fn frames(window: &Window) -> u64 {
    let id = window.window_handle().window_id();
    FRAMES.with(|f| f.borrow().count.get(&id).copied().unwrap_or(0))
}

/// Forgets a closed window.
pub fn forget(window: WindowId) {
    FRAMES.with(|f| {
        let mut f = f.borrow_mut();
        f.windows.remove(&window);
        f.previous.remove(&window);
        f.count.remove(&window);
        f.started.remove(&window);
        f.work.remove(&window);
    });
}

/// The nodes of the window's last drawn frame, in paint order (while a view renders: the frame
/// before).
pub fn snapshot(window: &Window) -> Vec<Node> {
    let id = window.window_handle().window_id();
    FRAMES.with(|f| {
        let f = f.borrow();
        match f.windows.get(&id) {
            Some(v) if !v.is_empty() => v.clone(),
            _ => f.previous.get(&id).cloned().unwrap_or_default(),
        }
    })
}

/// The node with this test id in the window's last frame.
pub fn find(window: &Window, id: &str) -> Option<Node> {
    snapshot(window).into_iter().find(|n| n.id.as_ref() == id)
}

/// Whether `text` in `font` at `size` is wider than `width`.
pub fn text_is_clipped(window: &Window, text: &SharedString, font: &Font, size: Pixels, width: Pixels) -> bool {
    if text.is_empty() {
        return false;
    }
    let run = TextRun {
        len: text.len(),
        font: font.clone(),
        color: gpui::black(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let line = window.text_system().shape_line(text.clone(), size, &[run], None);
    // half a pixel of slack: rounding of the layout, not a cut
    line.width > width + gpui::px(0.5)
}

fn record(meta: &Meta, bounds: Bounds<Pixels>, window: &Window, _cx: &App) {
    let clipped = !meta.wraps
        && meta
        .text
        .as_ref()
        .is_some_and(|(t, font, size)| text_is_clipped(window, t, font, *size, bounds.size.width));
    // on screen: some area inside the mask the element is painted with (the window, or the
    // scroll area / clipped parent around it)
    let screen = Bounds { origin: gpui::point(gpui::px(0.), gpui::px(0.)), size: window.viewport_size() };
    let mask = window.content_mask().bounds.intersect(&screen);
    let visible = bounds.size.width > gpui::px(0.) && bounds.size.height > gpui::px(0.) && bounds.intersects(&mask);
    let node = Node {
        id: meta.id.clone(),
        role: meta.role,
        bounds,
        tab_index: meta.tab_index,
        focused: meta.focus.as_ref().is_some_and(|f| f.is_focused(window)),
        label: meta.label.clone(),
        text: meta.text.as_ref().map(|(t, _, _)| t.clone()),
        visible,
        mask,
        enabled: meta.enabled,
        clipped,
        focus: meta.focus.clone(),
        cursor: meta_cursor(meta, bounds),
        checked: meta.checked,
    };
    let id = window.window_handle().window_id();
    FRAMES.with(|f| f.borrow_mut().windows.entry(id).or_default().push(node));
}

fn meta_cursor(meta: &Meta, bounds: Bounds<Pixels>) -> Option<gpui::CursorStyle> {
    cursor_for(meta.role, bounds, meta.enabled).map(|c| meta.cursor.unwrap_or(c))
}

/// An invisible layer over the element (which must be `relative()`), recording it each frame and
/// giving it its pointer ([`cursor_for`]; a hitbox that doesn't block anything under it).
pub fn overlay(meta: Meta) -> impl IntoElement {
    canvas(
        move |bounds, window, cx| {
            record(&meta, bounds, window, cx);
            meta_cursor(&meta, bounds).map(|c| (c, window.insert_hitbox(bounds, gpui::HitboxBehavior::Normal)))
        },
        |_, hit, window, _| {
            if let Some((c, hitbox)) = hit {
                window.set_cursor_style(c, &hitbox);
            }
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

/// Shared by the crate's source-scanning tests (no `.repeat()`, one `activate_window`...).
#[doc(hidden)]
pub mod tests_support {
    use std::path::{Path, PathBuf};

    /// Every `.rs` file under `dir`, skipping build output.
    pub fn rust_files(dir: &Path) -> Vec<PathBuf> {
        let mut out = Vec::new();
        let mut stack = vec![dir.to_path_buf()];
        while let Some(d) = stack.pop() {
            let Ok(entries) = std::fs::read_dir(&d) else { continue };
            for e in entries.flatten() {
                let p = e.path();
                let name = e.file_name().to_string_lossy().to_string();
                if p.is_dir() {
                    if !matches!(name.as_str(), "target" | "node_modules" | ".git" | "vendor" | "proto") {
                        stack.push(p);
                    }
                } else if name.ends_with(".rs") {
                    out.push(p);
                }
            }
        }
        out.sort();
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{point, px, size, CursorStyle};

    /// C1003: the hand on every control you click or drag (a bar lying or standing: the progress,
    /// the volume, the EQ's bands), the beam on a field, the arrow on what's disabled or only
    /// shown. Never the resize arrows: those are for what really resizes (the window's edges).
    #[test]
    fn bars_show_the_hand_not_the_resize_arrows() {
        let lying = Bounds { origin: point(px(0.), px(0.)), size: size(px(300.), px(24.)) };
        let standing = Bounds { origin: point(px(0.), px(0.)), size: size(px(24.), px(140.)) };
        for b in [lying, standing] {
            assert_eq!(cursor_for(Role::Slider, b, true), Some(CursorStyle::PointingHand));
        }
        // every other control (the checkbox too, not named here: `tests/checkboxes.rs` keeps its
        // role out of every source but the kit's)
        for r in [Role::Button, Role::Chip, Role::Segment, Role::MenuItem, Role::Select, Role::Toggle, Role::Spin, Role::Tab, Role::Link] {
            assert_eq!(cursor_for(r, lying, true), Some(CursorStyle::PointingHand), "{r:?}");
        }
        assert_eq!(cursor_for(Role::Input, lying, true), Some(CursorStyle::IBeam));
        assert_eq!(cursor_for(Role::Slider, lying, false), None, "disabled: the arrow");
        assert_eq!(cursor_for(Role::Label, lying, true), None);
        // nothing of Bakin's own sets a resize pointer but the mini's corner grip (it resizes)
        let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        for f in [["components", "slider.rs"], ["bakin", "crop_box.rs"], ["bakin", "eq.rs"], ["bakin", "player_bar.rs"]] {
            let text = std::fs::read_to_string(src.join(f[0]).join(f[1])).unwrap();
            assert!(!text.contains(["CursorStyle::", "Resize"].concat().as_str()), "{f:?} sets a resize pointer");
        }
    }
}
