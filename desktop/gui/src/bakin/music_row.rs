//! A song in the music list (`rowFor`, `.lib-row` in `app.css`): the tick (on hover, or while
//! selecting) and the ♥ (filled when a favourite, an outline on hover), the cover and the title
//! (the file's name under it only when there's a title but no artist, C111), artist, album,
//! «Agregada», duration and format («Baja calidad» in amber, lossless in green). The song that
//! plays has its title in green; a selected row has the stronger fill. «Vista compacta»: one line,
//! a smaller cover.
//!
//! The row is a button (Enter plays it, like a click); the tick and the ♥ are mouse shortcuts
//! inside it (the row's menu and the selection bar have them for the keyboard), like the web's
//! `aria-hidden` ones. A right click asks the owner for the row's menu, at the pointer.

use std::rc::Rc;

use gpui::{
    div, point, prelude::*, px, App, BoxShadow, ClickEvent, FontWeight, IntoElement, MouseButton, MouseDownEvent,
    Pixels, Point, RenderOnce, SharedString, Window,
};

use crate::components::{Check, CheckState};
use super::sample::Song;
use super::{clock, icon, icons, tabular, REM};
use crate::components::{focus_handle, ui_font, ui_font_weight};
use crate::registry::{self, Meta, Role};
use crate::{color, images, tokens};

/// `--lead: 2.8rem`: the tick and the ♥.
pub const LEAD_W: f32 = 2.8 * REM;
/// `minmax(0, 2.2fr) minmax(0, 1.3fr) minmax(0, 1.3fr)`: title, artist, album.
pub const TITLE_FR: f32 = 2.2;
pub const ARTIST_FR: f32 = 1.3;
pub const ALBUM_FR: f32 = 1.3;
/// `6.8rem 5.2rem 7.5rem`: Agregada, Duración, Formato.
pub const ADDED_W: f32 = 6.8 * REM;
pub const DURATION_W: f32 = 5.2 * REM;
pub const FORMAT_W: f32 = 7.5 * REM;
/// `.c-cover`: 2.2rem (1.6rem compact).
pub const COVER: f32 = 2.2 * REM;
pub const COVER_COMPACT: f32 = 1.6 * REM;
/// The cell gap and the row's padding (`gap: --sp-10; padding: --sp-4 --sp-8`).
pub const GAP: f32 = tokens::SP_10;
/// Line heights of 13 and 12 px Segoe UI at `line-height: normal` (as Chromium lays them out).
pub const LINE_13: f32 = 17.0;
pub const LINE_12: f32 = 16.0;

/// Which columns show (the web hides Álbum ≤ 1100 px or with the lyrics open, Agregada ≤ 960,
/// and keeps title and duration ≤ 640).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Columns {
    pub artist: bool,
    pub album: bool,
    pub added: bool,
    pub format: bool,
}

impl Default for Columns {
    fn default() -> Self {
        Self { artist: true, album: true, added: true, format: true }
    }
}

impl Columns {
    /// The columns for a list this wide (logical px of the window, the web's breakpoints).
    pub fn for_width(window_w: f32, lyrics_open: bool) -> Self {
        if window_w <= 640.0 {
            return Self { artist: false, album: false, added: false, format: false };
        }
        Self { artist: true, album: window_w > 1100.0 && !lyrics_open, added: window_w > 960.0 && !lyrics_open, format: true }
    }

    /// The columns for a list list_w px wide (the card's room, the sidebar and the lyrics out):
    /// the web's breakpoints went by the window, and with the sidebar open at 980 px the title
    /// kept ~100 px while «Agregada» and «Formato» kept theirs (C926). Below 640 px of window,
    /// title and duration only, as the web.
    pub fn for_list(window_w: f32, list_w: f32, lyrics_open: bool) -> Self {
        if window_w <= 640.0 {
            return Self { artist: false, album: false, added: false, format: false };
        }
        Self { artist: true, album: list_w > 900.0 && !lyrics_open, added: list_w > 760.0 && !lyrics_open, format: list_w > 520.0 }
    }
}

