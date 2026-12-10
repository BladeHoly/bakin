//! The mini's window content (PAR §11): the bar, the card and the gaming strip, ⋯'s menu and the
//! gaming question in room the window makes for them, the wheel's volume, dimming, the corner
//! that resizes the card, and the window's memory. Drawn like `desktop/ui/mini.css`.
//!
//! Redraws only when something changed: the player's watch (a song, play/pause, the volume…)
//! and, **while playing**, once a second for the time and the lyrics (OPT C2). Paused, nothing
//! ticks: no frames, no CPU.

use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use bakin_core::ui_state::Store;
use futures::channel::mpsc::UnboundedReceiver;
use futures::StreamExt;
use gpui::{
    actions, div, linear_color_stop, linear_gradient, prelude::*, px, AnyElement, App, BoxShadow, Context, FocusHandle,
    FontWeight, IntoElement, KeyDownEvent, MouseButton, MouseDownEvent, Pixels, Point, Render, ScrollDelta,
    ScrollEvent, SharedString, Subscription, Task, Window, WindowControlArea,
};

use super::{tr, win, Command, Layout, NowPlaying, Port, Prefs, POP_ASK, POP_MENU};
use crate::bakin::{bounds_cell, chip_hover, drag_layer, icon, icons, round_button, tabular, BoundsCell};
use crate::components::{ui_font, Chip, Label};
use crate::images::{self, SharedCache};
use crate::registry::{self, Meta, Role};
use crate::{color, tokens};

actions!(
    mini,
    [
        /// ⤢, a double click, Esc: back to the full window.
        Expand,
        /// The gaming mode on, without the question (the tray's way back is the other one).
        ThroughOn,
        ThroughOff,
        ShowCard,
        ShowBar,
        /// ⋯
        OpenMenu,
        ClosePop,
        ToggleTop,
        CloseToTray,
        /// The pointer over the window, or not, as if it were (the probe: a posted mouse move
        /// can't hold Windows' hover while the real pointer is elsewhere).
        HoverOn,
        HoverOff,
    ]
);

/// What the app does for the view: the windows and the tray.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HostEvent {
    /// Back to the full window (the mini closes).
    Expand,
    /// «Cerrar y seguir en la bandeja».
    CloseToTray,
    /// The gaming mode turned on or off (the tray's «Salir del modo gaming» follows it).
    Through(bool),
}

/// What opens in the room the window makes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pop {
    Menu,
    Ask,
}

type OnHost = Rc<dyn Fn(HostEvent, &mut Window, &mut App)>;

// the window's icons (mini.html), viewBox 0 0 24 24
const EXPAND: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M15 3h6v6M9 21H3v-6M21 3l-7 7M3 21l7-7"/></svg>"##;
const MORE: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="#000"><circle cx="5" cy="12" r="1.8"/><circle cx="12" cy="12" r="1.8"/><circle cx="19" cy="12" r="1.8"/></svg>"##;
const PIN: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 17v5M5 17h14l-2-4V5H7v8z"/></svg>"##;
const SQUARE: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect x="4" y="4" width="16" height="16" rx="3"/></svg>"##;
const POINTER: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M4 3l6.5 17 2.4-7.1L20 10.5z"/></svg>"##;
const CLOSE: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="2" stroke-linecap="round"><path d="m7 7 10 10M17 7 7 17"/></svg>"##;
const GRIP: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#000" stroke-width="1.3" stroke-linecap="round"><path d="M14 6 6 14M14 10l-4 4"/></svg>"##;

/// ⋯'s items, in order («Cerrar…» last, the farthest from ⋯).
pub const MENU_IDS: [&str; 4] = ["mm-top", "mm-layout", "mm-gaming", "mm-tray"];

const REM: f32 = 16.0;

pub struct MiniView {
    /// The telemetry timed this window's opening (`bakin_core::perf`, off by default).
    perf_shown: bool,
    port: Rc<dyn Port>,
    now: NowPlaying,
    data_dir: PathBuf,
    english: bool,
    prefs: Prefs,
    store: Option<Rc<Store>>,
    through: bool,
    pop: Option<Pop>,
    /// How far the window moved up to make room (0: it grew down).
    pop_up: f32,
    /// The room the window has for the pop now: an estimate when it opens, then what the menu
    /// (or the question) measured once laid out, plus its padding (QA C751).
    pop_room: f32,
    /// A pop that opened upwards just closed: until the window shrinks back, the song stays at
    /// the bottom of the old room instead of jumping to its top for a frame (C770).
    closing_up: bool,
    hot: bool,
    /// [`HoverOn`]/[`HoverOff`]: the hover the probe asked for, over Windows' own.
    hot_forced: Option<bool>,
    dimmed: bool,
    volnote: Option<SharedString>,
    volnote_gen: u64,
    leave_gen: u64,
    move_gen: u64,
    /// The card's corner being dragged: the side and the pointer when it started.
    grip: Option<(f32, Point<Pixels>)>,
    focus: FocusHandle,
    menu_focus: Vec<FocusHandle>,
    ask_focus: Vec<FocusHandle>,
    on_host: Option<OnHost>,
    hwnd: Option<win::Hwnd>,
    /// Topmost is applied to the real window (not under the test probe: never above a game).
    apply_layer: bool,
    /// Moves made by the view itself (the pop going up and back): not the user's to remember.
    own_moves: u32,
    /// Where the window was last asked to go (physical px) and has not gone yet (C752).
    queued: Option<(i32, i32)>,
    title: String,
    _ticker: Task<()>,
    _subs: Vec<Subscription>,
}

