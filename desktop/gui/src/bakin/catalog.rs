//! «Descargar › Buscar música» (`drawCatalog`): a song row (`.cat-song`, a `<label>`: a click
//! anywhere ticks it; the kit's Check, 2.6rem cover, title and «artista · álbum», badges, the
//! length; dimmed when you have it; the tick disabled when it can't be downloaded) and an
//! album / artist / playlist tile (`.cat-tile`: the square picture, round for an artist, the name
//! and a line under it).

use std::rc::Rc;

use gpui::{div, prelude::*, px, App, ClickEvent, FontWeight, IntoElement, RenderOnce, SharedString, Window};

use super::cover::Cover;
use super::{tabular, REM};
use crate::components::{focus_handle, kit, Badge, Check, CheckState, Tone};
use crate::registry::{self, Meta, Role};
use crate::{color, tokens};

type OnTick = Rc<dyn Fn(bool, &mut Window, &mut App)>;
type OnOpen = Rc<dyn Fn(&mut Window, &mut App)>;

/// `.cat-song img`: 2.6rem.
pub const COVER: f32 = 2.6 * REM;

#[derive(IntoElement)]
pub struct CatalogSong {
    test_id: SharedString,
    tab_index: isize,
    title: SharedString,
    line: SharedString,
    duration: SharedString,
    picture: Option<SharedString>,
    ticked: bool,
    have: bool,
    explicit: bool,
    available: bool,
    on_tick: Option<OnTick>,
}