/// The grid of a row (shared with the header so the columns line up): the cells in order.
pub(crate) fn grid(cols: Columns, lead: impl IntoElement, title: impl IntoElement, cells: Cells) -> gpui::Div {
    let fr = |n: f32| div().flex_basis(px(0.)).flex_grow(n).flex_shrink(1.0).min_w(px(0.)).overflow_hidden();
    let fixed = |w: f32| div().flex_none().w(px(w)).min_w(px(0.)).overflow_hidden();
    // without Álbum (≤ 1100 px, or the lyrics open) the web's grid is `2fr 1.2fr 6.4rem 4.6rem`
    // (B13: the columns sat 10–17 px off at 980)
    let narrow = !cols.album;
    let mut row = div()
        .flex()
        .items_center()
        .gap(px(GAP))
        .child(div().flex_none().w(px(LEAD_W)).child(lead))
        .child(fr(if narrow { 2.0 } else { TITLE_FR }).child(title));
    if cols.artist {
        row = row.child(fr(if narrow { 1.2 } else { ARTIST_FR }).child(cells.artist));
    }
    if cols.album {
        row = row.child(fr(ALBUM_FR).child(cells.album));
    }
    if cols.added {
        row = row.child(fixed(if narrow { 6.4 * REM } else { ADDED_W }).child(cells.added));
    }
    // ≤ 640 px the duration takes 3.4rem
    let duration = if !(cols.format || cols.artist) {
        3.4 * REM
    } else if narrow {
        4.6 * REM
    } else {
        DURATION_W
    };
    row = row.child(fixed(duration).child(cells.duration));
    if cols.format {
        row = row.child(fixed(FORMAT_W).child(cells.format));
    }
    row
}

pub(crate) struct Cells {
    pub artist: gpui::AnyElement,
    pub album: gpui::AnyElement,
    pub added: gpui::AnyElement,
    pub duration: gpui::AnyElement,
    pub format: gpui::AnyElement,
}