impl MiniView {
    /// `changes` wakes the view when the player changed (the app forwards `Live::watch` to it).
    pub fn new(
        port: Rc<dyn Port>,
        changes: UnboundedReceiver<()>,
        data_dir: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let prefs = Prefs::load(&data_dir);
        let store = Some(Rc::new(Store::open(&data_dir, Duration::from_millis(400))));
        let now = port.now();
        let ticker = cx.spawn_in(window, async move |this, cx| {
            let mut changes = changes;
            loop {
                let playing = this.update(cx, |v, _| v.now.playing).unwrap_or(false);
                if playing {
                    let tick = Box::pin(cx.background_executor().timer(Duration::from_secs(1)));
                    let next = changes.next();
                    if let futures::future::Either::Left((None, _)) = futures::future::select(next, tick).await {
                        break;
                    }
                } else if changes.next().await.is_none() {
                    break;
                }
                // a burst of changes is one redraw
                while changes.try_recv().is_ok() {}
                if this.update(cx, |v, cx| v.pull(cx)).is_err() {
                    break;
                }
            }
        });
        let subs = vec![cx.observe_window_bounds(window, |v, window, cx| v.on_bounds(window, cx))];
        let mut view = MiniView {
            perf_shown: false,
            port,
            now,
            english: super::english(&data_dir),
            data_dir,
            prefs,
            store,
            through: false,
            pop: None,
            pop_up: 0.0,
            pop_room: 0.0,
            closing_up: false,
            hot: false,
            hot_forced: None,
            dimmed: false,
            volnote: None,
            volnote_gen: 0,
            leave_gen: 0,
            move_gen: 0,
            grip: None,
            focus: cx.focus_handle(),
            menu_focus: (0..MENU_IDS.len()).map(|i| cx.focus_handle().tab_index(10 + i as isize).tab_stop(true)).collect(),
            ask_focus: (0..2).map(|i| cx.focus_handle().tab_index(20 + i as isize).tab_stop(true)).collect(),
            on_host: None,
            hwnd: win::hwnd_of(window),
            apply_layer: !(crate::window::is_test_copy() && std::env::var("BAKIN_PROBE").is_ok_and(|v| v == "1")),
            own_moves: 0,
            queued: None,
            title: String::new(),
            _ticker: ticker,
            _subs: subs,
        };
        view.apply_top();
        // no Windows frame around the see-through room ⋯ makes (C750)
        if let Some(hwnd) = view.hwnd {
            cx.spawn(async move |_, _| win::make_frameless(hwnd)).detach();
        }
        if view.dim_on() {
            view.schedule_dim(window, cx);
        }
        let focus = view.focus.clone();
        window.defer(cx, move |w, cx| focus.focus(w, cx));
        view
    }

    pub fn on_host(mut self, f: impl Fn(HostEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_host = Some(Rc::new(f));
        self
    }

    // ------------------------------------------------------------------ reading

    pub fn prefs(&self) -> &Prefs {
        &self.prefs
    }
    pub fn layout(&self) -> Layout {
        self.prefs.shown(self.through)
    }
    pub fn through(&self) -> bool {
        self.through
    }
    pub fn pop(&self) -> Option<Pop> {
        self.pop
    }
    /// The room the window has for the pop (0 when closed): what it measured, plus its padding.
    pub fn pop_room(&self) -> f32 {
        if self.pop.is_some() { self.pop_room } else { 0.0 }
    }
    pub fn now(&self) -> &NowPlaying {
        &self.now
    }
    pub fn volnote(&self) -> Option<&SharedString> {
        self.volnote.as_ref()
    }
    pub fn dimmed(&self) -> bool {
        self.dimmed
    }
    /// «Siempre encima» (`bakin.mini.layer`, top by default).
    pub fn on_top(&self) -> bool {
        self.value("mini.layer").as_deref() != Some("normal")
    }
    /// ⋯'s items as they read now (the layout one says what it would switch to).
    pub fn menu_texts(&self) -> Vec<&'static str> {
        vec![
            self.t("Siempre encima"),
            if self.layout() == Layout::Card { self.t("Ver como barra") } else { self.t("Ver como tarjeta") },
            self.t("Modo gaming"),
            self.t("Cerrar y seguir en la bandeja"),
        ]
    }

