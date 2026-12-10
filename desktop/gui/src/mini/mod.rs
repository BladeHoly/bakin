//! «Modo mínimo» in GPUI (PLAN-1.0 α2, M1; PAR §11): the music bar in a small window of its
//! own, with the same shapes, texts, menus and memory as the web one had (the 0.x Tauri
//! app's, removed in β B3).
//!
//! * [`Layout`]: `bar` 420×64, `card` a square of 160–400 (224 by default) resized by its corner,
//!   `info` 340×56 — what the gaming mode shows, never picked.
//! * [`Prefs`] (`BakinData/mini.json`, the Tauri shell's own format): remember the place (on by
//!   default), where, the shape, the card's side. The window's options the page kept in
//!   `localStorage` (`bakin.mini.layer`, `.dim`, `.through-told`, `bakin.skip`) are read from
//!   `ui-state.json` ([`bakin_core::ui_state`], A12).
//! * Geometry ([`clamp_to_monitors`], [`bottom_right`], [`grows_down`], [`square_side`]): the
//!   Tauri shell's, with its tests.
//! * [`Port`]: what the view needs of the player: the state to draw ([`NowPlaying`], read without
//!   JSON from `bakin_media::Live` by the app) and where commands go. The view never waits on it.
//! * [`view::MiniView`]: the window's content; [`win`]: the Win32 bits GPUI doesn't have
//!   (on top or not, clicks through, moving and sizing without activating).

pub mod view;
pub mod win;

use std::path::{Path, PathBuf};

use gpui::SharedString;
use serde_json::{json, Value};

pub use view::{HostEvent, MiniView};

/// How far from the screen's edges the mini opens by default (logical px).
pub const MARGIN: f32 = 24.0;
/// The card's side: the user resizes it by its corner, within these.
pub const CARD_MIN: f32 = 160.0;
pub const CARD_MAX: f32 = 400.0;
pub const CARD_DEFAULT: f32 = 224.0;
/// Room the window makes below (or above) the song for ⋯'s menu and for the gaming question,
/// when it opens: what they measure in the bar (the menu: four 29 px items 1 px apart, the line,
/// 4 px of padding; the pop's 6 px above and below). Once laid out the room follows what they
/// really measure (a wrapped line in a narrow card, English): `MiniView::fit_pop` (QA C751).
/// The web makes a fixed 168/128 and leaves the rest see-through.
pub const POP_MENU: f32 = 145.0;
pub const POP_ASK: f32 = 134.0;
/// What the wheel moves the volume by, per notch.
pub const WHEEL_STEP: f32 = 0.05;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Layout {
    /// One row: cover, song, buttons; everything in sight (0.24).
    #[default]
    Bar,
    /// The cover as a square, the controls over it on hover; resizable (0.24).
    Card,
    /// Cover and song only: what the gaming mode shows while clicks go through.
    Info,
}

impl Layout {
    pub fn name(self) -> &'static str {
        match self {
            Layout::Bar => "bar",
            Layout::Card => "card",
            Layout::Info => "info",
        }
    }

    pub fn parse(s: &str) -> Option<Layout> {
        match s {
            "bar" => Some(Layout::Bar),
            "card" => Some(Layout::Card),
            "info" => Some(Layout::Info),
            _ => None,
        }
    }

    /// The window's size (logical px) in this shape.
    pub fn size(self, card: f32) -> (f32, f32) {
        match self {
            Layout::Bar => (420.0, 64.0),
            Layout::Card => {
                let side = card.clamp(CARD_MIN, CARD_MAX);
                (side, side)
            }
            Layout::Info => (340.0, 56.0),
        }
    }
}

/// `mini.json`, as the Tauri shell writes it.
#[derive(Clone, Debug, PartialEq)]
pub struct Prefs {
    /// «Recordar dónde estaba»: on unless the user turns it off.
    pub remember: bool,
    pub x: Option<f32>,
    pub y: Option<f32>,
    pub layout: Layout,
    /// the card's side, as the user left it
    pub card: f32,
}

impl Default for Prefs {
    fn default() -> Self {
        Prefs { remember: true, x: None, y: None, layout: Layout::Bar, card: CARD_DEFAULT }
    }
}

impl Prefs {
    pub fn path(data_dir: &Path) -> PathBuf {
        data_dir.join("mini.json")
    }

    /// Reads `mini.json`; anything missing takes its default, a file that isn't ours (an unknown
    /// layout) is ignored as a whole, like serde did in the shell.
    pub fn from_json(v: &Value) -> Option<Prefs> {
        let d = Prefs::default();
        let obj = v.as_object()?;
        let num = |k: &str| obj.get(k).and_then(Value::as_f64).map(|x| x as f32);
        let layout = match obj.get("layout") {
            None | Some(Value::Null) => d.layout,
            Some(l) => Layout::parse(l.as_str()?)?,
        };
        Some(Prefs {
            remember: obj.get("remember").and_then(Value::as_bool).unwrap_or(d.remember),
            x: num("x"),
            y: num("y"),
            layout,
            card: num("card").unwrap_or(d.card),
        })
    }

