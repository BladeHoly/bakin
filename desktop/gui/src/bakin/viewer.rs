//! The photo viewer (`#viewer`): the picture as large as it fits (`object-fit: contain`) on a dark
//! stage, a top bar fading into it with the name and ♥ (F), «Detalles» (I) and ✕ (Esc), «‹ ›» at
//! the sides (← →; the one at an end is hidden), «3 de 120» at the bottom, and the details panel
//! on the right (where it lives, the size, the date; «Abrir con…», «Poner de fondo…», «Mostrar en
//! carpeta», «Eliminar»; the tags). The keys work anywhere in it except while typing a tag.
//!
//! The web hides the bars after 2.2 s without moving the pointer (a fade, then `cursor: none`);
//! here [`PhotoViewer::idle`] fades them the same way, and the owner decides when (no loop: A11;
//! GPUI has no `cursor: none`, so the pointer stays).

use std::rc::Rc;

use gpui::{div, prelude::*, px, App, FontWeight, IntoElement, KeyDownEvent, RenderOnce, SharedString, Window};

use super::{icon, icons, round_button};
use crate::components::{focus_handle, kit, Chip};
use crate::registry::{self, Meta, Role};
use crate::{color, images, tokens};

/// What the viewer asks its owner to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ViewerAction {
    Prev,
    Next,
    Fav,
    Details,
    Close,
    Open,
    Wallpaper,
    Reveal,
    Delete,
    /// A tag chip clicked: take it off.
    Untag(SharedString),
}

type OnAction = Rc<dyn Fn(ViewerAction, &mut Window, &mut App)>;

const INFO: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="9"/><path d="M12 11v5M12 8h.01"/></svg>"##;
const LEFT: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M15 5l-7 7 7 7"/></svg>"##;
const RIGHT: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M9 5l7 7-7 7"/></svg>"##;

/// What a key does in the viewer (`wireViewer`).
pub fn key_action(key: &str) -> Option<ViewerAction> {
    match key {
        "left" => Some(ViewerAction::Prev),
        "right" => Some(ViewerAction::Next),
        "i" => Some(ViewerAction::Details),
        "f" => Some(ViewerAction::Fav),
        "escape" => Some(ViewerAction::Close),
        _ => None,
    }
}

#[derive(IntoElement)]
pub struct PhotoViewer {
    test_id: SharedString,
    tab_index: isize,
    picture: SharedString,
    /// The picture's own size (to fit it).
    size: (f32, f32),
    title: SharedString,
    index: usize,
    count: usize,
    fav: bool,
    details: bool,
    idle: bool,
    meta: Vec<SharedString>,
    tags: Vec<SharedString>,
    width: f32,
    height: f32,
    /// The picture's pixels when known: decoded at most at that size, then made larger.
    own: Option<(u32, u32)>,
    on_action: Option<OnAction>,
}

impl PhotoViewer {
    pub fn new(test_id: impl Into<SharedString>, tab_index: isize, picture: impl Into<SharedString>, size: (f32, f32), title: impl Into<SharedString>) -> Self {
        Self {
            test_id: test_id.into(),
            tab_index,
            picture: picture.into(),
            size,
            title: title.into(),
            index: 0,
            count: 1,
            fav: false,
            details: false,
            idle: false,
            meta: Vec::new(),
            tags: Vec::new(),
            width: 960.0,
            height: 600.0,
            own: None,
            on_action: None,
        }
    }
    /// The file's own size: a picture smaller than the stage is still drawn as large as it fits
    /// (the web's `object-fit: contain`), not small in the middle (B13).
    pub fn own_size(mut self, dims: Option<(u32, u32)>) -> Self {
        self.own = dims;
        self
    }
    /// «{index + 1} de {count}».
    pub fn at(mut self, index: usize, count: usize) -> Self {
        self.index = index;
        self.count = count.max(1);
        self
    }
    pub fn fav(mut self, on: bool) -> Self {
        self.fav = on;
        self
    }
    pub fn details(mut self, on: bool) -> Self {
        self.details = on;
        self
    }
    /// The bars faded out (nothing moved for a while). Never with the details open.
    pub fn idle(mut self, on: bool) -> Self {
        self.idle = on;
        self
    }
    /// The details' lines («Fondos», «Imagen · 3840×2160 · 4,2 MB», the date, «3 de 120»).
    pub fn meta(mut self, lines: Vec<SharedString>) -> Self {
        self.meta = lines;
        self
    }
    pub fn tags(mut self, t: Vec<SharedString>) -> Self {
        self.tags = t;
        self
    }
    /// The stage's size (the dialog's body).
    pub fn area(mut self, w: f32, h: f32) -> Self {
        self.width = w;
        self.height = h;
        self
    }
    pub fn on_action(mut self, f: impl Fn(ViewerAction, &mut Window, &mut App) + 'static) -> Self {
        self.on_action = Some(Rc::new(f));
        self
    }
    pub fn id(test_id: &str, part: &str) -> SharedString {
        format!("{test_id}-{part}").into()
    }
}

/// The details panel's width on a stage this wide.
pub fn details_w(stage_w: f32) -> f32 {
    (stage_w * 0.4).min(300.0)
}