impl CatalogSong {
    pub fn new(test_id: impl Into<SharedString>, tab_index: isize, title: impl Into<SharedString>, line: impl Into<SharedString>, duration: impl Into<SharedString>) -> Self {
        Self {
            test_id: test_id.into(),
            tab_index,
            title: title.into(),
            line: line.into(),
            duration: duration.into(),
            picture: None,
            ticked: false,
            have: false,
            explicit: false,
            available: true,
            on_tick: None,
        }
    }
    pub fn picture(mut self, key: Option<SharedString>) -> Self {
        self.picture = key;
        self
    }
    pub fn ticked(mut self, on: bool) -> Self {
        self.ticked = on;
        self
    }
    /// «ya la tienes»: the badge, and the row at 0.6.
    pub fn have(mut self, on: bool) -> Self {
        self.have = on;
        self
    }
    pub fn explicit(mut self, on: bool) -> Self {
        self.explicit = on;
        self
    }
    /// Can be downloaded (otherwise the tick is disabled).
    pub fn available(mut self, on: bool) -> Self {
        self.available = on;
        self
    }
    pub fn on_tick(mut self, f: impl Fn(bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_tick = Some(Rc::new(f));
        self
    }
    pub fn check_id(test_id: &str) -> SharedString {
        format!("{test_id}-check").into()
    }
}

impl RenderOnce for CatalogSong {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let id = self.test_id.clone();
        let state = if self.ticked { CheckState::On } else { CheckState::Off };
        let mut check = Check::new(CatalogSong::check_id(&id), self.tab_index, format!("Elegir «{}»", self.title), state).disabled(!self.available);
        if let Some(f) = self.on_tick.clone() {
            check = check.on_change(move |s, w, cx| f(s == CheckState::On, w, cx));
        }
        let text = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w(px(0.))
            .child(div().text_size(px(tokens::FS_14)).font_weight(FontWeight::SEMIBOLD).line_height(px(19.)).overflow_hidden().whitespace_nowrap().text_ellipsis().child(self.title.clone()))
            .child(div().text_size(px(tokens::FS_12)).line_height(px(16.)).text_color(color(tokens::GM_INK_MUTED)).overflow_hidden().whitespace_nowrap().text_ellipsis().child(self.line.clone()));
        let badges = div()
            .flex()
            .gap(px(tokens::SP_4))
            .when(self.have, |d| d.child(Badge::new(format!("{id}-have"), bakin_core::i18n::tr("ya la tienes").to_string()).tone(Tone::Success)))
            .when(self.explicit, |d| d.child(Badge::new(format!("{id}-e"), "E")));
        let mut row = div()
            .id(id.clone())
            .relative()
            .flex()
            .items_center()
            .gap(px(tokens::SP_12))
            .px(px(tokens::SP_8))
            .py(px(tokens::SP_6))
            .rounded(px(tokens::R_12))
            .text_color(color(tokens::GM_INK))
            .when(self.have, |d| d.opacity(0.6))
            .child(check)
            .child(Cover::new(format!("{id}-cover"), self.picture.clone(), COVER).icon(None))
            .child(text)
            .child(badges)
            .child(div().text_size(px(tokens::FS_13)).font_features(tabular()).text_color(color(tokens::GM_INK_MUTED)).child(self.duration.clone()));
        // the row is the check's <label>: a click anywhere ticks it
        if self.available {
            row = row.cursor_pointer().hover(|s| s.bg(color(tokens::C_FILL_2)));
            if let Some(f) = self.on_tick.clone() {
                let on = self.ticked;
                row = row.on_click(move |e: &ClickEvent, w, cx| {
                    if !e.is_keyboard() {
                        f(!on, w, cx)
                    }
                });
            }
        }
        row.child(registry::overlay(Meta::new(id, Role::Region).label(self.title)))
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TileKind {
    Album,
    Artist,
    Playlist,
}

#[derive(IntoElement)]
pub struct CatalogTile {
    test_id: SharedString,
    tab_index: isize,
    kind: TileKind,
    name: SharedString,
    line: SharedString,
    picture: Option<SharedString>,
    width: f32,
    on_open: Option<OnOpen>,
}

impl CatalogTile {
    pub fn new(test_id: impl Into<SharedString>, tab_index: isize, kind: TileKind, name: impl Into<SharedString>, line: impl Into<SharedString>, width: f32) -> Self {
        Self { test_id: test_id.into(), tab_index, kind, name: name.into(), line: line.into(), picture: None, width, on_open: None }
    }
    pub fn picture(mut self, key: Option<SharedString>) -> Self {
        self.picture = key;
        self
    }
    pub fn on_open(mut self, f: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_open = Some(Rc::new(f));
        self
    }
}

impl RenderOnce for CatalogTile {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let focus = focus_handle(&self.test_id, self.tab_index, window, cx);
        let ring = kit::focus_visible(&focus, window);
        let art = self.width - 2.0 * tokens::SP_8;
        let mut el = div()
            .id(self.test_id.clone())
            .accessibility_id(self.test_id.clone())
            .role(gpui::Role::Button)
            .aria_label(self.name.clone())
            .track_focus(&focus)
            .relative()
            .flex()
            .flex_col()
            .gap(px(tokens::SP_6))
            .w(px(self.width))
            .p(px(tokens::SP_8))
            .rounded(px(tokens::R_16))
            .bg(color(tokens::C_FILL_1))
            .hover(|s| s.bg(color(tokens::C_FILL_2)))
            .text_color(color(tokens::GM_INK))
            .child(Cover::new(format!("{}-art", self.test_id), self.picture.clone(), art).radius(tokens::R_12).round(self.kind == TileKind::Artist).icon(None))
            .child(div().text_size(px(tokens::FS_14)).font_weight(FontWeight::SEMIBOLD).line_height(px(19.)).overflow_hidden().whitespace_nowrap().text_ellipsis().child(self.name.clone()))
            .child(div().text_size(px(tokens::FS_12)).line_height(px(16.)).text_color(color(tokens::GM_INK_MUTED)).overflow_hidden().whitespace_nowrap().text_ellipsis().child(self.line.clone()))
            .when(ring, |d| d.child(kit::focus_ring_el(tokens::R_16)));
        if let Some(f) = self.on_open {
            el = el.on_click(move |_, w, cx| f(w, cx));
        }
        el.child(registry::overlay(Meta::new(self.test_id, Role::Button).tab(self.tab_index, &focus).label(self.name)))
    }
}