    pub fn to_json(&self) -> Value {
        json!({ "remember": self.remember, "x": self.x, "y": self.y, "layout": self.layout.name(), "card": self.card })
    }

    pub fn load(data_dir: &Path) -> Prefs {
        std::fs::read_to_string(Prefs::path(data_dir))
            .ok()
            .and_then(|t| serde_json::from_str::<Value>(&t).ok())
            .and_then(|v| Prefs::from_json(&v))
            .unwrap_or_default()
    }

    /// Written atomically (a temporary file, then a rename), pretty like the shell's.
    pub fn save(&self, data_dir: &Path) {
        let path = Prefs::path(data_dir);
        let _ = std::fs::create_dir_all(data_dir);
        let tmp = path.with_extension("tmp");
        if let Ok(text) = serde_json::to_string_pretty(&self.to_json()) {
            if std::fs::write(&tmp, text).is_ok() {
                let _ = std::fs::rename(&tmp, &path);
            }
        }
    }

    /// The shape shown: the song only while clicks go through; the card if chosen (and
    /// remembered); else the bar (also an older choice of «the song only»).
    pub fn shown(&self, through: bool) -> Layout {
        if through {
            Layout::Info
        } else if self.remember && self.layout == Layout::Card {
            Layout::Card
        } else {
            Layout::Bar
        }
    }
}

/// A screen's work area (x, y, width, height), logical px.
pub type Area = (f32, f32, f32, f32);

/// Where a `w`×`h` window remembered at (`x`, `y`) may go: inside the work area of the monitor
/// that holds its centre, pushed in if it sticks out. None when that monitor is gone.
pub fn clamp_to_monitors(x: f32, y: f32, w: f32, h: f32, areas: &[Area]) -> Option<(f32, f32)> {
    let (cx, cy) = (x + w / 2.0, y + h / 2.0);
    let &(ax, ay, aw, ah) = areas.iter().find(|&&(ax, ay, aw, ah)| cx >= ax && cx < ax + aw && cy >= ay && cy < ay + ah)?;
    Some((x.min(ax + aw - w).max(ax), y.min(ay + ah - h).max(ay)))
}

/// The default place of a `w`×`h` window: the bottom right of a work area, [`MARGIN`] in.
pub fn bottom_right((ax, ay, aw, ah): Area, w: f32, h: f32) -> (f32, f32) {
    (ax + aw - w - MARGIN, ay + ah - h - MARGIN)
}

/// Whether a window at `pos`, `height` tall, can grow `extra` down and stay on the work area its
/// top-left corner is on (no such area: nothing stops it).
pub fn grows_down(pos: (f32, f32), height: f32, extra: f32, areas: &[Area]) -> bool {
    let bottom = areas
        .iter()
        .find(|&&(ax, ay, aw, ah)| pos.0 >= ax && pos.0 < ax + aw && pos.1 >= ay && pos.1 < ay + ah)
        .map(|&(_, ay, _, ah)| ay + ah)
        .unwrap_or(f32::MAX);
    pos.1 + height + extra <= bottom
}

/// The side a resized card settles on: the larger of the two, within its limits.
pub fn square_side(width: f32, height: f32) -> f32 {
    width.max(height).clamp(CARD_MIN, CARD_MAX)
}

/// Where the mini opens: where it was if remembered and that screen is there, else the bottom
/// right of `home` (the screen of the big window, or the primary one).
pub fn place(prefs: &Prefs, layout: Layout, areas: &[Area], home: Option<Area>) -> Option<(f32, f32)> {
    let (w, h) = layout.size(prefs.card);
    let remembered = match (prefs.remember, prefs.x, prefs.y) {
        (true, Some(x), Some(y)) => clamp_to_monitors(x, y, w, h, areas),
        _ => None,
    };
    remembered.or_else(|| home.or_else(|| areas.first().copied()).map(|a| bottom_right(a, w, h)))
}

/// A song as the mini shows it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Song {
    pub id: SharedString,
    /// The title, or the file name when it has none.
    pub title: SharedString,
    pub artist: SharedString,
    pub album: SharedString,
    /// The image cache's key for its cover (`images::thumb`), if it may have one.
    pub cover: Option<SharedString>,
}

impl Song {
    /// «artist · album», what of them there is.
    pub fn subtitle(&self) -> SharedString {
        let parts: Vec<&str> = [self.artist.as_ref(), self.album.as_ref()].into_iter().filter(|s| !s.is_empty()).collect();
        parts.join(" · ").into()
    }
}

