//! Field (glass-midas `.gm-field`): a label, a control, a hint or an error, stacked 4 px apart;
//! InputGroup (`.gm-input-group`): a text field (`.gm-input`, gpui-kit's `Input` inside) with an
//! icon at the start and/or a button at the end; FieldLabel (`.gm-label`): a bold label with a
//! muted note after it.
//!
//! The input: 2.75 rem tall, `0.6em 0.9em` of padding (2.5em on the side with the icon, 3em on
//! the side with the button), radius `--gm-radius-sm`, `--gm-chip-fill` (hover and focus
//! `--gm-chip-fill-hover`), the focus ring while typing in it, a danger hairline when invalid.

use gpui::{div, prelude::*, px, AnyElement, App, Entity, Focusable, FontWeight, IntoElement, RenderOnce, SharedString, Window};
use gpui_kit::component::input::{Input, InputState};

use super::icon::{Icon, IconKind};
use super::kit::{self, lh, lh_factor};
use super::{ui_font, ui_font_weight};
use crate::registry::{self, Meta, Role};
use crate::{color, tokens};

/// The page text the web inputs inherit.
pub const TEXT: f32 = 16.0;
pub const INPUT_H: f32 = 44.0;

#[derive(IntoElement)]
pub struct InputGroup {
    test_id: SharedString,
    tab_index: isize,
    label: SharedString,
    state: Entity<InputState>,
    leading: Option<IconKind>,
    trailing: Option<AnyElement>,
    /// Room kept at the end for a wider button (`trailing_room`).
    trailing_room: Option<f32>,
    invalid: bool,
    disabled: bool,
}

impl InputGroup {
    /// `label` is the accessible name; the view owns `state`.
    pub fn new(test_id: impl Into<SharedString>, tab_index: isize, label: impl Into<SharedString>, state: &Entity<InputState>) -> Self {
        Self {
            test_id: test_id.into(),
            tab_index,
            label: label.into(),
            state: state.clone(),
            leading: None,
            trailing: None,
            trailing_room: None,
            invalid: false,
            disabled: false,
        }
    }
    /// An icon at the start (muted).
    pub fn leading(mut self, icon: IconKind) -> Self {
        self.leading = Some(icon);
        self
    }
    /// A button (or anything) at the end.
    pub fn trailing(mut self, el: impl IntoElement) -> Self {
        self.trailing = Some(el.into_any_element());
        self
    }
    pub fn invalid(mut self, on: bool) -> Self {
        self.invalid = on;
        self
    }
    pub fn disabled(mut self, on: bool) -> Self {
        self.disabled = on;
        self
    }
    /// The room at the end for a button wider than the round one (a word: «Copiar»), so the
    /// text ends before it.
    pub fn trailing_room(mut self, px: f32) -> Self {
        self.trailing_room = Some(px);
        self
    }
}

impl RenderOnce for InputGroup {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        // gpui-kit 0.9.0 keeps Input::tab_index but never applies it (see input.rs)
        let focus = self.state.read(cx).focus_handle(cx).tab_index(self.tab_index).tab_stop(!self.disabled);
        let focused = focus.is_focused(window);
        let pl = if self.leading.is_some() { TEXT * 2.5 } else { TEXT * 0.9 };
        let pr = match (&self.trailing, self.trailing_room) {
            (Some(_), Some(r)) => r,
            (Some(_), None) => TEXT * 3.0,
            _ => TEXT * 0.9,
        };
        let mut el = div()
            .id(self.test_id.clone())
            .accessibility_id(self.test_id.clone())
            .relative()
            .flex()
            .items_center()
            .w_full()
            .min_h(px(INPUT_H))
            .pl(px(pl))
            .pr(px(pr))
            .rounded(px(tokens::GM_RADIUS_SM))
            .bg(color(if focused { tokens::GM_CHIP_FILL_HOVER } else { tokens::GM_CHIP_FILL }))
            .font(ui_font())
            .text_size(px(TEXT))
            .line_height(lh(TEXT))
            .text_color(color(tokens::GM_INK));
        if !self.disabled {
            el = el.hover(|s| s.bg(color(tokens::GM_CHIP_FILL_HOVER)));
        }
        if self.invalid {
            el = el.child(div().absolute().top_0().left_0().size_full().rounded(px(tokens::GM_RADIUS_SM)).border_1().border_color(color(tokens::GM_STATUS_DANGER)));
        }
        if let Some(icon) = self.leading {
            el = el.child(
                div()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .left(px(TEXT * 0.75))
                    .flex()
                    .items_center()
                    .child(Icon::new(icon).size(TEXT * 1.15).color(tokens::GM_INK_MUTED)),
            );
        }
        // one line tall for the layout (gpui-kit sizes its field 32 px; centered in the line)
        el = el.child(div().flex_1().min_w(px(0.)).h(lh(TEXT)).flex().items_center().child(
            Input::new(&self.state)
                .id(SharedString::from(format!("{}-edit", self.test_id)))
                .appearance(false)
                // gpui-kit pads the field and picks its own size: the box above does it
                .px(px(0.))
                .py(px(0.))
                .h(lh(TEXT))
                .text_size(px(TEXT))
                .line_height(lh(TEXT))
                .disabled(self.disabled)
                .tab_index(self.tab_index)
                .w_full(),
        ));
        if let Some(t) = self.trailing {
            el = el.child(div().absolute().top_0().bottom_0().right(px(TEXT * 0.4)).flex().items_center().text_color(color(tokens::GM_INK_MUTED)).child(t));
        }
        if focused {
            el = el.child(kit::focus_ring_el(tokens::GM_RADIUS_SM));
        }
        if self.disabled {
            el = el.opacity(0.5);
        }
        el.child(registry::overlay(Meta::new(self.test_id, Role::Input).tab(self.tab_index, &focus).label(self.label)))
    }
}

