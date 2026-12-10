//! The colour filter of Imágenes › Fondos (`#lib-color-btn`, `#lib-color-pop`): a chip with a
//! swatch (all the colours while none is chosen) and «Color»; once one is picked the swatch is
//! that colour and a «×» clears it without opening the palette. The palette: «Cualquiera» and
//! Wallhaven's 29 dots; the chosen one has a ring; picking it again goes back to any colour.

use std::rc::Rc;

use gpui::{canvas, div, point, prelude::*, px, App, IntoElement, PathBuilder, RenderOnce, SharedString, Window};

use super::context_menu::{panel, under, POPOVER_PAD};
use super::sample::PALETTE;
use super::REM;
use crate::components::{focus_handle, focus_ring, ui_font};
use crate::registry::{self, Meta, Role};
use crate::{color, tokens};

/// `.color-dot`: 1.6rem; `.lib-color-btn .swatch`: 0.9rem.
pub const DOT: f32 = 1.6 * REM;
pub const SWATCH: f32 = 0.9 * REM;

type OnPick = Rc<dyn Fn(Option<u32>, &mut Window, &mut App)>;
type OnUnit = Rc<dyn Fn(&mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct ColorFilter {
    test_id: SharedString,
    tab_index: isize,
    value: Option<u32>,
    open: bool,
    /// Draw the palette in place (gallery, comparison) instead of in a layer under the chip.
    inline_palette: bool,
    on_open: Option<OnUnit>,
    on_pick: Option<OnPick>,
    on_dismiss: Option<OnUnit>,
}

impl ColorFilter {
    /// Tab stops: the chip, its «×», «Cualquiera» and the 29 dots.
    pub fn new(test_id: impl Into<SharedString>, tab_index: isize, value: Option<u32>) -> Self {
        Self { test_id: test_id.into(), tab_index, value, open: false, inline_palette: false, on_open: None, on_pick: None, on_dismiss: None }
    }
    pub fn open(mut self, on: bool) -> Self {
        self.open = on;
        self
    }
    pub fn inline_palette(mut self, on: bool) -> Self {
        self.inline_palette = on;
        self
    }
    pub fn on_open(mut self, f: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_open = Some(Rc::new(f));
        self
    }
    /// A colour (or `None`: any colour). Picking the chosen one again gives `None` (the owner
    /// gets the result, not the click).
    pub fn on_pick(mut self, f: impl Fn(Option<u32>, &mut Window, &mut App) + 'static) -> Self {
        self.on_pick = Some(Rc::new(f));
        self
    }
    pub fn on_dismiss(mut self, f: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_dismiss = Some(Rc::new(f));
        self
    }

    pub fn dot_id(test_id: &str, c: u32) -> SharedString {
        format!("{test_id}-{c:06x}").into()
    }
}

/// What a click on `clicked` makes of the filter `now` (`L.color = b.value === L.color ? '' : b.value`).
pub fn pick(now: Option<u32>, clicked: Option<u32>) -> Option<u32> {
    if clicked == now {
        None
    } else {
        clicked
    }
}

/// The empty swatch: the web's conic gradient (red, yellow, green, blue, purple, red) as five
/// slices, each a blend of its two ends.
fn rainbow(size: f32) -> impl IntoElement {
    canvas(|_, _, _| {}, move |b, _, window, _| {
        let stops = [0xcc3333u32, 0xffcc33, 0x77cc33, 0x0099cc, 0x663399, 0xcc3333];
        let c = b.center();
        let r = f32::from(b.size.width) / 2.0;
        let slices = 30;
        for k in 0..slices {
            let t0 = k as f32 / slices as f32;
            let t1 = (k + 1) as f32 / slices as f32;
            let seg = (t0 * 5.0).floor() as usize;
            let f = t0 * 5.0 - seg as f32;
            let (a, z) = (stops[seg], stops[seg + 1]);
            let mix = |sh: u32| -> u32 {
                let (x, y) = (((a >> sh) & 0xff) as f32, ((z >> sh) & 0xff) as f32);
                (x + (y - x) * f).round() as u32
            };
            let rgb = (mix(16) << 16) | (mix(8) << 8) | mix(0);
            // conic from the top, clockwise
            let ang = |t: f32| (t * std::f32::consts::TAU) - std::f32::consts::FRAC_PI_2;
            let mut pb = PathBuilder::fill();
            pb.move_to(c);
            pb.line_to(point(c.x + px(r * ang(t0).cos()), c.y + px(r * ang(t0).sin())));
            pb.line_to(point(c.x + px(r * ang(t1).cos()), c.y + px(r * ang(t1).sin())));
            pb.close();
            if let Ok(p) = pb.build() {
                window.paint_path(p, color((rgb << 8) | 0xff));
            }
        }
    })
    .size(px(size))
}

impl RenderOnce for ColorFilter {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let chip_id: SharedString = format!("{}-chip", self.test_id).into();
        let focus = focus_handle(&chip_id, self.tab_index, window, cx);
        let picked = self.value;
        // the swatch: a ring of the faint ink inside
        let swatch = div()
            .relative()
            .flex_none()
            .size(px(SWATCH))
            .rounded(px(tokens::R_PILL))
            .overflow_hidden()
            .when_some(picked, |d, c| d.bg(color((c << 8) | 0xff)))
            .when(picked.is_none(), |d| d.child(rainbow(SWATCH)))
            .child(div().absolute().top_0().left_0().size_full().rounded(px(tokens::R_PILL)).border_1().border_color(color(tokens::C_INK_FAINT)));
        let mut chip = div()
            .id(chip_id.clone())
            .accessibility_id(chip_id.clone())
            .role(gpui::Role::Button)
            .aria_label("Color")
            .aria_expanded(self.open)
            .track_focus(&focus)
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(tokens::SP_6))
            .min_h(px(2.5 * 16.0))
            .px(px(1.1 * 16.0))
            .rounded(px(tokens::R_PILL))
            .font(ui_font())
            .text_size(px(16.))
            .line_height(px(21.))
            .text_color(color(tokens::GM_INK))
            .cursor_pointer()
            .hover(|s| s.bg(color(tokens::GM_CHIP_FILL_HOVER)))
            .when(picked.is_some(), |d| d.bg(color(tokens::GM_CHIP_FILL_ON)).border_1().border_color(color(crate::components::RIM)))
            .focus_visible(|s| s.shadow(focus_ring()))
            .child(swatch)
            .when(picked.is_none(), |d| d.child("Color"));
        if let Some(f) = self.on_open.clone() {
            chip = chip.on_click(move |_, w, cx| f(w, cx));
        }
        if picked.is_some() {
            // «×»: clears without opening the palette (its own tab stop; 24 px to click)
            let x_id: SharedString = format!("{}-clear", self.test_id).into();
            let x_focus = focus_handle(&x_id, self.tab_index + 1, window, cx);
            let mut x = div()
                .id(x_id.clone())
                .accessibility_id(x_id.clone())
                .role(gpui::Role::Button)
                .aria_label("Quitar el filtro de color")
                .track_focus(&x_focus)
                .relative()
                .flex()
                .items_center()
                .justify_center()
                .ml(px(tokens::SP_2))
                .min_w(px(tokens::HIT_MIN))
                .h(px(tokens::HIT_MIN))
                .px(px(tokens::SP_4))
                .rounded(px(tokens::R_PILL))
                .text_size(px(tokens::FS_16))
                .line_height(px(16.))
                .text_color(color(tokens::GM_INK_MUTED))
                .cursor_pointer()
                .hover(|s| s.bg(color(tokens::C_FILL_3)).text_color(color(tokens::GM_INK)))
                .focus_visible(|s| s.shadow(focus_ring()))
                .child("×");
            if let Some(f) = self.on_pick.clone() {
                x = x.on_click(move |_, w, cx| {
                    cx.stop_propagation();
                    f(None, w, cx)
                });
            }
            chip = chip.child(x.child(registry::overlay(Meta::new(x_id, Role::Button).tab(self.tab_index + 1, &x_focus).label("Quitar el filtro de color"))));
        }
        let chip = chip.child(registry::overlay(Meta::new(chip_id, Role::Chip).tab(self.tab_index, &focus).label("Color")));

        let mut root = div().relative().flex_none().child(chip);
        if self.open {
            let mut tab = self.tab_index + 2;
            let pal_id: SharedString = format!("{}-palette", self.test_id).into();
            // `.color-grid`: 8 columns of 1.6rem, 6 px apart (rows of 8 here: no wrapping to round)
            let mut grid = div().flex().flex_col().gap(px(tokens::SP_6)).p(px(tokens::SP_6));
            let mut line = div().flex().gap(px(tokens::SP_6));
            // «Cualquiera»: the whole first row
            let any_id: SharedString = format!("{}-any", self.test_id).into();
            let any_focus = focus_handle(&any_id, tab, window, cx);
            // B13 final (C810): it said «Cualquiera» in English too
            let any_label: SharedString = bakin_core::i18n::tr("Cualquiera").into_owned().into();
            let mut any = div()
                .id(any_id.clone())
                .accessibility_id(any_id.clone())
                .role(gpui::Role::Button)
                .aria_label(any_label.clone())
                .track_focus(&any_focus)
                .relative()
                .flex()
                .items_center()
                .min_h(px(tokens::HIT_MIN))
                .px(px(tokens::SP_4))
                .text_size(px(tokens::FS_13))
                .text_color(color(if picked.is_none() { tokens::GM_INK } else { tokens::GM_INK_MUTED }))
                .cursor_pointer()
                .focus_visible(|s| s.shadow(focus_ring()))
                .child(any_label.clone());
            if let Some(f) = self.on_pick.clone() {
                any = any.on_click(move |_, w, cx| f(pick(picked, None).or(None), w, cx));
            }
            grid = grid.child(div().w_full().child(any.child(registry::overlay(Meta::new(any_id, Role::Button).tab(tab, &any_focus).label(any_label.clone())))));
            tab += 1;
            for (n, c) in PALETTE.into_iter().enumerate() {
                let id = ColorFilter::dot_id(&self.test_id, c);
                let f2 = focus_handle(&id, tab, window, cx);
                let on = picked == Some(c);
                let name: SharedString = format!("Color #{c:06x}").into();
                let mut dot = div()
                    .id(id.clone())
                    .accessibility_id(id.clone())
                    .role(gpui::Role::Button)
                    .aria_label(name.clone())
                    .aria_toggled(if on { gpui::Toggled::True } else { gpui::Toggled::False })
                    .track_focus(&f2)
                    .relative()
                    .flex_none()
                    .size(px(DOT))
                    .rounded(px(tokens::R_PILL))
                    .bg(color((c << 8) | 0xff))
                    .cursor_pointer()
                    .child(div().absolute().top_0().left_0().size_full().rounded(px(tokens::R_PILL)).border_1().border_color(color(tokens::C_LINE_STRONG)))
                    // the chosen one: `outline: 2px solid ink; offset 2px`
                    .when(on, |d| {
                        d.child(
                            div()
                                .absolute()
                                .top(px(-4.))
                                .left(px(-4.))
                                .size(px(DOT + 8.0))
                                .rounded(px(tokens::R_PILL))
                                .border_2()
                                .border_color(color(tokens::GM_INK)),
                        )
                    })
                    .focus_visible(|s| s.shadow(focus_ring()));
                if let Some(f) = self.on_pick.clone() {
                    dot = dot.on_click(move |_, w, cx| f(pick(picked, Some(c)), w, cx));
                }
                line = line.child(dot.child(registry::overlay(Meta::new(id, Role::Button).tab(tab, &f2).label(name))));
                tab += 1;
                if n % 8 == 7 || n == PALETTE.len() - 1 {
                    grid = grid.child(line);
                    line = div().flex().gap(px(tokens::SP_6));
                }
            }
            let _ = line;
            let mut pop = panel(pal_id.clone(), POPOVER_PAD).role(gpui::Role::Dialog).aria_label("Color dominante").child(grid);
            if let Some(f) = self.on_dismiss.clone() {
                let g = f.clone();
                pop = pop.on_mouse_down_out(move |_, w, cx| f(w, cx)).on_key_down(move |e: &gpui::KeyDownEvent, w, cx| {
                    if e.keystroke.key == "escape" {
                        g(w, cx)
                    }
                });
            }
            let pop = pop.child(registry::overlay(Meta::new(pal_id, Role::Region).label("Color dominante")));
            root = if self.inline_palette {
                root.child(div().mt(px(tokens::SP_8)).child(pop))
            } else {
                root.child(under(pop))
            };
        }
        root
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picking_the_chosen_colour_again_goes_back_to_any() {
        assert_eq!(pick(None, Some(0x0066cc)), Some(0x0066cc));
        assert_eq!(pick(Some(0x0066cc), Some(0x0066cc)), None);
        assert_eq!(pick(Some(0x0066cc), Some(0xcc0000)), Some(0xcc0000));
        assert_eq!(pick(Some(0x0066cc), None), None);
        assert_eq!(PALETTE.len(), 29);
    }
}
