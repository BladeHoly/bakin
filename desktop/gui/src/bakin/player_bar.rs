//! The player bar (`#player`, `wirePlayer`): three zones.
//!
//! * Left: the cover, the title and «artist · album», cut with «…» when long (the whole of them
//!   on hover); a click shows the song in the list.
//! * Centre: ⤨ ⏮ ▶ ⏭ 🔁 **on top**, then the progress bar with its times at both ends (a right
//!   click on it opens «Repetir un tramo» at the pointer; the A–B stretch is drawn on it; the
//!   user's order since 2026-12-09, QA C1033: it was the bar on top). ⤨ is green when on,
//!   with a mark for its kind (✦ smart, ◉ album, ● artist) and a right click for the kind; ⏮/⏭ skip
//!   N seconds with a click and change song with a right click; 🔁 cycles off → all → one («1»).
//! * Right: the sleep timer's line («Para a las 23:30»), ♥, «Letra», «Cola», «Temporizador»
//!   (pressed while a timer runs), «Modo mínimo», mute and the volume.
//!
//! Every button is a tab stop with a name; the owner gets one [`PlayerAction`].

use std::rc::Rc;

use gpui::{div, prelude::*, px, App, FontWeight, IntoElement, MouseButton, MouseDownEvent, Pixels, Point, RenderOnce, SharedString, Window};

use crate::components::Slider;
use super::{chip_hover, clock, icon, icons, pressed, round_button, tabular, REM};
use crate::components::{focus_handle, ui_font_weight, Material, Surface};
use crate::registry::{self, Meta, Role};
use crate::{color, images, tokens};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShuffleKind {
    Random,
    Smart,
    Album,
    Artist,
}

