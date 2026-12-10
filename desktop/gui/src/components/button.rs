//! Button (glass-midas `gm-button`: a glass pill for an action on its own) and Chip
//! (`.gm-chip`: a control inside a surface, a light fill; `selected` gets the rim; `primary` is
//! the one action a surface is for, the ink as its fill).

use std::rc::Rc;

use gpui::{div, prelude::*, px, App, ClickEvent, FontWeight, IntoElement, RenderOnce, SharedString, Window};

use super::{focus_handle, lift, ui_font, TEXT};
use crate::registry::{self, Meta, Role};
use crate::{color, tokens};

type OnClick = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// glass pill (gm-button)
    Glass,
    /// light fill (gm-chip)
    Chip,
}

/// What both share: built by [`Button::new`] or [`Chip::new`].
#[derive(IntoElement)]
pub struct Pressable {
    kind: Kind,
    test_id: SharedString,
    tab_index: isize,
    label: SharedString,
    primary: bool,
    selected: bool,
    disabled: bool,
    /// The web's `title`: a hint under the pointer (also on a disabled one: why it is).
    title: Option<SharedString>,
    /// `.gm-chip-plain`: no fill until hovered or pressed.
    plain: bool,
    /// An icon before the label (`viewBox 0 0 24 24`, 15 px: «Filtros» in Wallhaven).
    icon: Option<&'static str>,
    /// The font size (14 px; the paddings are in em, like the web's).
    text: f32,
    /// A `min-height` other than 2.5em (`.music-actions .gm-chip { min-height: 2.1rem }`).
    min_h: Option<f32>,
    /// Shares the row with its siblings (`flex: 1 1 0`: `.chips.group .gm-chip`).
    grow: bool,
    /// app.css' `padding-inline` where it sets one (`.cv-actions .gm-chip-primary`: 20 px).
    pad: Option<f32>,
    /// app.css' `.gm-chip.danger`: the label in `--c-danger-soft` («Eliminar»).
    danger: bool,
    on_click: Option<OnClick>,
}

/// A glass pill around one action ("Descargar", "Agregar una carpeta…").
pub struct Button;
/// A control inside a surface: a filter, a choice, a small action.
pub struct Chip;

impl Button {
    #[allow(clippy::new_ret_no_self)]
    pub fn new(test_id: impl Into<SharedString>, tab_index: isize, label: impl Into<SharedString>) -> Pressable {
        Pressable::new(Kind::Glass, test_id.into(), tab_index, label.into())
    }
}

impl Chip {
    #[allow(clippy::new_ret_no_self)]
    pub fn new(test_id: impl Into<SharedString>, tab_index: isize, label: impl Into<SharedString>) -> Pressable {
        Pressable::new(Kind::Chip, test_id.into(), tab_index, label.into())
    }
}

impl Pressable {
    fn new(kind: Kind, test_id: SharedString, tab_index: isize, label: SharedString) -> Self {
        Self { kind, test_id, tab_index, label, primary: false, selected: false, disabled: false, title: None, plain: false, text: TEXT, min_h: None, grow: false, pad: None, icon: None, danger: false, on_click: None }
    }
    /// `.gm-chip.danger`: a destructive action, its label in the danger ink.
    pub fn danger(mut self, on: bool) -> Self {
        self.danger = on;
        self
    }
    pub fn primary(mut self, on: bool) -> Self {
        self.primary = on;
        self
    }
    pub fn selected(mut self, on: bool) -> Self {
        self.selected = on;
        self
    }
    pub fn disabled(mut self, on: bool) -> Self {
        self.disabled = on;
        self
    }
    pub fn on_click(mut self, f: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(f));
        self
    }
    /// `.gm-chip-plain`: no fill at rest (the hover's and a pressed one's stay).
    pub fn plain(mut self, on: bool) -> Self {
        self.plain = on;
        self
    }
    /// A chip at the page's 16 px instead of 14 (the web's chips inherit the font size), with its
    /// own `min-height`: `.music-actions .gm-chip` (B13).
    pub fn text_size(mut self, size: f32, min_h: f32) -> Self {
        self.text = size;
        self.min_h = Some(min_h);
        self
    }
    /// Only the font size (px); its min-height stays 2.5em of it (`font: inherit` in a dialog: 16 px).
    pub fn font(mut self, size: f32) -> Self {
        self.text = size;
        self
    }
    /// Only the `min-height` (px): `--hit`, `1.9rem` (`.chips.compact`).
    pub fn min_height(mut self, h: f32) -> Self {
        self.min_h = Some(h);
        self
    }
    /// The side padding (px), as app.css' `padding-inline`.
    pub fn pad_x(mut self, x: f32) -> Self {
        self.pad = Some(x);
        self
    }
    /// Bakin's `.chips.compact .gm-chip` (Configuración's small actions: «Exportar…», «Presets…»):
    /// 1.9rem tall, 10 px at the sides, 13 px text.
    pub fn compact(self, on: bool) -> Self {
        if on {
            self.font(tokens::FS_13).min_height(1.9 * 16.0).pad_x(tokens::SP_10)
        } else {
            self
        }
    }
    /// An equal share of its row (`.chips.group`: one choice among a few on one pill track).
    pub fn grow(mut self, on: bool) -> Self {
        self.grow = on;
        self
    }
    /// An icon before the label, 6 px from it.
    pub fn icon(mut self, svg: &'static str) -> Self {
        self.icon = Some(svg);
        self
    }
    /// A hint under the pointer (`title`).
    pub fn title(mut self, text: impl Into<SharedString>) -> Self {
        self.title = Some(text.into());
        self
    }
}

