//! A photo in Imágenes (`tileFor`, `.gm-media-tile.lib-tile`, 16:9 since 2026-11-07): the
//! picture, its size in the bottom corner, ♥ on top when it's a favourite, «Fondo N» on the other
//! top corner when a monitor shows it; on hover (or while selecting) the tick takes that corner.
//! Selected: the ring and the picture a little smaller. A photo downloaded below the listed
//! maximum has an amber ring. A right click asks for the photo's menu at the pointer.

use std::rc::Rc;

use gpui::{
    div, prelude::*, px, App, ClickEvent, FontWeight, IntoElement, MouseButton, MouseDownEvent,
    Pixels, Point, RenderOnce, SharedString, Window,
};

use super::music_row::inset_ring;
use crate::components::{Check, CheckState};
use super::tabular;
use crate::components::{focus_handle, focus_ring, ui_font, ui_font_weight};
use crate::registry::{self, Meta, Role};
use crate::{color, images, tokens};

/// `--gm-media-pill`: what a corner label sits on so it reads over any picture.
pub const PILL: u32 = 0x0a0a128c;

type OnClick = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;
type OnPoint = Rc<dyn Fn(Point<Pixels>, &mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct PhotoTile {
    test_id: SharedString,
    tab_index: isize,
    picture: SharedString,
    name: SharedString,
    width: f32,
    size_label: SharedString,
    fav: bool,
    /// The monitors that show it now (sorted): «Fondo 1», «Fondo 1 y 2».
    wallpaper: Vec<u32>,
    below_max: bool,
    selecting: bool,
    selected: bool,
    hovered: bool,
    on_click: Option<OnClick>,
    on_tick: Option<OnClick>,
    on_menu: Option<OnPoint>,
}

impl PhotoTile {
    /// `picture` is the thumbnail's key; `width` the tile's (the height is 9/16 of it).
    pub fn new(
        test_id: impl Into<SharedString>,
        tab_index: isize,
        picture: impl Into<SharedString>,
        name: impl Into<SharedString>,
        width: f32,
    ) -> Self {
        Self {
            test_id: test_id.into(),
            tab_index,
            picture: picture.into(),
            name: name.into(),
            width,
            size_label: SharedString::default(),
            fav: false,
            wallpaper: Vec::new(),
            below_max: false,
            selecting: false,
            selected: false,
            hovered: false,
            on_click: None,
            on_tick: None,
            on_menu: None,
        }
    }
    /// «3840×2160» (or the extension when the size isn't known).
    pub fn size_label(mut self, s: impl Into<SharedString>) -> Self {
        self.size_label = s.into();
        self
    }
    pub fn fav(mut self, on: bool) -> Self {
        self.fav = on;
        self
    }
    pub fn wallpaper(mut self, mut monitors: Vec<u32>) -> Self {
        monitors.sort_unstable();
        self.wallpaper = monitors;
        self
    }
    /// Downloaded below the listed maximum (`quality == fallback_below_listed_max`).
    pub fn below_max(mut self, on: bool) -> Self {
        self.below_max = on;
        self
    }
    pub fn selecting(mut self, on: bool) -> Self {
        self.selecting = on;
        self
    }
    pub fn selected(mut self, on: bool) -> Self {
        self.selected = on;
        self
    }
    pub fn hovered(mut self, on: bool) -> Self {
        self.hovered = on;
        self
    }
    pub fn on_click(mut self, f: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(f));
        self
    }
    pub fn on_tick(mut self, f: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_tick = Some(Rc::new(f));
        self
    }
    pub fn on_menu(mut self, f: impl Fn(Point<Pixels>, &mut Window, &mut App) + 'static) -> Self {
        self.on_menu = Some(Rc::new(f));
        self
    }

    /// «Fondo 1», «Fondo 1 y 2».
    pub fn wallpaper_label(monitors: &[u32]) -> Option<SharedString> {
        if monitors.is_empty() {
            return None;
        }
        let ns: Vec<String> = monitors.iter().map(|n| n.to_string()).collect();
        Some(format!("Fondo {}", ns.join(" y ")).into())
    }
}

/// A corner label on the frosted pill (`.gm-badge` in a media tile): the tone's dot and the text.
fn badge(text: SharedString, size: f32) -> gpui::Div {
    div()
        .flex()
        .items_center()
        .gap(px(size * 0.45))
        .px(px(size * 0.65))
        .py(px(size * 0.2))
        .rounded(px(tokens::R_PILL))
        .bg(color(PILL))
        .text_color(color(tokens::C_WHITE))
        .font(ui_font_weight(FontWeight::SEMIBOLD))
        .font_features(tabular())
        .text_size(px(size))
        .line_height(px(size * 1.5))
        .whitespace_nowrap()
        .child(div().flex_none().size(px(size * 0.45)).rounded(px(tokens::R_PILL)).bg(color(tokens::GM_INK_MUTED)))
        .child(text)
}