/// «Siguiente»'s distance from the stage's right edge: left of the details panel when it's open
/// (C932: the panel covered it).
pub fn next_right(stage_w: f32, details: bool) -> f32 {
    if details { 11.2 + details_w(stage_w) + 12.8 } else { 12.8 }
}

/// The picture inside `(w, h)` keeping its shape.
pub fn contain(pic: (f32, f32), w: f32, h: f32) -> (f32, f32) {
    let s = (w / pic.0.max(1.0)).min(h / pic.1.max(1.0));
    (pic.0 * s, pic.1 * s)
}

impl RenderOnce for PhotoViewer {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let id = self.test_id.clone();
        let act = self.on_action.clone();
        let fire = |a: ViewerAction| {
            let act = act.clone();
            move |_: &gpui::ClickEvent, w: &mut Window, cx: &mut App| {
                if let Some(f) = &act {
                    f(a.clone(), w, cx)
                }
            }
        };
        let mut tab = self.tab_index;
        // a round glass button on the picture (`.v-actions .gm-chip-round`: 2.3rem, white on shade)
        // every word in the user's language (B13 final, C848: in English the panel's actions and
        // «1 de 24» stayed in Spanish)
        let mut button = |part: &str, svg: &'static str, label: &str, side: f32, ink: u32, pressed: bool, window: &mut Window, cx: &mut App| {
            let label = bakin_core::i18n::tr(label).into_owned();
            let label = label.as_str();
            let bid = PhotoViewer::id(&id, part);
            let focus = focus_handle(&bid, tab, window, cx);
            let ring = kit::focus_visible(&focus, window);
            let el = round_button(bid.clone(), side)
                .aria_label(SharedString::from(label.to_string()))
                .track_focus(&focus)
                .bg(color(if pressed && part == "info" { tokens::C_LINE_STRONG } else { tokens::C_SHADE_2 }))
                .hover(|s| s.bg(color(tokens::C_SHADE_3)))
                .child(icon(svg, 17.0, ink))
                .when(ring, |d| d.child(kit::focus_ring_el(side / 2.0)))
                .child(registry::overlay(Meta::new(bid, Role::Button).tab(tab, &focus).label(SharedString::from(label.to_string()))));
            tab += 1;
            el
        };
        let fav = button("fav", if self.fav { icons::HEART_FILLED } else { icons::HEART }, if self.fav { "Quitar de favoritas (F)" } else { "Favorita (F)" }, 36.8, if self.fav { tokens::C_FAV } else { tokens::C_WHITE }, self.fav, window, cx)
            .on_click(fire(ViewerAction::Fav));
        let info = button("info", INFO, "Detalles (I)", 36.8, tokens::C_WHITE, self.details, window, cx).on_click(fire(ViewerAction::Details));
        let close = button("close", icons::DL_X, "Cerrar (Esc)", 36.8, tokens::C_WHITE, false, window, cx).on_click(fire(ViewerAction::Close));
        let has_prev = self.index > 0;
        let has_next = self.index + 1 < self.count;
        let prev = button("prev", LEFT, "Anterior (←)", 44.8, tokens::C_WHITE, false, window, cx).on_click(fire(ViewerAction::Prev));
        let next = button("next", RIGHT, "Siguiente (→)", 44.8, tokens::C_WHITE, false, window, cx).on_click(fire(ViewerAction::Next));
        let bars = if self.idle && !self.details { 0.0 } else { 1.0 };

        let (pw, ph) = contain(self.size, self.width, self.height);
        let stage = div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .rounded(px(tokens::R_16))
            .overflow_hidden()
            .bg(color(tokens::C_SHADE_2))
            .flex()
            .items_center()
            .justify_center()
            .child(match self.own {
                Some(most) => images::thumb_upto(&self.picture, pw, ph, most, window, cx),
                None => images::thumb(&self.picture, pw, ph, window, cx),
            });
        let top = div()
            .absolute()
            .top_0()
            .left_0()
            .right_0()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(tokens::SP_16))
            .pt(px(tokens::SP_10))
            .pr(px(tokens::SP_12))
            .pb(px(tokens::SP_24))
            .pl(px(tokens::SP_16))
            .rounded_t(px(tokens::R_16))
            .bg(gpui::linear_gradient(180., gpui::linear_color_stop(color(tokens::C_SHADE_3), 0.), gpui::linear_color_stop(color(0x00000000), 1.)))
            .opacity(bars)
            .child(div().min_w(px(0.)).overflow_hidden().whitespace_nowrap().text_ellipsis().text_size(px(tokens::FS_14)).font_weight(FontWeight::SEMIBOLD).text_color(color(tokens::C_WHITE)).child(self.title.clone()))
            .child(div().flex().flex_none().gap(px(tokens::SP_4)).child(fav).child(info).child(close));
        let bottom = div()
            .absolute()
            .bottom_0()
            .left_0()
            .right_0()
            .flex()
            .justify_center()
            .pt(px(tokens::SP_24))
            .px(px(tokens::SP_16))
            .pb(px(tokens::SP_10))
            .rounded_b(px(tokens::R_16))
            .bg(gpui::linear_gradient(180., gpui::linear_color_stop(color(0x00000000), 0.), gpui::linear_color_stop(color(tokens::C_SHADE_2), 1.)))
            .text_size(px(tokens::FS_12))
            .text_color(color(tokens::C_INK_SOFT))
            .opacity(bars)
            .child(bakin_core::i18n::tr_vars("{n} de {total}", &[("n", &(self.index + 1)), ("total", &self.count)]));
        let next_at = next_right(self.width, self.details);
        let arrow = |b: gpui::Stateful<gpui::Div>, left: bool, shown: bool| {
            let d = div().absolute().top_0().bottom_0().flex().items_center().opacity(if shown { bars } else { 0.0 });
            (if left { d.left(px(12.8)) } else { d.right(px(next_at)) }).child(b)
        };
        let side = self.details.then(|| {
            let mut chips = div().flex().flex_wrap().gap(px(tokens::SP_8));
            for (part, text, a) in [
                ("open", "Abrir con…", ViewerAction::Open),
                ("wallpaper", "Poner de fondo…", ViewerAction::Wallpaper),
                ("reveal", "Mostrar en carpeta", ViewerAction::Reveal),
                ("delete", "Eliminar", ViewerAction::Delete),
            ] {
                chips = chips.child(Chip::new(PhotoViewer::id(&id, part), tab, bakin_core::i18n::tr(text).into_owned()).on_click(fire(a)));
                tab += 1;
            }
            let mut tags = div().flex().flex_wrap().gap(px(tokens::SP_8));
            for t in &self.tags {
                let tid = PhotoViewer::id(&id, &format!("tag-{t}"));
                tags = tags.child(Chip::new(tid, tab, format!("{t} ×")).on_click(fire(ViewerAction::Untag(t.clone()))));
                tab += 1;
            }
            div()
                .absolute()
                .top(px(3.4 * 16.0))
                .right(px(11.2))
                .bottom(px(11.2))
                .w(px(details_w(self.width)))
                .flex()
                .flex_col()
                .gap(px(tokens::SP_16))
                .p(px(tokens::SP_16))
                .rounded(px(tokens::R_16))
                .bg(color(tokens::C_BASE_GLASS))
                .child(
                    div()
                        .relative()
                        .flex()
                        .flex_col()
                        .text_size(px(tokens::FS_14))
                        .line_height(px(tokens::FS_14 * 1.55))
                        .text_color(color(tokens::GM_INK_MUTED))
                        .children(self.meta.iter().cloned())
                        // the lines for the screen reader and the probe (QA C46: the real size)
                        .child(registry::overlay(Meta::new(format!("{}-meta", self.test_id), Role::Label).label(SharedString::from(self.meta.iter().map(|m| m.to_string()).collect::<Vec<_>>().join(" · "))))),
                )
                .child(chips)
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(tokens::SP_8))
                        .child(div().text_size(px(tokens::FS_12)).font_weight(FontWeight::SEMIBOLD).text_color(color(tokens::GM_INK_MUTED)).child("TAGS"))
                        .child(tags),
                )
        });
        let key_act = self.on_action.clone();
        div()
            .id(id.clone())
            .relative()
            .w(px(self.width))
            .h(px(self.height))
            .font(crate::components::ui_font())
            .on_key_down(move |e: &KeyDownEvent, w, cx| {
                let m = &e.keystroke.modifiers;
                if m.control || m.alt || m.platform {
                    return;
                }
                if let (Some(a), Some(f)) = (key_action(e.keystroke.key.as_str()), &key_act) {
                    cx.stop_propagation();
                    f(a, w, cx);
                }
            })
            .child(stage)
            .child(top)
            .child(bottom)
            // the one at an end isn't there (the web hides it: `.v-arrow:disabled`)
            .when(has_prev, |d| d.child(arrow(prev, true, true)))
            .when(has_next, |d| d.child(arrow(next, false, true)))
            .children(side)
            .child(registry::overlay(Meta::new(id, Role::Dialog).label(self.title)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// C932: with the details open «Siguiente» sits left of the panel, not under it.
    #[test]
    fn the_next_arrow_clears_the_details_panel() {
        for w in [600.0, 960.0, 1500.0] {
            let panel_left = w - 11.2 - details_w(w);
            let arrow_right = w - next_right(w, true);
            assert!(arrow_right <= panel_left - 12.0, "{w}: arrow ends at {arrow_right}, panel starts at {panel_left}");
        }
        assert_eq!(next_right(960.0, false), 12.8);
    }

    #[test]
    fn keys_and_fit() {
        assert_eq!(key_action("right"), Some(ViewerAction::Next));
        assert_eq!(key_action("i"), Some(ViewerAction::Details));
        assert_eq!(key_action("escape"), Some(ViewerAction::Close));
        assert_eq!(key_action("d"), None);
        assert_eq!(contain((3840.0, 2160.0), 960.0, 600.0), (960.0, 540.0));
        assert_eq!(contain((1080.0, 1920.0), 960.0, 600.0), (337.5, 600.0));
    }
}