type OnClick = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;
type OnPoint = Rc<dyn Fn(Point<Pixels>, &mut Window, &mut App)>;
type OnBool = Rc<dyn Fn(bool, &mut Window, &mut App)>;
type OnUnit = Rc<dyn Fn(&mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct MusicRow {
    test_id: SharedString,
    tab_index: isize,
    song: Song,
    playing: bool,
    selected: bool,
    selecting: bool,
    compact: bool,
    hovered: bool,
    columns: Columns,
    on_click: Option<OnClick>,
    on_tick: Option<OnClick>,
    on_fav: Option<OnBool>,
    on_menu: Option<OnPoint>,
    on_upgrade: Option<OnUnit>,
}

impl MusicRow {
    pub fn new(test_id: impl Into<SharedString>, tab_index: isize, song: Song) -> Self {
        Self {
            test_id: test_id.into(),
            tab_index,
            song,
            playing: false,
            selected: false,
            selecting: false,
            compact: false,
            hovered: false,
            columns: Columns::default(),
            on_click: None,
            on_tick: None,
            on_fav: None,
            on_menu: None,
            on_upgrade: None,
        }
    }
    pub fn playing(mut self, on: bool) -> Self {
        self.playing = on;
        self
    }
    /// Ticked (only drawn while selecting).
    pub fn selected(mut self, on: bool) -> Self {
        self.selected = on;
        self
    }
    /// The list is selecting: every tick shows.
    pub fn selecting(mut self, on: bool) -> Self {
        self.selecting = on;
        self
    }
    pub fn compact(mut self, on: bool) -> Self {
        self.compact = on;
        self
    }
    /// Draw it as if the pointer were over it (the gallery and the comparison with the web).
    pub fn hovered(mut self, on: bool) -> Self {
        self.hovered = on;
        self
    }
    pub fn columns(mut self, c: Columns) -> Self {
        self.columns = c;
        self
    }
    /// A click (or Enter/Space) on the row: the owner plays it, or selects with Ctrl/Shift.
    pub fn on_click(mut self, f: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(f));
        self
    }
    /// A click on the tick: select instead of playing.
    pub fn on_tick(mut self, f: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_tick = Some(Rc::new(f));
        self
    }
    /// The ♥, with the new value.
    pub fn on_fav(mut self, f: impl Fn(bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_fav = Some(Rc::new(f));
        self
    }
    /// A right click: the row's menu, where the pointer is.
    pub fn on_menu(mut self, f: impl Fn(Point<Pixels>, &mut Window, &mut App) + 'static) -> Self {
        self.on_menu = Some(Rc::new(f));
        self
    }
    /// A click on a low-quality mark of a song from YouTube: «bajarla de nuevo en mejor calidad».
    pub fn on_upgrade(mut self, f: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_upgrade = Some(Rc::new(f));
        self
    }

    /// The row's height in this mode (the list's fixed item height).
    pub fn height(compact: bool) -> f32 {
        if compact {
            COVER_COMPACT.max(tokens::HIT_MIN) + 2.0 * tokens::SP_2
        } else {
            COVER + 2.0 * tokens::SP_4
        }
    }
}

/// glass-midas' inset ring for a focused row (`outline: 2px solid --c-ink-soft; offset -2px`).
pub(crate) fn inset_ring(c: u32) -> Vec<BoxShadow> {
    vec![BoxShadow { color: color(c), offset: point(px(0.), px(0.)), blur_radius: px(0.), spread_radius: px(2.), inset: true }]
}

/// The web's `name.replace(/\.[^.]+$/, '')`: the last «.ext» off (a name with no dot stays).
pub fn name_without_ext(name: &str) -> &str {
    match name.rfind('.') {
        Some(i) if i + 1 < name.len() => &name[..i],
        _ => name,
    }
}

fn text_cell(text: SharedString, size: f32, ink: u32) -> gpui::AnyElement {
    div()
        .w_full()
        .min_w(px(0.))
        .overflow_hidden()
        .whitespace_nowrap()
        .text_ellipsis()
        .text_size(px(size))
        .line_height(px(if size <= 12.0 { LINE_12 } else { LINE_13 }))
        .text_color(color(ink))
        .child(text)
        .into_any_element()
}

impl RenderOnce for MusicRow {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let focus = focus_handle(&self.test_id, self.tab_index, window, cx);
        let s = &self.song;
        let group: SharedString = format!("{}#g", self.test_id).into();
        let show_marks = self.hovered || self.selecting;

        // ---- lead: tick + ♥ ----
        let tick_id: SharedString = format!("{}-tick", self.test_id).into();
        let state = if self.selected { CheckState::On } else { CheckState::Off };
        let mut tick = div()
            .id(tick_id.clone())
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(tokens::HIT_MIN))
            .cursor_pointer()
            .opacity(if show_marks { 1.0 } else { 0.0 })
            .group_hover(group.clone(), |st| st.opacity(1.0))
            .child(Check::new(SharedString::from(format!("{tick_id}-mark")), -1, "Seleccionar", state).mark());
        if let Some(f) = self.on_tick.clone() {
            tick = tick.on_click(move |e, w, cx| {
                cx.stop_propagation();
                f(e, w, cx)
            });
        }
        let tick = tick.child(registry::overlay(Meta::new(tick_id, Role::Region).label("Seleccionar")));

        let heart_id: SharedString = format!("{}-fav", self.test_id).into();
        let fav = s.fav;
        // ♥ is text in the web (`.row-fav`, 14 px): filled pink when on, an outline (text stroke)
        // that shows on hover when off; GPUI has no text stroke, so the outline is the SVG heart.
        let glyph = if fav {
            div().text_size(px(tokens::FS_14)).line_height(px(19.)).text_color(color(tokens::C_FAV)).child("♥").into_any_element()
        } else {
            icon(icons::HEART, 11.0, tokens::C_INK_DIM).into_any_element()
        };
        let mut heart = div()
            .id(heart_id.clone())
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            // the glyph is 1.1rem wide in the web; the click area is 24 px (C105), pulled 3.2 px
            // back so the ♥ lands where the web draws it
            .w(px(tokens::HIT_MIN))
            .h(px(tokens::HIT_MIN))
            .ml(px(-3.2))
            .rounded(px(tokens::R_8))
            .cursor_pointer()
            .hover(|st| st.bg(color(tokens::C_FILL_3)))
            .when(!fav, |d| d.opacity(if self.hovered { 1.0 } else { 0.0 }).group_hover(group.clone(), |st| st.opacity(1.0)))
            .child(glyph);
        if let Some(f) = self.on_fav.clone() {
            heart = heart.on_click(move |_, w, cx| {
                cx.stop_propagation();
                f(!fav, w, cx)
            });
        }
        let heart = heart.child(registry::overlay(
            Meta::new(heart_id, Role::Region).label(if fav { "Quitar de favoritas" } else { "Agregar a favoritas" }),
        ));
        let lead = div().flex().items_center().gap(px(tokens::SP_6)).child(tick).child(heart);

        // ---- title: cover + title (+ file name) ----
        let side = if self.compact { COVER_COMPACT } else { COVER };
        let cover = div()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(side))
            .rounded(px(tokens::R_8))
            .overflow_hidden()
            .bg(color(tokens::C_FILL_2))
            .child(match &s.cover {
                // the file has no picture after all: the note, never an empty square
                Some(key) => images::thumb(key, side, side, window, cx)
                    .rounded(px(tokens::R_8))
                    .with_fallback(move || div().size(px(side)).flex().items_center().justify_center().child(icon(icons::AUDIO, 1.1 * REM, tokens::GM_INK_MUTED)).into_any_element())
                    .into_any_element(),
                None => icon(icons::AUDIO, 1.1 * REM, tokens::GM_INK_MUTED).into_any_element(),
            });
        // no title: the file's name without its extension (`it.name.replace(/\.[^.]+$/, '')`, B13)
        let title_text: SharedString = if s.title.is_empty() { name_without_ext(&s.file).into() } else { s.title.clone() };
        let mut text = div().flex().flex_col().min_w(px(0.)).flex_1().child(
            div()
                .min_w(px(0.))
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .font(ui_font_weight(FontWeight::SEMIBOLD))
                .text_size(px(tokens::FS_13))
                .line_height(px(LINE_13))
                .text_color(color(if self.playing { tokens::C_OK } else { tokens::GM_INK }))
                .child(title_text.clone()),
        );
        if !self.compact && !s.title.is_empty() && s.artist.is_empty() {
            text = text.child(text_cell(s.file.clone(), tokens::FS_12, tokens::GM_INK_MUTED));
        }
        // compact: a smaller cover in the same 2.2rem column (the title doesn't move)
        let cover = div().flex().flex_none().w(px(COVER)).child(cover);
        let title = div().flex().items_center().gap(px(GAP)).min_w(px(0.)).child(cover).child(text);

        // ---- the other cells ----
        let fmt_ink = if s.low_quality {
            tokens::C_WARN
        } else if s.lossless {
            tokens::C_OK
        } else {
            tokens::GM_INK_MUTED
        };
        let mut format = div()
            .id(SharedString::from(format!("{}-format", self.test_id)))
            .pl(px(tokens::SP_10))
            .font_features(tabular())
            .child(text_cell(s.format.clone(), tokens::FS_12, fmt_ink));
        if s.low_quality {
            if let Some(f) = self.on_upgrade.clone() {
                format = format.cursor_pointer().on_click(move |_, w, cx| {
                    cx.stop_propagation();
                    f(w, cx)
                });
            }
        }
        let cells = Cells {
            artist: text_cell(s.artist.clone(), tokens::FS_13, tokens::GM_INK_MUTED),
            album: text_cell(s.album.clone(), tokens::FS_13, tokens::GM_INK_MUTED),
            added: text_cell(s.added.clone(), tokens::FS_12, tokens::GM_INK_MUTED),
            duration: div()
                .w_full()
                .text_right()
                .font_features(tabular())
                .text_size(px(tokens::FS_13))
                .line_height(px(LINE_13))
                .text_color(color(tokens::GM_INK_MUTED))
                .child(clock(s.duration))
                .into_any_element(),
            format: format.into_any_element(),
        };

        let pad_y = if self.compact { tokens::SP_2 } else { tokens::SP_4 };
        let bg = if self.selecting && self.selected {
            Some(tokens::C_FILL_3)
        } else if self.hovered {
            Some(tokens::C_FILL_2)
        } else {
            None
        };
        let selected_bg = self.selecting && self.selected;
        let mut row = div()
            .id(self.test_id.clone())
            .accessibility_id(self.test_id.clone())
            .role(gpui::Role::Button)
            .aria_label(title_text.clone())
            .aria_selected(selected_bg)
            .track_focus(&focus)
            .group(group)
            .relative()
            .w_full()
            .px(px(tokens::SP_8))
            .py(px(pad_y))
            .rounded(px(tokens::R_12))
            .font(ui_font())
            .text_size(px(tokens::FS_13))
            .text_color(color(tokens::GM_INK))
            .cursor_pointer()
            .when_some(bg, |d, b| d.bg(color(b)))
            .when(!selected_bg, |d| d.hover(|st| st.bg(color(tokens::C_FILL_2))))
            .focus_visible(|st| st.shadow(inset_ring(tokens::C_INK_SOFT)))
            .child(grid(self.columns, lead, title, cells));
        if let Some(f) = self.on_click.clone() {
            row = row.on_click(move |e, w, cx| f(e, w, cx));
        }
        if let Some(f) = self.on_menu.clone() {
            row = row.on_mouse_down(MouseButton::Right, move |e: &MouseDownEvent, w, cx| {
                cx.stop_propagation();
                f(e.position, w, cx)
            });
        }
        row.child(registry::overlay(Meta::new(self.test_id, Role::Button).tab(self.tab_index, &focus).label(title_text)))
    }
}