/// What the view draws, read from the player at once.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct NowPlaying {
    pub song: Option<Song>,
    pub playing: bool,
    pub time: f32,
    pub duration: f32,
    pub volume: f32,
    /// The line of the song's local lyrics being sung (synced `.lrc` only).
    pub lyric: Option<SharedString>,
}

/// What the view asks of the player.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Command {
    Toggle,
    /// ⏮/⏭ click: this many seconds (negative: back).
    SkipSecs(f32),
    Prev,
    Next,
    Seek(f32),
    Volume(f32),
}

/// The player, as the view sees it. `now` must answer at once (no waiting on the player).
pub trait Port: 'static {
    fn now(&self) -> NowPlaying;
    fn send(&self, cmd: Command);
}

/// «m:ss» like the web's `clock`.
pub fn clock(secs: f32) -> String {
    let s = secs.max(0.0).floor() as u64;
    format!("{}:{:02}", s / 60, s % 60)
}

/// What the time reads: «m:ss / m:ss» (no duration: just the time; no song: nothing).
pub fn time_text(now: &NowPlaying) -> SharedString {
    if now.song.is_none() {
        return SharedString::default();
    }
    if now.duration > 0.0 {
        format!("{} / {}", clock(now.time), clock(now.duration)).into()
    } else {
        clock(now.time).into()
    }
}

/// The volume after `notches` of the wheel (up: positive), 5 % each, within 0–100 %.
pub fn wheel_volume(volume: f32, notches: f32) -> f32 {
    (volume + notches.signum() * WHEEL_STEP).clamp(0.0, 1.0)
}