    fn t(&self, es: &'static str) -> &'static str {
        tr(es, self.english)
    }

    fn value(&self, key: &str) -> Option<String> {
        self.store.as_ref().and_then(|s| s.get(key))
    }

    fn set_value(&self, key: &str, value: &str) {
        if let Some(s) = &self.store {
            s.set(key, value);
        }
    }

    fn dim_on(&self) -> bool {
        self.value("mini.dim").as_deref() == Some("on")
    }

    /// ⏮/⏭'s seconds (`bakin.skip`, 10 by default).
    pub fn skip_secs(&self) -> f32 {
        self.value("skip").and_then(|v| v.parse::<f32>().ok()).filter(|s| *s > 0.0).unwrap_or(10.0)
    }

    /// Writes what's pending (closing).
    pub fn flush(&self) {
        if let Some(s) = &self.store {
            let _ = s.flush();
        }
    }

    // ------------------------------------------------------------------ the player

    fn pull(&mut self, cx: &mut Context<Self>) {
        let now = self.port.now();
        if now != self.now {
            self.now = now;
            cx.notify();
        }
    }

    fn send(&self, c: Command) {
        self.port.send(c);
    }

    pub fn set_volume(&mut self, v: f32, window: &mut Window, cx: &mut Context<Self>) {
        let v = v.clamp(0.0, 1.0);
        self.now.volume = v;
        self.send(Command::Volume(v));
        let pct = (v * 100.0).round() as i32;
        self.volnote = Some(super::tr_vars("Volumen {pct} %", self.english, &[("pct", &pct)]).into());
        self.volnote_gen += 1;
        let gen = self.volnote_gen;
        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(1200)).await;
            let _ = this.update(cx, |v, cx| {
                if v.volnote_gen == gen {
                    v.volnote = None;
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    fn wheel(&mut self, e: &ScrollEvent, window: &mut Window, cx: &mut Context<Self>) {
        // up (forward): louder, like the page's deltaY < 0
        let dy = match e.delta {
            ScrollDelta::Lines(p) => p.y,
            ScrollDelta::Pixels(p) => f32::from(p.y),
        };
        if dy != 0.0 && !self.through {
            let v = super::wheel_volume(self.now.volume, dy);
            self.set_volume(v, window, cx);
        }
    }

    fn seek_at(&mut self, x: Pixels, bounds: &BoundsCell) {
        let Some(b) = bounds.get() else { return };
        if self.now.duration <= 0.0 || b.size.width <= px(0.) {
            return;
        }
        let f = (f32::from(x - b.origin.x) / f32::from(b.size.width)).clamp(0.0, 1.0);
        self.send(Command::Seek(f * self.now.duration));
    }

    // ------------------------------------------------------------------ the window

    fn host(&self, e: HostEvent, window: &mut Window, cx: &mut App) {
        if let Some(f) = self.on_host.clone() {
            f(e, window, cx);
        }
    }

    fn apply_top(&self) {
        if let (Some(h), true) = (self.hwnd, self.apply_layer) {
            win::set_topmost(h, self.on_top());
        }
    }

    pub fn toggle_top(&mut self, cx: &mut Context<Self>) {
        self.set_value("mini.layer", if self.on_top() { "normal" } else { "top" });
        self.apply_top();
        cx.notify();
    }

    /// The shape's size now (the card follows its corner while dragged).
    fn shape_size(&self) -> (f32, f32) {
        self.layout().size(self.prefs.card)
    }

    /// Sizes the window to `w`×`h` logical px, moving it up by `up` (down if negative), without
    /// activating it. Later, from a task: never inside GPUI's update.
    fn resize_window(&mut self, w: f32, h: f32, up: f32, window: &Window, cx: &mut Context<Self>) {
        let Some(hwnd) = self.hwnd else { return };
        let Some((rx, ry, cw, ch)) = win::rect(hwnd) else { return };
        let s = window.scale_factor();
        let vp = window.viewport_size();
        // the frame around the client area (none for this window, but keep whatever there is)
        let fw = (cw - (f32::from(vp.width) * s).round() as i32).max(0);
        let fh = (ch - (f32::from(vp.height) * s).round() as i32).max(0);
        // a move asked for and not made yet is where this one starts: ⋯ then «Modo gaming» closes
        // the menu (down) and opens the question (up) in one go, and both read the same old
        // place, so the window drifted up by the menu's room each time (C752)
        let (x, y) = self.queued.unwrap_or((rx, ry));
        let (nw, nh) = ((w * s).round() as i32 + fw, (h * s).round() as i32 + fh);
        let ny = y - (up * s).round() as i32;
        if up != 0.0 {
            self.own_moves += 1;
        }
        self.queued = Some((x, ny));
        cx.spawn(async move |this, cx| {
            win::set_rect(hwnd, x, ny, nw, nh);
            let _ = this.update(cx, |v, _| {
                if v.queued == Some((x, ny)) {
                    v.queued = None;
                }
            });
        })
        .detach();
    }

    /// The window's size to the shape shown (and the pop, if one is open).
    fn fit(&mut self, window: &Window, cx: &mut Context<Self>) {
        let (w, h) = self.shape_size();
        let extra = if self.pop.is_some() { self.pop_room } else { 0.0 };
        self.resize_window(w, h + extra, 0.0, window, cx);
    }

    /// The pop measured `room` px (itself and its padding) once laid out: the window makes
    /// exactly that, growing or shrinking on the pop's side (a wrapped line in a narrow card, the
    /// question in English). Nothing to do when the estimate was right.
    fn fit_pop(&mut self, room: f32, window: &Window, cx: &mut Context<Self>) {
        if self.pop.is_none() || (room - self.pop_room).abs() < 0.5 {
            return;
        }
        let (w, h) = self.shape_size();
        let grow = room - self.pop_room;
        self.pop_room = room;
        let up = if self.pop_up > 0.0 {
            self.pop_up = room;
            grow
        } else if !super::grows_down(self.shape_origin(window), h, room, &work_areas(cx)) {
            // more than the estimate no longer fits below: the room goes above the song
            self.pop_up = room;
            room
        } else {
            0.0
        };
        self.resize_window(w, h + room, up, window, cx);
        cx.notify();
    }

    /// The song's top-left corner on screen (logical px): the window's, plus the room above it,
    /// and where a move still on its way takes it (the menu that just closed, C752).
    fn shape_origin(&self, window: &Window) -> (f32, f32) {
        let b = window.bounds();
        let (x, mut y) = (f32::from(b.origin.x), f32::from(b.origin.y));
        if let (Some((_, qy)), Some((_, ry, _, _))) = (self.queued, self.hwnd.and_then(win::rect)) {
            y += (qy - ry) as f32 / window.scale_factor();
        }
        (x, y + self.pop_up)
    }

    pub fn set_layout(&mut self, layout: Layout, window: &mut Window, cx: &mut Context<Self>) {
        let layout = if layout == Layout::Card { Layout::Card } else { Layout::Bar };
        self.close_pop(window, cx);
        self.prefs.layout = layout;
        self.prefs.save(&self.data_dir);
        self.fit(window, cx);
        cx.notify();
    }

    /// The gaming mode: clicks go through the whole window, the song only, a dashed edge.
    pub fn set_through(&mut self, on: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.close_pop(window, cx);
        if self.through == on {
            return;
        }
        self.through = on;
        if let Some(h) = self.hwnd {
            win::set_click_through(h, on);
        }
        self.fit(window, cx);
        self.host(HostEvent::Through(on), window, cx);
        cx.notify();
    }

    /// ⋯ or the gaming question, in room the window makes: down, or up near the screen's bottom.
    pub fn open_pop(&mut self, kind: Pop, window: &mut Window, cx: &mut Context<Self>) {
        if self.through {
            return;
        }
        if self.pop == Some(kind) {
            self.close_pop(window, cx);
            return;
        }
        if self.pop.is_some() {
            self.close_pop(window, cx);
        }
        let extra = if kind == Pop::Menu { POP_MENU } else { POP_ASK };
        self.pop_room = extra;
        let (w, h) = self.shape_size();
        // from where the song is going, not from the menu's place (⋯ then «Modo gaming», C752)
        let down = super::grows_down(self.shape_origin(window), h, extra, &work_areas(cx));
        self.pop = Some(kind);
        self.closing_up = false;
        self.pop_up = if down { 0.0 } else { extra };
        self.resize_window(w, h + extra, self.pop_up, window, cx);
        let first = if kind == Pop::Menu { self.menu_focus[0].clone() } else { self.ask_focus[1].clone() };
        window.defer(cx, move |w, cx| first.focus(w, cx));
        cx.notify();
    }

    pub fn close_pop(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.pop.take().is_none() {
            return;
        }
        let (w, h) = self.shape_size();
        let up = std::mem::take(&mut self.pop_up);
        self.closing_up = up > 0.0;
        self.pop_room = 0.0;
        self.resize_window(w, h, -up, window, cx);
        let focus = self.focus.clone();
        window.defer(cx, move |w, cx| focus.focus(w, cx));
        cx.notify();
    }

    /// «Modo gaming» in ⋯: the question the first time, then straight on.
    pub fn gaming(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.value("mini.through-told").as_deref() == Some("1") {
            self.set_through(true, window, cx);
        } else {
            self.open_pop(Pop::Ask, window, cx);
        }
    }

    fn ask_yes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.set_value("mini.through-told", "1");
        self.set_through(true, window, cx);
    }

    pub fn expand(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.flush();
        self.host(HostEvent::Expand, window, cx);
    }

    pub fn close_to_tray(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.flush();
        self.host(HostEvent::CloseToTray, window, cx);
    }

    /// The window moved: remember where (half a second after it stops), unless the view moved it.
    fn on_bounds(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.own_moves > 0 {
            self.own_moves -= 1;
            return;
        }
        if !self.prefs.remember || self.pop.is_some() || self.grip.is_some() {
            return;
        }
        let o = window.bounds().origin;
        let (x, y) = (f32::from(o.x), f32::from(o.y));
        if self.prefs.x == Some(x) && self.prefs.y == Some(y) {
            return;
        }
        self.move_gen += 1;
        let gen = self.move_gen;
        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(500)).await;
            let _ = this.update(cx, |v, _| {
                if v.move_gen == gen && v.pop.is_none() {
                    (v.prefs.x, v.prefs.y) = (Some(x), Some(y));
                    v.prefs.save(&v.data_dir);
                }
            });
        })
        .detach();
    }