impl RenderOnce for PhotoTile {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let focus = focus_handle(&self.test_id, self.tab_index, window, cx);
        let (w, h) = (self.width, (self.width * 9.0 / 16.0).round());
        let group: SharedString = format!("{}#g", self.test_id).into();
        let ticked = self.selecting && self.selected;
        let show_tick = self.hovered || self.selecting;

        // the picture: full, or 92 % with its own radius while selected
        let pic = if ticked {
            let (iw, ih) = ((w * 0.92).round(), (h * 0.92).round());
            div()
                .absolute()
                .left(px(((w - iw) / 2.0).round()))
                .top(px(((h - ih) / 2.0).round()))
                .rounded(px(tokens::R_12))
                .overflow_hidden()
                .child(images::thumb(&self.picture, iw, ih, window, cx).rounded(px(tokens::R_12)))
        } else {
            div().absolute().top_0().left_0().child(images::thumb(&self.picture, w, h, window, cx).rounded(px(tokens::GM_RADIUS_MD)))
        };
        let ring = if ticked {
            Some(tokens::C_INK_STRONG)
        } else if self.below_max {
            Some(tokens::GM_STATUS_WARNING)
        } else {
            None
        };

        let tick_id: SharedString = format!("{}-tick", self.test_id).into();
        let mut tick = div()
            .id(tick_id.clone())
            .absolute()
            .top(px(tokens::SP_8 - 2.0))
            .right(px(tokens::SP_8 - 2.0))
            .flex()
            .items_center()
            .justify_center()
            .size(px(tokens::HIT_MIN))
            .cursor_pointer()
            .opacity(if show_tick { 1.0 } else { 0.0 })
            .group_hover(group.clone(), |s| s.opacity(1.0))
            .child(Check::new(SharedString::from(format!("{}-mark", self.test_id)), -1, "Seleccionar", if self.selected { CheckState::On } else { CheckState::Off }).mark());
        if let Some(f) = self.on_tick.clone() {
            tick = tick.on_click(move |e, w, cx| {
                cx.stop_propagation();
                f(e, w, cx)
            });
        }
        let tick = tick.child(registry::overlay(Meta::new(tick_id, Role::Region).label("Seleccionar")));

        let mut tile = div()
            .id(self.test_id.clone())
            .accessibility_id(self.test_id.clone())
            .role(gpui::Role::Button)
            .aria_label(self.name.clone())
            .aria_selected(ticked)
            .track_focus(&focus)
            .group(group.clone())
            .relative()
            .flex_none()
            .w(px(w))
            .h(px(h))
            .rounded(px(tokens::GM_RADIUS_MD))
            .overflow_hidden()
            .bg(color(tokens::GM_CHIP_FILL))
            .font(ui_font())
            .cursor_pointer()
            .focus_visible(|s| s.shadow(focus_ring()))
            .child(pic)
            .when_some(ring, |d, c| {
                d.child(div().absolute().top_0().left_0().size_full().rounded(px(tokens::GM_RADIUS_MD)).shadow(inset_ring(c)))
            })
            // its size, bottom-start
            .when(!self.size_label.is_empty(), |d| {
                d.child(badge(self.size_label.clone(), tokens::FS_12).absolute().left(px(tokens::SP_8)).bottom(px(tokens::SP_8)))
            })
            // ♥, top-start (`.fav-mark`: 2/8 px, 13 px, pink)
            .when(self.fav, |d| {
                d.child(
                    div()
                        .absolute()
                        .left(px(tokens::SP_8))
                        .top(px(tokens::SP_8))
                        .px(px(tokens::SP_8))
                        .py(px(tokens::SP_2))
                        .rounded(px(tokens::R_PILL))
                        .bg(color(PILL))
                        .text_size(px(tokens::FS_13))
                        .line_height(px(17.))
                        .text_color(color(tokens::C_FAV))
                        .child("♥"),
                )
            });
        // «Fondo N», top-end: hidden on hover and while selecting (the tick goes there)
        if let Some(label) = PhotoTile::wallpaper_label(&self.wallpaper) {
            let b = badge(label, tokens::FS_11).absolute().right(px(tokens::SP_8)).top(px(tokens::SP_8));
            if !show_tick {
                tile = tile.child(b.group_hover(group, |s| s.opacity(0.0)));
            }
        }
        if let Some(f) = self.on_click.clone() {
            tile = tile.on_click(move |e, w, cx| f(e, w, cx));
        }
        if let Some(f) = self.on_menu.clone() {
            tile = tile.on_mouse_down(MouseButton::Right, move |e: &MouseDownEvent, w, cx| {
                cx.stop_propagation();
                f(e.position, w, cx)
            });
        }
        tile.child(tick).child(registry::overlay(Meta::new(self.test_id, Role::Button).tab(self.tab_index, &focus).label(self.name)))
    }
}