/// The texts, Spanish as the source like the page: English from `bakin_core::i18n` (the table
/// generated from `desktop/ui/i18n/en.js`, the web's very texts) when Bakin speaks English.
pub fn tr(es: &'static str, english: bool) -> &'static str {
    if english { bakin_core::i18n::english_of(es).unwrap_or(es) } else { es }
}

/// `tr` with `{name}` placeholders filled.
pub fn tr_vars(es: &'static str, english: bool, vars: &[(&str, &dyn std::fmt::Display)]) -> String {
    bakin_core::i18n::fill(tr(es, english), vars)
}

/// Whether Bakin speaks English (`ui-settings.json` › `lang`; `auto` follows Windows).
pub fn english(data_dir: &Path) -> bool {
    bakin_core::i18n::from_settings(data_dir) == bakin_core::i18n::Lang::En
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREENS: [Area; 2] = [(0.0, 0.0, 1920.0, 1040.0), (1920.0, -400.0, 1080.0, 1880.0)];

    #[test]
    fn a_remembered_place_on_a_screen_stays() {
        assert_eq!(clamp_to_monitors(100.0, 200.0, 500.0, 72.0, &SCREENS), Some((100.0, 200.0)));
        assert_eq!(clamp_to_monitors(2000.0, -300.0, 248.0, 384.0, &SCREENS), Some((2000.0, -300.0)));
    }

    #[test]
    fn half_out_of_the_screen_is_pushed_back_in() {
        assert_eq!(clamp_to_monitors(1700.0, 990.0, 340.0, 80.0, &SCREENS), Some((1580.0, 960.0)));
    }

    #[test]
    fn a_monitor_that_is_gone_means_the_default_place() {
        assert_eq!(clamp_to_monitors(5000.0, 100.0, 500.0, 72.0, &SCREENS), None);
        assert_eq!(clamp_to_monitors(100.0, 100.0, 500.0, 72.0, &[]), None);
        let p = Prefs { x: Some(5000.0), y: Some(100.0), ..Prefs::default() };
        assert_eq!(place(&p, Layout::Bar, &SCREENS, None), Some((1920.0 - 420.0 - 24.0, 1040.0 - 64.0 - 24.0)));
        let forget = Prefs { remember: false, x: Some(100.0), y: Some(100.0), ..Prefs::default() };
        assert_eq!(place(&forget, Layout::Bar, &SCREENS, Some(SCREENS[1])), Some(bottom_right(SCREENS[1], 420.0, 64.0)));
    }

    #[test]
    fn the_default_place_is_bottom_right() {
        assert_eq!(bottom_right(SCREENS[0], 500.0, 72.0), (1396.0, 944.0));
        assert_eq!(bottom_right(SCREENS[1], 224.0, 224.0), (2752.0, 1232.0));
    }

    #[test]
    fn a_menu_grows_down_unless_the_screen_ends() {
        assert!(grows_down((100.0, 100.0), 72.0, 300.0, &SCREENS));
        assert!(grows_down((100.0, 668.0), 72.0, 300.0, &SCREENS)); // exactly to the bottom
        assert!(!grows_down((100.0, 900.0), 72.0, 300.0, &SCREENS));
        assert!(grows_down((2000.0, 900.0), 72.0, 300.0, &SCREENS)); // the tall screen on the right
        assert!(grows_down((5000.0, 5000.0), 72.0, 300.0, &SCREENS)); // on no known screen
    }

    #[test]
    fn what_is_shown() {
        let mut p = Prefs { layout: Layout::Card, ..Prefs::default() };
        assert_eq!(p.shown(false), Layout::Card);
        assert_eq!(p.shown(true), Layout::Info);
        p.remember = false;
        assert_eq!(p.shown(false), Layout::Bar);
        assert_eq!(Layout::Info.size(CARD_DEFAULT), (340.0, 56.0));
        let old = Prefs { layout: Layout::Info, ..Prefs::default() };
        assert_eq!(old.shown(false), Layout::Bar);
    }

    #[test]
    fn prefs_round_trip_and_read_the_shells_files() {
        let p = Prefs { remember: true, x: Some(-1200.5), y: Some(30.0), layout: Layout::Info, card: 300.0 };
        let text = serde_json::to_string(&p.to_json()).unwrap();
        assert!(text.contains(r#""layout":"info""#));
        let back = Prefs::from_json(&serde_json::from_str(&text).unwrap()).unwrap();
        assert_eq!(back, p);
        assert!(Prefs::from_json(&json!({"layout": "huge"})).is_none());
        // what the Tauri shell wrote (serde, pretty)
        let shell = "{\n  \"remember\": true,\n  \"x\": 1476.0,\n  \"y\": 952.0,\n  \"layout\": \"card\",\n  \"card\": 260.0\n}";
        let p = Prefs::from_json(&serde_json::from_str(shell).unwrap()).unwrap();
        assert_eq!((p.x, p.y, p.layout, p.card), (Some(1476.0), Some(952.0), Layout::Card, 260.0));
    }

    #[test]
    fn old_or_partial_prefs_files_still_load() {
        let p = Prefs::from_json(&json!({"x": 10})).unwrap();
        assert!(p.remember && p.layout == Layout::Bar && p.x == Some(10.0) && p.y.is_none());
        let p = Prefs::from_json(&json!({"layout": "card", "remember": false})).unwrap();
        assert!(!p.remember && p.layout == Layout::Card);
        assert_eq!(p.card, CARD_DEFAULT);
    }

    #[test]
    fn the_card_stays_square_within_its_limits() {
        assert_eq!(Layout::Card.size(300.0), (300.0, 300.0));
        assert_eq!(Layout::Card.size(90.0), (CARD_MIN, CARD_MIN));
        assert_eq!(Layout::Card.size(900.0), (CARD_MAX, CARD_MAX));
        assert_eq!(Layout::Bar.size(300.0), (420.0, 64.0));
        assert_eq!(square_side(260.0, 230.0), 260.0);
        assert_eq!(square_side(100.0, 120.0), CARD_MIN);
        assert_eq!(square_side(500.0, 300.0), CARD_MAX);
    }

    #[test]
    fn times_and_the_wheel() {
        let mut now = NowPlaying::default();
        assert_eq!(time_text(&now), "");
        now.song = Some(Song::default());
        now.time = 65.9;
        assert_eq!(time_text(&now), "1:05");
        now.duration = 200.0;
        assert_eq!(time_text(&now), "1:05 / 3:20");
        assert!((wheel_volume(0.8, 3.0) - 0.85).abs() < 1e-6);
        assert!((wheel_volume(0.8, -1.0) - 0.75).abs() < 1e-6);
        assert_eq!(wheel_volume(0.98, 1.0), 1.0);
        assert_eq!(wheel_volume(0.02, -1.0), 0.0);
        let s = Song { artist: "A".into(), album: "".into(), ..Song::default() };
        assert_eq!(s.subtitle(), "A");
        let s = Song { artist: "A".into(), album: "B".into(), ..Song::default() };
        assert_eq!(s.subtitle(), "A · B");
    }

    #[test]
    fn every_text_has_its_english() {
        for es in ["Nada sonando", "Siempre encima", "Ver como tarjeta", "Ver como barra", "Modo gaming", "Cerrar y seguir en la bandeja", "Cancelar", "Activar", "Más opciones", "Ir a ese momento", "Arrastrar para cambiar el tamaño", "Volver a la ventana completa (Esc)", "Los clics van a pasar a lo que está detrás. Para volver: Ctrl+Shift+G o el ícono de Bakin en la bandeja."] {
            assert_ne!(tr(es, true), es);
            assert_eq!(tr(es, false), es);
        }
        assert_eq!(tr_vars("Volumen {pct} %", true, &[("pct", &62)]), "Volume 62 %");
    }
}