    fn hover_changed(&mut self, hovered: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.leave_gen += 1;
        if hovered {
            self.dimmed = false;
            return;
        }
        // leaving: ⋯ closes after 350 ms; dimmed after 3 s if chosen
        let gen = self.leave_gen;
        if self.pop.is_some() {
            cx.spawn_in(window, async move |this, cx| {
                cx.background_executor().timer(Duration::from_millis(350)).await;
                let _ = this.update_in(cx, |v, window, cx| {
                    if v.leave_gen == gen {
                        v.close_pop(window, cx);
                    }
                });
            })
            .detach();
        }
        if self.dim_on() {
            self.schedule_dim(window, cx);
        }
    }

    fn schedule_dim(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let gen = self.leave_gen;
        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(Duration::from_secs(3)).await;
            let _ = this.update(cx, |v, cx| {
                if v.leave_gen == gen && !v.hot {
                    v.dimmed = true;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        match e.keystroke.key.as_str() {
            "escape" if self.pop.is_some() => {
                self.close_pop(window, cx);
                cx.stop_propagation();
            }
            "escape" => {
                cx.stop_propagation();
                self.expand(window, cx);
            }
            // Espacio: play/pause, unless a button has the focus (then it's that button's)
            "space" if self.focus.is_focused(window) => {
                cx.stop_propagation();
                self.send(Command::Toggle);
            }
            // Tab and Shift+Tab through the buttons (this window has no gpui-kit Root to bind them)
            "tab" => {
                cx.stop_propagation();
                if e.keystroke.modifiers.shift {
                    window.focus_prev(cx);
                } else {
                    window.focus_next(cx);
                }
            }
            "up" | "down" if self.pop == Some(Pop::Menu) => {
                cx.stop_propagation();
                let n = self.menu_focus.len();
                let at = self.menu_focus.iter().position(|f| f.is_focused(window));
                let next = match (at, e.keystroke.key.as_str()) {
                    (Some(i), "down") => (i + 1) % n,
                    (Some(i), _) => (i + n - 1) % n,
                    (None, "down") => 0,
                    (None, _) => n - 1,
                };
                self.menu_focus[next].focus(window, cx);
            }
            _ => {}
        }
    }

    fn grip_move(&mut self, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let Some((side, start)) = self.grip else { return };
        let next = super::square_side(side + f32::from(at.x - start.x), side + f32::from(at.y - start.y));
        if (next - self.prefs.card).abs() >= 1.0 {
            self.prefs.card = next;
            self.resize_window(next, next, 0.0, window, cx);
            cx.notify();
        }
    }

    fn grip_up(&mut self, cx: &mut Context<Self>) {
        if self.grip.take().is_some() {
            self.prefs.save(&self.data_dir);
            cx.notify();
        }
    }

    // ------------------------------------------------------------------ drawing

    /// A round icon button of the mini, registered with its name and tab stop.
    fn button(&self, id: &'static str, name: impl Into<SharedString>, side: f32, tab: isize, window: &mut Window, cx: &mut App) -> gpui::Stateful<gpui::Div> {
        let name: SharedString = name.into();
        let focus = crate::components::focus_handle(&SharedString::from(id), tab, window, cx);
        round_button(id, side)
            .aria_label(name.clone())
            .track_focus(&focus)
            .occlude()
            .child(registry::overlay(Meta::new(id, Role::Button).tab(tab, &focus).label(name)))
    }

    fn cover(&self, size: (f32, f32), radius: f32, icon_size: f32, window: &Window, cx: &App) -> AnyElement {
        let (w, h) = size;
        let picture = self.now.song.as_ref().and_then(|s| s.cover.clone());
        div()
            .id("m-cover")
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .w(px(w))
            .h(px(h))
            .rounded(px(radius))
            .overflow_hidden()
            .bg(color(tokens::C_FILL_2))
            .child(icon(icons::SONGS, icon_size, tokens::GM_INK_MUTED))
            .when_some(picture, |d, key| {
                d.child(div().absolute().top_0().left_0().child(images::thumb(&key, w, h, window, cx).rounded(px(radius))))
            })
            .into_any_element()
    }

    /// Where the window is dragged from, under everything: a double click goes back.
    fn drag_area(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("m-drag")
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .window_control_area(WindowControlArea::Drag)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|v, e: &MouseDownEvent, window, cx| {
                    if e.click_count >= 2 {
                        cx.stop_propagation();
                        v.expand(window, cx);
                    }
                }),
            )
    }

    fn title(&self, card: bool) -> impl IntoElement {
        let text: SharedString = match &self.now.song {
            Some(s) => s.title.clone(),
            None => self.t("Nada sonando").into(),
        };
        Label::new("m-title", text).size(tokens::FS_13).weight(FontWeight::SEMIBOLD).when(card, |l| l.text_color(color(tokens::C_WHITE)))
    }

    fn subtitle(&self) -> impl IntoElement {
        let text = self.now.song.as_ref().map(|s| s.subtitle()).unwrap_or_default();
        Label::new("m-artist", text).size(tokens::FS_12).muted()
    }

    fn time(&self) -> impl IntoElement {
        div()
            .flex_none()
            .font_features(tabular())
            .text_size(px(tokens::FS_11))
            .line_height(px(13.))
            .text_color(color(tokens::GM_INK_MUTED))
            .child(super::time_text(&self.now))
            .child(registry::overlay(Meta::new("m-time", Role::Label).text(super::time_text(&self.now), ui_font(), px(tokens::FS_11))))
            .relative()
    }

    fn progress(&self) -> f32 {
        if self.now.duration > 0.0 { (self.now.time / self.now.duration).clamp(0.0, 1.0) } else { 0.0 }
    }

    /// The progress line; a click goes there. `hairline`: the card at rest (no rounding).
    fn seek(&self, hairline: bool, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let cell = bounds_cell(&SharedString::from("m-seek"), window, cx);
        let name = self.t("Ir a ese momento");
        let frac = self.progress();
        let radius = if hairline { 0.0 } else { tokens::R_4 };
        let at = cell.clone();
        div()
            .id("m-seek")
            .relative()
            .flex_none()
            .w_full()
            .h(px(10.))
            .cursor_pointer()
            .occlude()
            .on_mouse_down(MouseButton::Left, cx.listener(move |v, e: &MouseDownEvent, _, cx| {
                cx.stop_propagation();
                v.seek_at(e.position.x, &at);
            }))
            .child(div().absolute().left_0().right_0().top(px(4.)).h(px(3.)).rounded(px(radius)).bg(color(tokens::C_LINE)))
            .child(
                div()
                    .absolute()
                    .left_0()
                    .top(px(4.))
                    .h(px(3.))
                    .w(gpui::relative(frac))
                    .rounded(px(radius))
                    .bg(color(tokens::C_INK_SOFT)),
            )
            .child(cell.track())
            .child(registry::overlay(Meta::new("m-seek", Role::Region).label(name)))
    }

    fn play_buttons(&self, card: bool, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let skip = self.skip_secs();
        let en = self.english;
        let back_name: SharedString = super::tr_vars("Clic: atrasar {secs} s · Clic derecho: tema anterior", en, &[("secs", &skip)]).into();
        let fwd_name: SharedString = super::tr_vars("Clic: adelantar {secs} s · Clic derecho: tema siguiente", en, &[("secs", &skip)]).into();
        let side = 2.0 * REM;
        let play_side = if card { 2.9 * REM } else { 2.4 * REM };
        let plain = |b: gpui::Stateful<gpui::Div>| {
            if card {
                b.bg(color(tokens::C_SHADE_2)).hover(|s| s.bg(color(tokens::C_SHADE_3)))
            } else {
                chip_hover(b)
            }
        };
        let ink = if card { tokens::C_WHITE } else { tokens::GM_INK };
        let prev = plain(self.button("m-prev", back_name, side, 1, window, cx))
            .on_click(cx.listener(move |v, _, _, _| v.send(Command::SkipSecs(-skip))))
            .on_mouse_down(MouseButton::Right, cx.listener(|v, _: &MouseDownEvent, _, cx| {
                cx.stop_propagation();
                v.send(Command::Prev);
            }))
            .child(icon(icons::PREV, tokens::ICON, ink));
        let playing = self.now.playing;
        let play_name = if playing { self.t("Pausar") } else { self.t("Reproducir") };
        let play = self
            .button("m-play", play_name, play_side, 2, window, cx)
            .bg(color(tokens::C_INK_STRONG))
            .hover(|s| s.bg(color(0xffffffd2)))
            .on_click(cx.listener(|v, _, _, _| v.send(Command::Toggle)))
            .child(icon(if playing { icons::PAUSE } else { icons::PLAY }, tokens::ICON, tokens::C_BASE_2));
        let next = plain(self.button("m-next", fwd_name, side, 3, window, cx))
            .on_click(cx.listener(move |v, _, _, _| v.send(Command::SkipSecs(skip))))
            .on_mouse_down(MouseButton::Right, cx.listener(|v, _: &MouseDownEvent, _, cx| {
                cx.stop_propagation();
                v.send(Command::Next);
            }))
            .child(icon(icons::NEXT, tokens::ICON, ink));
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(if card { tokens::SP_10 } else { tokens::SP_2 }))
            .child(prev)
            .child(play)
            .child(next)
    }