#[cfg(test)]
mod tests {
    use super::name_without_ext;

    #[test]
    fn a_title_from_the_file_has_no_extension() {
        // the web's `name.replace(/\.[^.]+$/, '')` (B13, C630)
        assert_eq!(name_without_ext("Clara Ríos - Lluvia lejana.wav"), "Clara Ríos - Lluvia lejana");
        assert_eq!(name_without_ext("a.b.mp3"), "a.b");
        assert_eq!(name_without_ext("sin extensión"), "sin extensión");
        assert_eq!(name_without_ext("termina en punto."), "termina en punto.");
    }

    // QA C926: at 980 px with the sidebar the title had ~100 px; the columns go by the list's room
    #[test]
    fn the_columns_follow_the_lists_own_width() {
        use super::Columns;
        let at = |vw: f32, list: f32| {
            let c = Columns::for_list(vw, list, false);
            (c.album, c.added, c.format)
        };
        assert_eq!(at(1920.0, 1594.0), (true, true, true));
        assert_eq!(at(1280.0, 954.0), (true, true, true), "1280 with the sidebar: as before");
        assert_eq!(at(980.0, 654.0), (false, false, true), "980 with the sidebar: the title gets the room");
        assert_eq!(at(900.0, 848.0), (false, true, true), "900, no sidebar");
        assert_eq!(at(720.0, 500.0), (false, false, false));
        assert!(!Columns::for_list(640.0, 600.0, false).artist);
        assert_eq!(Columns::for_list(1920.0, 1300.0, true).album, false, "the lyrics open");
    }
}