/// A label over a control, an optional hint and an error under it.
#[derive(IntoElement)]
pub struct Field {
    test_id: SharedString,
    label: SharedString,
    control: Option<AnyElement>,
    hint: Option<SharedString>,
    error: Option<SharedString>,
}

impl Field {
    pub fn new(test_id: impl Into<SharedString>, label: impl Into<SharedString>) -> Self {
        Self { test_id: test_id.into(), label: label.into(), control: None, hint: None, error: None }
    }
    pub fn control(mut self, el: impl IntoElement) -> Self {
        self.control = Some(el.into_any_element());
        self
    }
    pub fn hint(mut self, text: impl Into<SharedString>) -> Self {
        self.hint = Some(text.into());
        self
    }
    /// The error under it (danger); empty or `None` shows nothing.
    pub fn error(mut self, text: Option<SharedString>) -> Self {
        self.error = text.filter(|t| !t.is_empty());
        self
    }
}

fn small_line(text: SharedString, c: u32) -> gpui::Div {
    div()
        .text_size(px(tokens::GM_TEXT_XS))
        .line_height(lh_factor(tokens::GM_TEXT_XS, 1.4))
        .text_color(color(c))
        .child(text)
}

impl RenderOnce for Field {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        div()
            .id(self.test_id.clone())
            .relative()
            .flex()
            .flex_col()
            .gap(px(tokens::GM_SPACE_XS))
            .min_w(px(0.))
            .font(ui_font())
            .text_color(color(tokens::GM_INK))
            .child(
                div()
                    .font(ui_font_weight(FontWeight::MEDIUM))
                    .text_size(px(tokens::GM_TEXT_SM))
                    .line_height(lh(tokens::GM_TEXT_SM))
                    .child(self.label.clone()),
            )
            .children(self.control)
            .when_some(self.hint, |d, h| d.child(small_line(h, tokens::GM_INK_MUTED)))
            .when_some(self.error, |d, e| d.child(small_line(e, tokens::GM_STATUS_DANGER)))
            .child(registry::overlay(Meta::new(self.test_id, Role::Field).label(self.label)))
    }
}

/// `.gm-label`: 14 px, 600, with a muted note in regular weight after it ("Carpeta (opcional)").
#[derive(IntoElement)]
pub struct FieldLabel {
    text: SharedString,
    note: Option<SharedString>,
}

impl FieldLabel {
    pub fn new(text: impl Into<SharedString>) -> Self {
        Self { text: text.into(), note: None }
    }
    pub fn note(mut self, text: impl Into<SharedString>) -> Self {
        self.note = Some(text.into());
        self
    }
}

impl RenderOnce for FieldLabel {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let mut runs = div()
            .flex()
            .flex_wrap()
            .font(ui_font_weight(FontWeight::SEMIBOLD))
            .text_size(px(tokens::GM_TEXT_SM))
            .line_height(lh(tokens::GM_TEXT_SM))
            .text_color(color(tokens::GM_INK))
            .child(self.text);
        if let Some(n) = self.note {
            runs = runs.child(
                div()
                    .font(ui_font_weight(FontWeight::NORMAL))
                    .text_color(color(tokens::GM_INK_MUTED))
                    .child(SharedString::from(format!("\u{a0}{n}"))),
            );
        }
        runs
    }
}