    fn window_buttons(&self, card: bool, window: &mut Window, cx: &mut Context<Self>) -> (gpui::Stateful<gpui::Div>, gpui::Stateful<gpui::Div>) {
        let side = 2.0 * REM;
        let ink = if card { tokens::C_WHITE } else { tokens::GM_INK };
        let plain = |b: gpui::Stateful<gpui::Div>| {
            if card {
                b.bg(color(tokens::C_SHADE_2)).hover(|s| s.bg(color(tokens::C_SHADE_3)))
            } else {
                chip_hover(b)
            }
        };
        let expand = plain(self.button("m-expand", self.t("Volver a la ventana completa (Esc)"), side, 4, window, cx))
            .on_click(cx.listener(|v, _, window, cx| v.expand(window, cx)))
            .child(icon(EXPAND, 14.0, ink));
        let more = plain(self.button("m-more", self.t("Más opciones"), side, 5, window, cx))
            .on_click(cx.listener(|v, _, window, cx| v.open_pop(Pop::Menu, window, cx)))
            .child(icon(MORE, 14.0, ink));
        (expand, more)
    }

    fn volnote_el(&self, card: bool) -> Option<impl IntoElement> {
        let text = self.volnote.clone()?;
        Some(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .flex()
                .pl(px(tokens::SP_2))
                .when(card, |d| d.items_end().pb(px(tokens::SP_16)))
                .when(!card, |d| d.items_center().bg(color(tokens::C_BASE)))
                .font_features(tabular())
                .child(Label::new("m-volnote", text).size(tokens::FS_13).weight(FontWeight::SEMIBOLD)),
        )
    }

    fn ring() -> Vec<BoxShadow> {
        vec![BoxShadow { color: color(tokens::C_LINE), offset: gpui::point(px(0.), px(0.)), blur_radius: px(0.), spread_radius: px(1.), inset: true }]
    }

    fn bar(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let (expand, more) = self.window_buttons(false, window, cx);
        let meta = div()
            .relative()
            .flex()
            .flex_col()
            .flex_1()
            .min_w(px(0.))
            .child(self.title(false))
            .child(self.subtitle())
            .child(div().flex().items_center().gap(px(tokens::SP_8)).child(div().flex_1().min_w(px(0.)).child(self.seek(false, window, cx))).child(self.time()))
            .children(self.volnote_el(false));
        div()
            .relative()
            .size_full()
            .flex()
            .items_center()
            .gap(px(tokens::SP_10))
            .px(px(tokens::SP_8))
            .rounded(px(tokens::R_12))
            .bg(color(tokens::C_BASE))
            .shadow(Self::ring())
            .child(self.drag_area(cx))
            .child(self.cover((48.0, 48.0), tokens::R_8, 22.0, window, cx))
            .child(meta)
            .child(self.play_buttons(false, window, cx))
            .child(div().flex().flex_none().items_center().gap(px(tokens::SP_2)).child(expand).child(more))
            .into_any_element()
    }