impl ShuffleKind {
    pub const ALL: [ShuffleKind; 4] = [ShuffleKind::Random, ShuffleKind::Smart, ShuffleKind::Album, ShuffleKind::Artist];
    /// The mark in ⤨'s corner (`.pl-mode`).
    pub fn mark(self) -> &'static str {
        match self {
            ShuffleKind::Random => "",
            ShuffleKind::Smart => "✦",
            ShuffleKind::Album => "◉",
            ShuffleKind::Artist => "●",
        }
    }
    /// The menu's name and line (`#shuffle-menu`).
    pub fn label(self) -> (&'static str, &'static str) {
        match self {
            ShuffleKind::Random => ("Totalmente al azar", "Cualquier orden"),
            ShuffleKind::Smart => ("Inteligente", "Más favoritas y lo que hace rato no suena; nunca el mismo artista seguido"),
            ShuffleKind::Album => ("Por álbum", "Álbumes enteros en orden; los álbumes, al azar"),
            ShuffleKind::Artist => ("Por artista", "Un artista a la vez, sus temas mezclados; los artistas, al azar"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Repeat {
    Off,
    All,
    One,
}

impl Repeat {
    pub fn next(self) -> Repeat {
        match self {
            Repeat::Off => Repeat::All,
            Repeat::All => Repeat::One,
            Repeat::One => Repeat::Off,
        }
    }
    fn title(self) -> &'static str {
        match self {
            Repeat::Off => "Repetir: no (R)",
            Repeat::All => "Repetir: toda la cola (R)",
            Repeat::One => "Repetir: este tema (R)",
        }
    }
}

/// What the user did on the bar.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PlayerAction {
    Locate,
    Shuffle,
    /// Right click on ⤨: the kinds' menu, at the pointer.
    ShuffleMenu(Point<Pixels>),
    /// ⏮ click: back N seconds. Right click: the previous song.
    Back,
    PrevSong,
    PlayPause,
    Forward,
    NextSong,
    Repeat,
    /// Jump to this second.
    Seek(f32),
    /// Right click on the progress bar: «Repetir un tramo» at this second, at the pointer.
    AbMenu(f32, Point<Pixels>),
    Fav,
    Lyrics,
    Queue,
    Timer,
    Mini,
    Mute,
    /// 0..=1
    Volume(f32),
}

type OnAction = Rc<dyn Fn(PlayerAction, &mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct PlayerBar {
    test_id: SharedString,
    tab_index: isize,
    title: SharedString,
    subtitle: SharedString,
    cover: Option<SharedString>,
    playing: bool,
    shuffle: Option<ShuffleKind>,
    repeat: Repeat,
    fav: bool,
    lyrics: bool,
    /// The sleep timer's line; `Some` also presses «Temporizador».
    timer: Option<SharedString>,
    muted: bool,
    volume: f32,
    position: f32,
    duration: f32,
    /// A (and B once chosen), in seconds.
    ab: Option<(f32, Option<f32>)>,
    skip: u32,
    /// ≤ 900 px: two rows, the song and the side buttons on top, the controls under them
    /// (`.player { grid-template-columns: minmax(0, 1fr) auto }`, `.pl-center` on row 2).
    two_rows: bool,
    on_action: Option<OnAction>,
}

impl PlayerBar {
    /// Tab stops run from `tab_index`: locate, ⤨, ⏮, ▶, ⏭, 🔁, progress, ♥, Letra, Cola,
    /// Temporizador, Modo mínimo, Silenciar, Volumen.
    pub fn new(test_id: impl Into<SharedString>, tab_index: isize) -> Self {
        Self {
            test_id: test_id.into(),
            tab_index,
            title: SharedString::default(),
            subtitle: SharedString::default(),
            cover: None,
            playing: false,
            shuffle: None,
            repeat: Repeat::Off,
            fav: false,
            lyrics: false,
            timer: None,
            muted: false,
            volume: 0.8,
            position: 0.0,
            duration: 0.0,
            ab: None,
            skip: 10,
            two_rows: false,
            on_action: None,
        }
    }
    pub fn song(mut self, title: impl Into<SharedString>, subtitle: impl Into<SharedString>, cover: Option<SharedString>) -> Self {
        self.title = title.into();
        self.subtitle = subtitle.into();
        self.cover = cover;
        self
    }
    pub fn playing(mut self, on: bool) -> Self {
        self.playing = on;
        self
    }
    pub fn shuffle(mut self, kind: Option<ShuffleKind>) -> Self {
        self.shuffle = kind;
        self
    }
    pub fn repeat(mut self, r: Repeat) -> Self {
        self.repeat = r;
        self
    }
    pub fn fav(mut self, on: bool) -> Self {
        self.fav = on;
        self
    }
    pub fn lyrics(mut self, on: bool) -> Self {
        self.lyrics = on;
        self
    }
    pub fn timer(mut self, line: Option<SharedString>) -> Self {
        self.timer = line;
        self
    }
    pub fn muted(mut self, on: bool) -> Self {
        self.muted = on;
        self
    }
    pub fn volume(mut self, v: f32) -> Self {
        self.volume = v;
        self
    }
    pub fn time(mut self, position: f32, duration: f32) -> Self {
        self.position = position;
        self.duration = duration;
        self
    }
    pub fn ab(mut self, ab: Option<(f32, Option<f32>)>) -> Self {
        self.ab = ab;
        self
    }
    /// ⏮/⏭'s seconds (`bakin.skip`, 10 by default).
    pub fn skip(mut self, secs: u32) -> Self {
        self.skip = secs;
        self
    }
    pub fn two_rows(mut self, on: bool) -> Self {
        self.two_rows = on;
        self
    }
    pub fn on_action(mut self, f: impl Fn(PlayerAction, &mut Window, &mut App) + 'static) -> Self {
        self.on_action = Some(Rc::new(f));
        self
    }

    pub fn id(test_id: &str, part: &str) -> SharedString {
        format!("{test_id}-{part}").into()
    }
}

/// `.pl-buttons .gm-chip-round`: 2.2rem; ▶: 2.6rem; the right side's: 2.1rem.
const CENTER_BTN: f32 = 2.2 * REM;
const PLAY_BTN: f32 = 2.6 * REM;
const SIDE_BTN: f32 = 2.1 * REM;
/// `.player svg`: 16 px; ▶'s 18.
const ICON: f32 = tokens::ICON;

impl RenderOnce for PlayerBar {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let act = self.on_action.clone();
        let fire = move |a: PlayerAction| {
            let act = act.clone();
            move |_: &gpui::ClickEvent, w: &mut Window, cx: &mut App| {
                if let Some(f) = &act {
                    f(a, w, cx)
                }
            }
        };
        let right = |a: PlayerAction, act: Option<OnAction>| {
            move |e: &MouseDownEvent, w: &mut Window, cx: &mut App| {
                cx.stop_propagation();
                if let Some(f) = &act {
                    let a = match a {
                        PlayerAction::ShuffleMenu(_) => PlayerAction::ShuffleMenu(e.position),
                        other => other,
                    };
                    f(a, w, cx)
                }
            }
        };
        let tid = self.test_id.clone();
        let tab = std::cell::Cell::new(self.tab_index);
        // one icon button: id, its name, the button's side, what it draws
        let button = |part: &str, name: SharedString, side: f32, window: &mut Window, cx: &mut App| {
            let id = PlayerBar::id(&tid, part);
            let t = tab.get();
            let focus = focus_handle(&id, t, window, cx);
            let b = round_button(id.clone(), side).aria_label(name.clone()).track_focus(&focus);
            let meta = registry::overlay(Meta::new(id, Role::Button).tab(t, &focus).label(name));
            tab.set(t + 1);
            (b, meta)
        };

        // ---- left: locate ----
        let (locate, locate_meta) = button("locate", "Mostrar el tema en la lista".into(), 0.0, window, cx);
        let cover = div()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(44.))
            .rounded(px(tokens::R_12))
            .overflow_hidden()
            .bg(color(tokens::C_FILL_2))
            .child(match &self.cover {
                Some(k) => images::thumb(k, 44.0, 44.0, window, cx)
                    .rounded(px(tokens::R_12))
                    .with_fallback(|| div().size(px(44.)).flex().items_center().justify_center().child(icon(icons::AUDIO, 22.0, tokens::GM_INK_MUTED)).into_any_element())
                    .into_any_element(),
                None => icon(icons::AUDIO, 22.0, tokens::GM_INK_MUTED).into_any_element(),
            });
        // C1032: the meta takes what's left of the zone and cuts with «…» (a long artist list ran
        // under ⤨ ⏮ ▶ ⏭ 🔁: `round_button` is `flex_none`, so the button never shrank); the
        // probe knows the texts, so the smoke sees them cut instead of overflowing
        let tid_title = PlayerBar::id(&self.test_id, "title");
        let tid_sub = PlayerBar::id(&self.test_id, "subtitle");
        let meta = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w(px(0.))
            .overflow_hidden()
            .child(
                div()
                    .relative()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .font(ui_font_weight(FontWeight::SEMIBOLD))
                    .text_size(px(tokens::FS_14))
                    .line_height(px(18.2))
                    .child(self.title.clone())
                    .child(registry::overlay(Meta::new(tid_title, Role::Label).text(self.title.clone(), ui_font_weight(FontWeight::SEMIBOLD), px(tokens::FS_14)))),
            )
            .child(
                div()
                    .relative()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .text_size(px(tokens::FS_12))
                    .line_height(px(15.6))
                    .text_color(color(tokens::GM_INK_MUTED))
                    .child(self.subtitle.clone())
                    .child(registry::overlay(Meta::new(tid_sub, Role::Label).text(self.subtitle.clone(), crate::components::ui_font(), px(tokens::FS_12)))),
            );
        // the whole title and artists on hover (they may be cut)
        let full: SharedString = if self.subtitle.is_empty() { self.title.clone() } else { format!("{}\n{}", self.title, self.subtitle).into() };
        let locate = locate
            .w_auto()
            .h_auto()
            .flex_shrink(1.0)
            .min_w(px(0.))
            .overflow_hidden()
            .tooltip(crate::components::hint(full))
            .justify_start()
            .gap(px(tokens::SP_12))
            .p(px(tokens::SP_4))
            .m(px(-3.2))
            .rounded(px(tokens::R_12))
            .hover(|s| s.bg(color(tokens::C_FILL_2)))
            .on_click(fire(PlayerAction::Locate))
            .child(cover)
            .child(meta)
            .child(locate_meta);
        let left = div().flex().items_center().min_w(px(0.)).flex_basis(px(0.)).flex_grow(1.0).child(locate);

        // ---- centre: the buttons ----
        let shuffle_on = self.shuffle.is_some();
        let kind = self.shuffle.unwrap_or(ShuffleKind::Random);
        let shuffle_name: SharedString = "Aleatorio; clic derecho: elegir el tipo".into();
        let (shuffle, m_shuffle) = button("shuffle", shuffle_name, CENTER_BTN, window, cx);
        // aria-pressed: the «on» fill and the rim, like any pressed chip
        let shuffle = pressed(chip_hover(shuffle), shuffle_on)
            .aria_toggled(if shuffle_on { gpui::Toggled::True } else { gpui::Toggled::False })
            .on_click(fire(PlayerAction::Shuffle))
            .on_mouse_down(MouseButton::Right, right(PlayerAction::ShuffleMenu(Default::default()), self.on_action.clone()))
            .child(icon(icons::SHUFFLE, ICON, if shuffle_on { tokens::C_OK } else { tokens::GM_INK_MUTED }))
            .when(shuffle_on && !kind.mark().is_empty(), |d| d.child(corner_mark(kind.mark(), 3.2, 2.4)))
            .child(m_shuffle);
        let skip = self.skip;
        let (prev, m_prev) = button("prev", "Atrasar; clic derecho: tema anterior".into(), CENTER_BTN, window, cx);
        let prev = chip_hover(prev)
            .on_click(fire(PlayerAction::Back))
            .on_mouse_down(MouseButton::Right, right(PlayerAction::PrevSong, self.on_action.clone()))
            .child(icon(icons::PREV, ICON, tokens::GM_INK))
            .child(m_prev);
        let (play, m_play) =
            button("play", if self.playing { "Pausar".into() } else { "Reproducir".into() }, PLAY_BTN, window, cx);
        let play = play
            .bg(color(tokens::C_INK_STRONG))
            .hover(|s| s.bg(color(0xffffffd2)))
            .on_click(fire(PlayerAction::PlayPause))
            .child(icon(if self.playing { icons::PAUSE } else { icons::PLAY }, 18.0, tokens::C_BASE_2))
            .child(m_play);
        let (next, m_next) = button("next", "Adelantar; clic derecho: tema siguiente".into(), CENTER_BTN, window, cx);
        let next = chip_hover(next)
            .on_click(fire(PlayerAction::Forward))
            .on_mouse_down(MouseButton::Right, right(PlayerAction::NextSong, self.on_action.clone()))
            .child(icon(icons::NEXT, ICON, tokens::GM_INK))
            .child(m_next);
        let rep_on = self.repeat != Repeat::Off;
        let (repeat, m_repeat) = button("repeat", self.repeat.title().into(), CENTER_BTN, window, cx);
        let repeat = chip_hover(repeat)
            .aria_toggled(if rep_on { gpui::Toggled::True } else { gpui::Toggled::False })
            .on_click(fire(PlayerAction::Repeat))
            .child(icon(icons::REPEAT, ICON, if rep_on { tokens::C_OK } else { tokens::GM_INK_MUTED }))
            .when(self.repeat == Repeat::One, |d| d.child(corner_mark("1", 4.0, 3.2)))
            .child(m_repeat);
        let _ = skip;
        let buttons = div().flex().items_center().gap(px(tokens::SP_6)).child(shuffle).child(prev).child(play).child(next).child(repeat);

        // ---- centre: the progress bar, under the buttons ----
        let seek_id = PlayerBar::id(&self.test_id, "seek");
        let dur = self.duration.max(0.0);
        let frac = if dur > 0.0 { (self.position / dur).clamp(0.0, 1.0) } else { 0.0 };
        let band = self.ab.map(|(a, b)| {
            let a = if dur > 0.0 { a / dur } else { 0.0 };
            (a, b.map(|b| if dur > 0.0 { b / dur } else { 0.0 }).unwrap_or(a))
        });
        let act = self.on_action.clone();
        let act_r = self.on_action.clone();
        let seek = Slider::new(seek_id, tab.get(), "Posición", frac, 0.0, 1.0)
            .w_full()
            .track(4.0, 12.0)
            .band(band)
            .hover_text(move |v| clock(v * dur).into())
            .step(if dur > 0.0 { 5.0 / dur } else { 0.05 })
            .on_change(move |v, w, cx| {
                if let Some(f) = &act {
                    f(PlayerAction::Seek(v * dur), w, cx)
                }
            })
            .on_right_click(move |v, p, w, cx| {
                if let Some(f) = &act_r {
                    f(PlayerAction::AbMenu(v * dur, p), w, cx)
                }
            });
        tab.set(tab.get() + 1);
        let time = |t: String, right: bool| {
            div()
                .flex_none()
                .w(px(2.8 * REM))
                .when(right, |d| d.text_right())
                .font_features(tabular())
                .text_size(px(tokens::FS_12))
                .line_height(px(16.))
                .text_color(color(tokens::GM_INK_MUTED))
                .child(t)
        };
        let seek_row = div()
            .flex()
            .items_center()
            .gap(px(tokens::SP_8))
            .w_full()
            .child(time(clock(self.position), true))
            .child(div().flex_1().min_w(px(0.)).child(seek))
            .child(time(clock(dur), false));
        let center = div()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(tokens::SP_4))
            .min_w(px(0.))
            .flex_basis(px(0.))
            .flex_grow(1.5)
            // the controls on top, the progress bar under them (the user, 2026-12-09, QA C1033)
            .child(buttons)
            .child(seek_row);

        // ---- right ----
        // `.pl-side .gm-chip-round`: 2.1rem, squeezed when the zone is narrow, never under 24 px
        let side = |b: gpui::Stateful<gpui::Div>| {
            b.flex_shrink(1.0).min_w(px(tokens::HIT_MIN)).hover(|s| s.bg(color(tokens::GM_CHIP_FILL_HOVER)).text_color(color(tokens::GM_INK)))
        };
        let fav_name: SharedString = if self.fav { "Quitar de favoritas".into() } else { "Marcar como favorita".into() };
        let (fav, m_fav) = button("fav", fav_name, SIDE_BTN, window, cx);
        let fav = pressed(side(fav), self.fav)
            .aria_toggled(if self.fav { gpui::Toggled::True } else { gpui::Toggled::False })
            .on_click(fire(PlayerAction::Fav))
            .child(icon(if self.fav { icons::HEART_FILLED } else { icons::HEART }, ICON, if self.fav { tokens::C_FAV } else { tokens::GM_INK_MUTED }))
            .child(m_fav);
        let (lyrics, m_lyrics) = button("lyrics", "Ver la letra".into(), SIDE_BTN, window, cx);
        let lyrics = pressed(side(lyrics), self.lyrics)
            .aria_toggled(if self.lyrics { gpui::Toggled::True } else { gpui::Toggled::False })
            .on_click(fire(PlayerAction::Lyrics))
            .child(icon(icons::LYRICS, ICON, tokens::GM_INK_MUTED))
            .child(m_lyrics);
        let (queue, m_queue) = button("queue", "Ver la cola".into(), SIDE_BTN, window, cx);
        let queue = side(queue).on_click(fire(PlayerAction::Queue)).child(icon(icons::QUEUE, ICON, tokens::GM_INK_MUTED)).child(m_queue);
        let timer_on = self.timer.is_some();
        let (timer, m_timer) = button("timer", "Temporizador".into(), SIDE_BTN, window, cx);
        let timer = pressed(side(timer), timer_on)
            .aria_toggled(if timer_on { gpui::Toggled::True } else { gpui::Toggled::False })
            .on_click(fire(PlayerAction::Timer))
            .child(icon(icons::TIMER, ICON, if timer_on { tokens::GM_INK } else { tokens::GM_INK_MUTED }))
            .child(m_timer);
        let (mini, m_mini) = button("mini", "Modo mínimo".into(), SIDE_BTN, window, cx);
        let mini = side(mini).on_click(fire(PlayerAction::Mini)).child(icon(icons::MINI, ICON, tokens::GM_INK_MUTED)).child(m_mini);
        let (mute, m_mute) = button("mute", if self.muted { "Quitar el silencio".into() } else { "Silenciar".into() }, SIDE_BTN, window, cx);
        let mute = side(mute)
            .aria_toggled(if self.muted { gpui::Toggled::True } else { gpui::Toggled::False })
            .on_click(fire(PlayerAction::Mute))
            .child(icon(if self.muted { icons::MUTED } else { icons::VOLUME }, ICON, tokens::GM_INK_MUTED))
            .child(m_mute);
        let act = self.on_action.clone();
        let volume = Slider::new(PlayerBar::id(&self.test_id, "volume"), tab.get(), "Volumen", self.volume, 0.0, 1.0)
            .w_full()
            .step(0.05)
            .track(4.0, 12.0)
            .on_change(move |v, w, cx| {
                if let Some(f) = &act {
                    f(PlayerAction::Volume(v), w, cx)
                }
            });
        let right_zone = div()
            .flex()
            .items_center()
            .justify_end()
            .gap(px(tokens::SP_4))
            .min_w(px(0.))
            .flex_basis(px(0.))
            .flex_grow(1.0)
            .when_some(self.timer.clone(), |d, t| {
                d.child(
                    div()
                        .flex_none()
                        .mr(px(tokens::SP_4))
                        .whitespace_nowrap()
                        .text_size(px(tokens::FS_12))
                        .text_color(color(tokens::C_OK))
                        .child(t),
                )
            })
            .child(fav)
            .child(lyrics)
            .child(queue)
            .child(timer)
            .child(mini)
            .child(mute)
            .child(div().flex_none().w(px(104.)).child(volume));

        let body = if self.two_rows {
            div()
                .flex()
                .flex_col()
                .gap(px(tokens::SP_4))
                .px(px(tokens::SP_12))
                .py(px(tokens::SP_6))
                .child(div().flex().items_center().gap(px(tokens::SP_16)).child(left).child(right_zone.flex_grow(0.0).flex_basis(gpui::Length::Auto)))
                .child(center.w_full())
        } else {
            div().flex().items_center().gap(px(tokens::SP_16)).px(px(tokens::SP_12)).py(px(tokens::SP_6)).child(left).child(center).child(right_zone)
        };
        Surface::new(self.test_id.clone()).material(Material::Lite).radius(22.0).padding(0.0).child(body)
    }
}

/// The small mark in a button's corner (`.pl-mode`, `.pl-one`): 10 px bold, in the button's green.
fn corner_mark(text: &'static str, right: f32, top: f32) -> impl IntoElement {
    div()
        .absolute()
        .right(px(right))
        .top(px(top))
        .text_size(px(tokens::FS_10))
        .line_height(px(13.))
        .font_weight(FontWeight::BOLD)
        .text_color(color(tokens::C_OK))
        .child(text)
}