impl RenderOnce for Pressable {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let focus = focus_handle(&self.test_id, self.tab_index, window, cx);
        let (fill, hover_fill, ink) = if self.primary && self.danger {
            // `.gm-chip.gm-chip-primary.danger`: --c-danger-strong, white ink («Enviar a la Papelera»)
            (tokens::C_DANGER_STRONG, 0xd94848ff, tokens::C_WHITE)
        } else if self.primary {
            (tokens::GM_INK, 0xffffffdb, tokens::GM_INK_INVERSE)
        } else if self.kind == Kind::Glass {
            (tokens::GM_TINT_LIGHT, tokens::GM_CHIP_FILL_HOVER, tokens::GM_INK)
        } else if self.selected {
            (tokens::GM_CHIP_FILL_ON, tokens::GM_CHIP_FILL_ON, tokens::GM_INK)
        } else if self.plain {
            (0x00000000, tokens::GM_CHIP_FILL_HOVER, tokens::GM_INK)
        } else {
            (tokens::GM_CHIP_FILL, tokens::GM_CHIP_FILL_HOVER, tokens::GM_INK)
        };
        let ink = if self.danger && !self.primary { tokens::C_DANGER_SOFT } else { ink };
        // gm-button: 0.7em 1.3em; gm-chip: 0.45em 1.1em, min-height 2.5em (font 14 px)
        let (pad_y, mut pad_x) = match self.kind {
            Kind::Glass => (tokens::SP_10, tokens::SP_16 + tokens::SP_2),
            // .gm-chip: 0.45em 1.1em, min-height 2.5em (compared with the web: reference/RESULTS.md)
            Kind::Chip => (self.text * 0.45, self.text * 1.1),
        };
        if let Some(x) = self.pad {
            pad_x = x;
        }
        let rim = self.kind == Kind::Glass || self.selected;
        let mut el = div()
            .id(self.test_id.clone())
            .accessibility_id(self.test_id.clone())
            .role(gpui::Role::Button)
            .aria_label(self.label.clone())
            .track_focus(&focus)
            .relative()
            .flex()
            .when(!self.grow, |d| d.flex_none())
            .when(self.grow, |d| d.flex_1().flex_basis(px(0.)).min_w(px(0.)).overflow_hidden())
            .items_center()
            .justify_center()
            .min_h(px(if self.kind == Kind::Chip { self.min_h.unwrap_or(self.text * 2.5) } else { tokens::HIT }))
            .when(!self.grow, |d| d.min_w(px(tokens::HIT)))
            .px(px(pad_x))
            .py(px(pad_y))
            .rounded(px(tokens::R_PILL))
            .bg(color(fill))
            .text_color(color(ink))
            .font(ui_font())
            .text_size(px(self.text))
            .line_height(super::kit::lh(self.text))
            .whitespace_nowrap()
            .when(self.primary, |d| d.font_weight(FontWeight::SEMIBOLD))
            // the rim and the focus ring as overlays: a border would add 2 px, and a GPUI shadow shows
            // through the see-through fills as a white fill (kit.rs, focus_ring_el)
            .when(rim, |d| d.child(super::kit::droplet(tokens::R_PILL, None)))
            .when(self.kind == Kind::Glass && !self.primary, |d| d.shadow(lift()))
            .when(super::kit::focus_visible(&focus, window), |d| d.child(super::kit::focus_ring_el(tokens::R_PILL)))
            .when_some(self.icon, |d, svg| d.gap(px(tokens::SP_6)).child(crate::bakin::icon(svg, 15.0, ink)))
            .child(self.label.clone());
        if self.disabled {
            el = el.opacity(0.5);
        } else {
            el = el.cursor_pointer().hover(move |s| s.bg(color(hover_fill)));
            if let Some(f) = self.on_click.clone() {
                el = el.on_click(move |e, w, cx| {
                    // telemetry (off by default): a click handler slower than 100 ms is noted
                    let _slow = bakin_core::perf::action("click.button");
                    f(e, w, cx)
                });
            }
        }
        if let Some(t) = self.title.clone() {
            el = el.tooltip(super::tooltip::hint(t));
        }
        let role = if self.kind == Kind::Glass { Role::Button } else { Role::Chip };
        el.child(registry::overlay(
            Meta::new(self.test_id, role).tab(self.tab_index, &focus).label(self.label).enabled(!self.disabled),
        ))
    }
}