    fn info(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let meta = div()
            .relative()
            .flex()
            .flex_col()
            .flex_1()
            .min_w(px(0.))
            .child(self.title(false))
            .child(self.subtitle())
            .child(div().flex().items_center().gap(px(tokens::SP_8)).child(div().flex_1().min_w(px(0.)).child(self.seek(false, window, cx))).child(self.time()));
        div()
            .relative()
            .size_full()
            .flex()
            .items_center()
            .gap(px(tokens::SP_10))
            .px(px(tokens::SP_8))
            .rounded(px(tokens::R_12))
            .bg(color(tokens::C_BASE))
            .shadow(Self::ring())
            .child(self.drag_area(cx))
            .child(self.cover((40.0, 40.0), tokens::R_8, 20.0, window, cx))
            .child(meta)
            .when(self.through, |d| {
                // the gaming mode: a picture you can't touch, a dashed edge says so
                d.child(
                    div()
                        .absolute()
                        .top(px(3.))
                        .left(px(3.))
                        .right(px(3.))
                        .bottom(px(3.))
                        .rounded(px(tokens::R_8))
                        .border_1()
                        .border_dashed()
                        .border_color(color(tokens::C_LINE_STRONG)),
                )
            })
            .into_any_element()
    }

    fn card(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let side = self.prefs.card.clamp(super::CARD_MIN, super::CARD_MAX);
        // the controls show on hover, while one of them has the keyboard (not the window itself)
        // and while ⋯ is open
        let inner_focus = window.focused(cx).is_some_and(|f| f != self.focus) && self.focus.contains_focused(window, cx);
        let hot = self.hot || inner_focus || self.pop.is_some();
        let mut el = div()
            .relative()
            .size_full()
            .overflow_hidden()
            .rounded(px(tokens::R_12))
            .bg(color(tokens::C_BASE))
            // `.mini`'s 1 px edge shows through the empty cover's fill, like the bar's (B13)
            .shadow(Self::ring())
            .child(div().absolute().top_0().left_0().child(self.cover((side, side), 0.0, 56.0, window, cx)))
            .child(self.drag_area(cx));
        if hot {
            let (expand, more) = self.window_buttons(true, window, cx);
            el = el
                // the scrims: dark at the top for ⤢ ⋯, at the bottom for the song
                .child(div().absolute().top_0().left_0().right_0().h(gpui::relative(0.45)).bg(linear_gradient(180., linear_color_stop(color(tokens::C_SHADE_3), 0.), linear_color_stop(color(0x00000000), 1.))))
                .child(
                    div()
                        .absolute()
                        .bottom_0()
                        .left_0()
                        .right_0()
                        .h(gpui::relative(0.6))
                        .flex()
                        .flex_col()
                        .child(div().h(gpui::relative(0.35)).bg(linear_gradient(180., linear_color_stop(color(0x00000000), 0.), linear_color_stop(color(tokens::C_SHADE_2), 1.))))
                        .child(div().flex_1().bg(linear_gradient(180., linear_color_stop(color(tokens::C_SHADE_2), 0.), linear_color_stop(color(tokens::C_SHADE_4), 1.)))),
                )
                .child(div().absolute().top(px(tokens::SP_6)).left(px(tokens::SP_6)).right(px(tokens::SP_6)).flex().justify_between().child(expand).child(more))
                .child(
                    div()
                        .absolute()
                        .top_0()
                        .left_0()
                        .size_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .pb(px(side * 0.12))
                        .child(self.play_buttons(true, window, cx)),
                )
                .child(
                    div()
                        .absolute()
                        .left(px(tokens::SP_10))
                        .right(px(tokens::SP_10))
                        .bottom(px(tokens::SP_6))
                        .flex()
                        .flex_col()
                        .child(self.title(true))
                        .child(div().flex().items_center().gap(px(tokens::SP_8)).child(div().flex_1().min_w(px(0.)).child(self.subtitle())).child(self.time()))
                        .child(div().mt(px(tokens::SP_4)).child(self.seek(false, window, cx))),
                );
            if self.pop.is_none() {
                el = el.child(
                    div()
                        .id("m-grip")
                        .absolute()
                        .right_0()
                        .bottom_0()
                        .size(px(tokens::SP_16))
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor(gpui::CursorStyle::ResizeUpLeftDownRight)
                        .occlude()
                        .on_mouse_down(MouseButton::Left, cx.listener(move |v, e: &MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                            v.grip = Some((v.prefs.card, e.position));
                        }))
                        .child(icon(GRIP, tokens::SP_16, tokens::C_LINE_STRONG))
                        .child(registry::overlay(Meta::new("m-grip", Role::Region).label(self.t("Arrastrar para cambiar el tamaño")))),
                );
            }
        } else {
            // at rest: the cover, the line of the lyrics being sung, a hairline of progress
            if let Some(line) = self.now.lyric.clone().filter(|l| !l.is_empty()) {
                el = el.child(
                    div()
                        .absolute()
                        .left_0()
                        .right_0()
                        .bottom_0()
                        .pt(px(tokens::SP_16))
                        .pb(px(tokens::SP_8))
                        .px(px(tokens::SP_10))
                        .bg(linear_gradient(180., linear_color_stop(color(0x00000000), 0.), linear_color_stop(color(tokens::C_SHADE_3), 1.)))
                        .child(Label::new("m-lyric", line).size(tokens::FS_12).weight(FontWeight::SEMIBOLD).text_color(color(tokens::C_WHITE))),
                );
            }
            el = el.child(div().absolute().left_0().right_0().bottom_0().child(self.seek(true, window, cx)));
        }
        if let Some(note) = self.volnote_el(true) {
            el = el.child(div().absolute().left(px(tokens::SP_10)).right(px(tokens::SP_10)).bottom(px(tokens::SP_6)).h(px(60.)).child(note));
        }
        if self.grip.is_some() {
            el = el.child(drag_layer(
                cx.listener(|v, e: &gpui::MouseMoveEvent, window, cx| v.grip_move(e.position, window, cx)),
                cx.listener(|v, _: &gpui::MouseUpEvent, _, cx| v.grip_up(cx)),
            ));
        }
        el.into_any_element()
    }

    fn menu(&self, cx: &mut Context<Self>) -> AnyElement {
        let top = self.on_top();
        let texts = self.menu_texts();
        let icons_ = [PIN, SQUARE, POINTER, CLOSE];
        let mut menu = div()
            .id("m-menu")
            .relative()
            .flex()
            .flex_col()
            .gap(px(1.))
            .w_full()
            .max_w(px(260.))
            .ml_auto()
            .p(px(tokens::SP_4))
            .rounded(px(tokens::R_16))
            .bg(color(tokens::C_BASE))
            .shadow(Self::ring())
            .occlude()
            .child(registry::overlay(Meta::new("m-menu", Role::Menu).label(self.t("Opciones"))));
        for (i, id) in MENU_IDS.iter().enumerate() {
            if i == 3 {
                menu = menu.child(div().mx(px(tokens::SP_6)).my(px(tokens::SP_2)).h(px(1.)).bg(color(tokens::C_FILL_3)));
            }
            let focus = self.menu_focus[i].clone();
            let text: SharedString = texts[i].into();
            let item = div()
                .id(*id)
                .relative()
                .flex()
                .items_center()
                .gap(px(tokens::SP_10))
                .min_h(px(tokens::HIT_MIN))
                .px(px(tokens::SP_10))
                .py(px(tokens::SP_6))
                .rounded(px(tokens::R_12))
                .text_size(px(tokens::FS_13))
                // `line-height: normal` (17 px at 13): the items are 30 px apart like the web's (B13)
                .line_height(crate::components::kit::lh(tokens::FS_13))
                .cursor_pointer()
                .track_focus(&focus)
                .hover(|s| s.bg(color(tokens::C_FILL_3)))
                .focus(|s| s.bg(color(tokens::C_FILL_3)))
                .on_click(cx.listener(move |v, _, window, cx| match i {
                    0 => v.toggle_top(cx),
                    1 => {
                        let next = if v.layout() == Layout::Card { Layout::Bar } else { Layout::Card };
                        v.set_layout(next, window, cx);
                    }
                    2 => v.gaming(window, cx),
                    _ => v.close_to_tray(window, cx),
                }))
                .child(icon(icons_[i], 15.0, tokens::GM_INK))
                // wraps in the narrowest card like the web's `span { flex: 1 }` instead of running out (C753)
                .child(div().flex_auto().min_w(px(0.)).child(text.clone()))
                .when(i == 0, |d| {
                    d.child(div().text_color(color(tokens::C_OK)).when(!top, |d| d.invisible()).child("✓"))
                })
                .child(registry::overlay(Meta::new(*id, Role::MenuItem).tab(10 + i as isize, &focus).label(text)));
            menu = menu.child(item);
        }
        menu.into_any_element()
    }

    fn ask(&self, cx: &mut Context<Self>) -> AnyElement {
        let text = self.t("Los clics van a pasar a lo que está detrás. Para volver: Ctrl+Shift+G o el ícono de Bakin en la bandeja.");
        let no = Chip::new("m-ask-no", 20, self.t("Cancelar")).on_click(cx.listener(|v, _, window, cx| v.close_pop(window, cx)));
        let yes = Chip::new("m-ask-yes", 21, self.t("Activar")).primary(true).on_click(cx.listener(|v, _, window, cx| v.ask_yes(window, cx)));
        div()
            .id("m-ask")
            .relative()
            .flex()
            .flex_col()
            .gap(px(tokens::SP_8))
            .px(px(tokens::SP_12))
            .py(px(tokens::SP_10))
            .rounded(px(tokens::R_16))
            .bg(color(tokens::C_BASE))
            .shadow(Self::ring())
            .text_size(px(tokens::FS_12))
            .occlude()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .child(div().text_size(px(tokens::FS_13)).font_weight(FontWeight::SEMIBOLD).child(self.t("Modo gaming")))
                    .child(div().text_color(color(tokens::GM_INK_MUTED)).child(text)),
            )
            .child(div().flex().justify_end().gap(px(tokens::SP_6)).child(no).child(yes))
            .child(registry::overlay(Meta::new("m-ask", Role::Dialog).label(self.t("Modo gaming"))))
            .into_any_element()
    }

    #[cfg(feature = "probe")]
    fn publish(&self, window: &Window, cx: &App) {
        let song = self.now.song.as_ref();
        crate::probe::publish(
            "mini",
            serde_json::json!({
                "layout": self.layout().name(),
                "chosen": self.prefs.layout.name(),
                "card": self.prefs.card,
                "remember": self.prefs.remember,
                "x": self.prefs.x, "y": self.prefs.y,
                "through": self.through,
                "click_through": self.hwnd.map(win::is_click_through),
                "topmost": self.hwnd.map(win::is_topmost),
                "layer": if self.on_top() { "top" } else { "normal" },
                "pop": self.pop.map(|p| if p == Pop::Menu { "menu" } else { "ask" }),
                "pop_up": self.pop_up,
                "pop_room": self.pop_room,
                "frame": self.hwnd.map(win::has_frame),
                "areas": work_areas(cx),
                "hot": self.hot,
                "dim": self.dim_on(),
                "dimmed": self.dimmed,
                "volume": self.now.volume,
                "volnote": self.volnote.as_ref().map(|s| s.to_string()),
                "title": song.map(|s| s.title.to_string()),
                "playing": self.now.playing,
                "time": self.now.time,
                "duration": self.now.duration,
                "lyric": self.now.lyric.as_ref().map(|s| s.to_string()),
                "menu": self.menu_texts(),
                "viewport": [f32::from(window.viewport_size().width), f32::from(window.viewport_size().height)],
            }),
        );
    }
}

