//! Wallhaven's results in justified rows (`.wh-grid`, the user's request of 2026-11-07: each
//! wallpaper in its own shape, packed into rows): every tile 7rem tall and `ratio × 7rem` wide at
//! least (the ratio clamped to 0.5–2.4, 1.6 when unknown), each full row stretched to the width in
//! proportion to the ratios, the last row left as it is (CSS flex-wrap with a `flex: 999` spacer
//! after it: [`justify`] does the same sums). A click picks or unpicks a tile (3 px green outline
//! and a ✓), «⤢» (or a double click) shows it big. One you already have says in which sizes («Ya la
//! tienes: Original, 1920×1080») and can still be picked: another size, or the same one replaced
//! after asking (docs/research/2026-11-11-fondos-descargas.md, rule 2).

use std::rc::Rc;

use gpui::{div, prelude::*, px, App, ClickEvent, FontWeight, IntoElement, RenderOnce, SharedString, Window};

use crate::components::{focus_handle, kit};
use crate::registry::{self, Meta, Role};
use crate::{color, images, tokens};

/// `.wh-tile { height: 7rem }` and the grid's gap.
pub const ROW_H: f32 = 112.0;
pub const GAP: f32 = 8.0;

/// One tile's place: (index, x, y, width).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    pub index: usize,
    pub x: f32,
    pub y: f32,
    pub w: f32,
}

/// The ratio a tile uses (`--r`).
pub fn ratio(w: Option<u32>, h: Option<u32>) -> f32 {
    match (w, h) {
        (Some(w), Some(h)) if h > 0 => (w as f32 / h as f32).clamp(0.5, 2.4),
        _ => 1.6,
    }
}

/// Flexbox's packing of the tiles (`flex: r 1 r×H`, gap 8, a `flex: 999 1 0` spacer last) in
/// `width`: full rows stretch to the width, the last one keeps its natural widths.
pub fn justify(ratios: &[f32], width: f32) -> Vec<Place> {
    // lines of (item index or the spacer, basis)
    const SPACER: usize = usize::MAX;
    let items = ratios.iter().enumerate().map(|(i, r)| (i, r * ROW_H, *r)).chain(std::iter::once((SPACER, 0.0, 999.0)));
    let mut lines: Vec<Vec<(usize, f32, f32)>> = vec![Vec::new()];
    let mut used = 0.0;
    for it in items {
        let line = lines.last_mut().unwrap();
        let need = it.1 + if line.is_empty() { 0.0 } else { GAP };
        if !line.is_empty() && used + need > width {
            lines.push(vec![it]);
            used = it.1;
        } else {
            line.push(it);
            used += need;
        }
    }
    let mut out = Vec::new();
    for (row, line) in lines.iter().enumerate() {
        let basis: f32 = line.iter().map(|i| i.1).sum();
        let free = width - basis - GAP * (line.len() as f32 - 1.0);
        let grow: f32 = line.iter().map(|i| i.2).sum();
        let mut x = 0.0;
        for &(i, b, g) in line {
            let w = if free >= 0.0 { b + free * g / grow } else { b * width / basis.max(1.0) };
            if i != SPACER {
                out.push(Place { index: i, x, y: row as f32 * (ROW_H + GAP), w });
            }
            x += w + GAP;
        }
    }
    out
}

/// One result.
#[derive(Clone, Debug)]
pub struct WhItem {
    pub picture: SharedString,
    pub res: SharedString,
    pub ratio: f32,
    pub picked: bool,
    pub have: bool,
    /// «Ya la tienes: Original, 1920×1080» (None: the plain «Ya lo tienes» when have).
    pub marks: Option<SharedString>,
}