/// Every screen's work area (logical px). A test copy (`BAKIN_HOME`) can be given its own with
/// `BAKIN_FAKE_WORK_AREAS=x,y,w,h;…`: the smoke's windows live off every monitor (QA C730), and
/// C750 still needs a screen whose bottom is just under the mini.
pub fn work_areas(cx: &App) -> Vec<super::Area> {
    if let Some(fake) = std::env::var_os("BAKIN_HOME").and(std::env::var("BAKIN_FAKE_WORK_AREAS").ok()) {
        let areas: Vec<super::Area> = fake
            .split(';')
            .filter_map(|a| {
                let v: Vec<f32> = a.split(',').filter_map(|n| n.trim().parse().ok()).collect();
                (v.len() == 4).then(|| (v[0], v[1], v[2], v[3]))
            })
            .collect();
        if !areas.is_empty() {
            return areas;
        }
    }
    cx.displays()
        .iter()
        .map(|d| {
            let b = d.visible_bounds();
            (f32::from(b.origin.x), f32::from(b.origin.y), f32::from(b.size.width), f32::from(b.size.height))
        })
        .collect()
}

impl Render for MiniView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        registry::begin_frame(window);
        if !self.perf_shown && bakin_core::perf::enabled() {
            self.perf_shown = true;
            bakin_core::perf::until_paint("mini", "screen", "mini", registry::opened_since(), &[]);
        }
        if let Some(cache) = cx.try_global::<SharedCache>().map(|c| c.0.clone()) {
            cache.update(cx, |c, cx| c.begin_frame(window, cx));
        }
        let hovered = self.hot_forced.unwrap_or_else(|| window.is_window_hovered());
        if hovered != self.hot {
            self.hot = hovered;
            self.hover_changed(hovered, window, cx);
        }
        // the focused control went away (a shape without it, the gaming mode): back to the window,
        // so keys and actions still reach it. Inside the window only: never the foreground.
        if window.focused(cx).is_none() {
            let focus = self.focus.clone();
            window.defer(cx, move |w, cx| {
                if w.focused(cx).is_none() {
                    focus.focus(w, cx);
                }
            });
        }
        #[cfg(feature = "probe")]
        self.publish(window, cx);
        // the window's title: «{tema} · Bakin» (the taskbar's tooltip, Alt+Tab)
        let title = match &self.now.song {
            Some(s) => format!("{} · Bakin", s.title),
            None => "Bakin".to_string(),
        };
        if title != self.title {
            window.set_window_title(&title);
            self.title = title;
        }

        let layout = self.layout();
        let (_, h) = self.shape_size();
        let shape = match layout {
            Layout::Bar => self.bar(window, cx),
            Layout::Card => self.card(window, cx),
            Layout::Info => self.info(window, cx),
        };
        let shape = div().relative().flex_none().w_full().h(px(h)).child(shape);
        // The window resizes a moment after ⋯ (from a task): drawn into the old, song-sized
        // window, the menu pushed the song out (opening upwards) or was cut, and that frame is
        // what Windows stretched to the new size until the next one (the «window that
        // stretches» the user saw, C770). The pop shows once there is room for it.
        let room = f32::from(window.viewport_size().height) - h;
        if room <= 0.5 {
            self.closing_up = false;
        }
        let pop = self.pop.filter(|_| room > 0.5).map(|kind| {
            let inner = if kind == Pop::Menu { self.menu(cx) } else { self.ask(cx) };
            // its natural height, measured once laid out: the window's room follows it (C751)
            let me = cx.entity().downgrade();
            let measure = gpui::canvas(
                move |b, window, cx| {
                    let room = (f32::from(b.size.height) + 2.0 * tokens::SP_6).ceil();
                    window.defer(cx, move |window, cx| {
                        let _ = me.update(cx, |v, cx| v.fit_pop(room, window, cx));
                    });
                },
                |_, _, _, _| {},
            )
            .absolute()
            .top_0()
            .left_0()
            .size_full();
            let inner = div().relative().flex_none().flex().flex_col().child(inner).child(measure);
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_h(px(0.))
                .px(px(tokens::SP_8))
                .py(px(tokens::SP_6))
                .when(self.pop_up > 0.0, |d| d.justify_end())
                .child(inner)
        });
        let up = (self.pop_up > 0.0 || self.closing_up) && room > 0.5;
        let root = div()
            .id("mini")
            .key_context("BakinMini")
            .track_focus(&self.focus)
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .font(ui_font())
            .text_color(color(tokens::GM_INK))
            .when(self.dimmed, |d| d.opacity(0.55))
            .on_key_down(cx.listener(Self::key))
            // the wheel anywhere, over a button too (a window-wide listener: the buttons occlude
            // what's under them, so the drag area doesn't take their clicks)
            .child({
                let me = cx.entity().downgrade();
                gpui::canvas(|_, _, _| {}, move |_, _, window, _| {
                    let me = me.clone();
                    window.on_mouse_event(move |e: &ScrollEvent, phase, window, cx| {
                        if phase == gpui::DispatchPhase::Bubble {
                            let _ = me.update(cx, |v, cx| v.wheel(e, window, cx));
                        }
                    });
                })
                .absolute()
                .size_0()
            })
            .on_action(cx.listener(|v, _: &Expand, window, cx| v.expand(window, cx)))
            .on_action(cx.listener(|v, _: &ThroughOn, window, cx| v.set_through(true, window, cx)))
            .on_action(cx.listener(|v, _: &ThroughOff, window, cx| v.set_through(false, window, cx)))
            .on_action(cx.listener(|v, _: &ShowCard, window, cx| v.set_layout(Layout::Card, window, cx)))
            .on_action(cx.listener(|v, _: &ShowBar, window, cx| v.set_layout(Layout::Bar, window, cx)))
            .on_action(cx.listener(|v, _: &OpenMenu, window, cx| v.open_pop(Pop::Menu, window, cx)))
            .on_action(cx.listener(|v, _: &ClosePop, window, cx| v.close_pop(window, cx)))
            .on_action(cx.listener(|v, _: &ToggleTop, _, cx| v.toggle_top(cx)))
            .on_action(cx.listener(|v, _: &CloseToTray, window, cx| v.close_to_tray(window, cx)))
            .on_action(cx.listener(|v, _: &HoverOn, _, cx| {
                v.hot_forced = Some(true);
                cx.notify();
            }))
            .on_action(cx.listener(|v, _: &HoverOff, _, cx| {
                v.hot_forced = Some(false);
                cx.notify();
            }));
        // the song keeps its place; the room the window made is above it (near the screen's
        // bottom) or below
        // painted last: the frame's work time (the telemetry's `mini` frames)
        if up {
            root.when(pop.is_none(), |d| d.justify_end()).children(pop).child(shape).child(registry::frame_end("mini"))
        } else {
            root.child(shape).children(pop).child(registry::frame_end("mini"))
        }
    }
}