type OnTile = Rc<dyn Fn(usize, &mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct WallhavenGrid {
    test_id: SharedString,
    tab_index: isize,
    width: f32,
    items: Vec<WhItem>,
    hovered: Option<usize>,
    on_pick: Option<OnTile>,
    on_zoom: Option<OnTile>,
}

impl WallhavenGrid {
    /// Tab stops: each tile, then its «⤢».
    pub fn new(test_id: impl Into<SharedString>, tab_index: isize, width: f32, items: Vec<WhItem>) -> Self {
        Self { test_id: test_id.into(), tab_index, width, items, hovered: None, on_pick: None, on_zoom: None }
    }
    /// Drawn hovered (the comparison).
    pub fn hovered(mut self, i: Option<usize>) -> Self {
        self.hovered = i;
        self
    }
    pub fn on_pick(mut self, f: impl Fn(usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_pick = Some(Rc::new(f));
        self
    }
    pub fn on_zoom(mut self, f: impl Fn(usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_zoom = Some(Rc::new(f));
        self
    }
    pub fn tile_id(test_id: &str, i: usize) -> SharedString {
        format!("{test_id}-{i}").into()
    }
}

fn pill(text: SharedString, bg: u32, ink: u32) -> gpui::Div {
    div().absolute().bottom(px(6.)).px(px(tokens::SP_6)).py(px(1.)).rounded(px(tokens::R_PILL)).text_size(px(tokens::FS_11)).line_height(px(15.)).bg(color(bg)).text_color(color(ink)).child(text)
}

impl RenderOnce for WallhavenGrid {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let ratios: Vec<f32> = self.items.iter().map(|i| i.ratio).collect();
        let places = justify(&ratios, self.width);
        let height = places.iter().map(|p| p.y + ROW_H).fold(0.0, f32::max);
        let mut grid = div().id(self.test_id.clone()).relative().w(px(self.width)).h(px(height));
        for p in places {
            let it = &self.items[p.index];
            let id = WallhavenGrid::tile_id(&self.test_id, p.index);
            let tab = self.tab_index + 2 * p.index as isize;
            let focus = focus_handle(&id, tab, window, cx);
            let ring = kit::focus_visible(&focus, window);
            let hovered = self.hovered == Some(p.index);
            let zoom_id: SharedString = format!("{id}-zoom").into();
            let zfocus = focus_handle(&zoom_id, tab + 1, window, cx);
            let zring = kit::focus_visible(&zfocus, window);
            let show_zoom = hovered || ring || zring;
            let i = p.index;
            let mut zoom = div()
                .id(zoom_id.clone())
                .accessibility_id(zoom_id.clone())
                .role(gpui::Role::Button)
                .aria_label(SharedString::from(bakin_core::i18n::tr("Ver grande").into_owned()))
                .track_focus(&zfocus)
                .absolute()
                .top(px(6.))
                .left(px(6.))
                .size(px(tokens::HIT_MIN))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(tokens::R_8))
                .text_size(px(tokens::FS_14))
                .bg(color(tokens::C_SHADE_3))
                .text_color(color(tokens::C_WHITE))
                .opacity(if show_zoom { 1.0 } else { 0.0 })
                // shown while the pointer is anywhere on the tile, as the web's `.wh-item:hover .wh-zoom`
                // (B13 final, C850: it only showed over its own corner)
                .group_hover(id.clone(), |s| s.opacity(1.0))
                .hover(|s| s.opacity(1.0))
                .child("⤢")
                .when(zring, |d| d.child(kit::focus_ring_el(tokens::R_8)));
            if let Some(f) = self.on_zoom.clone() {
                zoom = zoom.on_click(move |_, w, cx| {
                    cx.stop_propagation();
                    f(i, w, cx)
                });
            }
            let zoom = zoom.child(registry::overlay(Meta::new(zoom_id, Role::Button).tab(tab + 1, &zfocus).label(SharedString::from(bakin_core::i18n::tr("Ver grande").into_owned()))));
            let mut tile = div()
                .id(id.clone())
                .group(id.clone())
                .accessibility_id(id.clone())
                .role(gpui::Role::Button)
                .aria_label(it.res.clone())
                .aria_toggled(if it.picked { gpui::Toggled::True } else { gpui::Toggled::False })
                .track_focus(&focus)
                .absolute()
                .left(px(p.x))
                .top(px(p.y))
                .w(px(p.w))
                .h(px(ROW_H))
                .rounded(px(tokens::R_12))
                .overflow_hidden()
                .bg(color(tokens::C_FILL_2))
                .child(div().absolute().top_0().left_0().size_full().child(images::thumb(&it.picture, p.w, ROW_H, window, cx).size_full().object_fit(gpui::ObjectFit::Cover).rounded(px(tokens::R_12))))
                .child(pill(it.res.clone(), tokens::C_SHADE_3, tokens::C_WHITE).left(px(6.)))
                .when(it.have, |d| d.child(pill(it.marks.clone().unwrap_or_else(|| "Ya lo tienes".into()), 0x5ad296d9, tokens::C_BASE).right(px(6.)).font_weight(FontWeight::SEMIBOLD)))
                .when(!it.picked, |d| {
                    d.child(
                        div()
                            .absolute()
                            .top_0()
                            .left_0()
                            .size_full()
                            .rounded(px(tokens::R_12))
                            .border_2()
                            .border_color(color(if hovered { tokens::C_INK_FAINT } else { 0x00000000 }))
                            .group_hover(id.clone(), |s| s.border_color(color(tokens::C_INK_FAINT))),
                    )
                })
                .when(it.picked, |d| {
                    d.child(div().absolute().top_0().left_0().size_full().rounded(px(tokens::R_12)).border_3().border_color(color(tokens::C_OK))).child(
                        div()
                            .absolute()
                            .top(px(6.))
                            .right(px(6.))
                            .size(px(22.))
                            .rounded(px(11.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .bg(color(tokens::C_OK))
                            .text_color(color(tokens::C_BASE))
                            .text_size(px(tokens::FS_13))
                            .font_weight(FontWeight::BOLD)
                            .child("✓"),
                    )
                })
                .when(ring, |d| d.child(kit::focus_ring_inset(tokens::R_12)))
                .child(zoom);
            {
                if let Some(f) = self.on_pick.clone() {
                    let z = self.on_zoom.clone();
                    tile = tile.on_click(move |e: &ClickEvent, w, cx| {
                        // a double click: back to how it was, and big
                        if e.click_count() == 2 {
                            if let Some(z) = &z {
                                f(i, w, cx);
                                z(i, w, cx);
                                return;
                            }
                        }
                        f(i, w, cx)
                    });
                }
            }
            grid = grid.child(tile.child(registry::overlay(Meta::new(id, Role::Button).tab(tab, &focus).label(it.res.clone()))));
        }
        grid
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_rows_fill_the_width_and_the_last_keeps_its_shape() {
        let r = [1.78, 1.78, 0.56, 2.4, 1.6, 1.78, 1.0];
        let p = justify(&r, 900.0);
        // first row: as many as fit at their basis, stretched to 900 exactly
        let row0: Vec<&Place> = p.iter().filter(|p| p.y == 0.0).collect();
        let end = row0.iter().map(|p| p.x + p.w).fold(0.0, f32::max);
        assert!((end - 900.0).abs() < 0.01, "{end}");
        // inside a row the widths keep the ratios
        assert!((row0[0].w / row0[1].w - 1.0).abs() < 0.01);
        // the last row: natural widths (r × 112), from the left
        let last_y = p.iter().map(|p| p.y).fold(0.0, f32::max);
        let last: Vec<&Place> = p.iter().filter(|p| p.y == last_y).collect();
        assert_eq!(last[0].x, 0.0);
        // (the 999 spacer takes almost all the free space: a pixel or less goes to the tiles, as in CSS)
        assert!((last[0].w - r[last[0].index] * ROW_H).abs() < 1.0, "{:?}", last[0]);
        assert_eq!(p.len(), r.len());
        assert_eq!(ratio(Some(3840), Some(2160)), 3840.0 / 2160.0);
        assert_eq!(ratio(Some(1000), Some(4000)), 0.5);
        assert_eq!(ratio(None, None), 1.6);
    }
}
