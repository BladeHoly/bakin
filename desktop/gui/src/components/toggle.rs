//! Toggle (glass-midas `.gm-toggle`, a switch) and ToggleRow (`.gm-toggle-row`, the settings row:
//! a name, a line about it and the switch at the end; the whole row toggles).
//!
//! Track 2.9 × 1.75 rem of `--gm-chip-fill-hover`, `--gm-callout-tip` when on; a white knob 6 px
//! smaller than the track, 3 px in, that slides 1.15 rem. Space toggles it (like a checkbox;
//! Enter doesn't, as on the web). The owner keeps the value.

use std::rc::Rc;

use gpui::{div, prelude::*, px, App, ClickEvent, FontWeight, IntoElement, KeyboardButton, RenderOnce, SharedString, Window};

use super::kit::{self, lh, lh_factor};
use super::{focus_handle, ui_font, ui_font_weight};
use crate::registry::{self, Meta, Role};
use crate::{color, tokens};

type OnToggle = Rc<dyn Fn(bool, &mut Window, &mut App)>;

pub const TRACK_W: f32 = 46.4;
pub const TRACK_H: f32 = 28.0;
pub const KNOB: f32 = TRACK_H - 6.0;
pub const TRAVEL: f32 = 18.4;

/// Whether a click toggles: a mouse click, or Space (not Enter: a checkbox ignores it).
fn toggles(e: &ClickEvent) -> bool {
    match e {
        ClickEvent::Keyboard(k) => k.button == KeyboardButton::Space,
        _ => true,
    }
}

/// The switch alone, drawn (no focus or input): the toggle and the row share it.
fn switch(on: bool, ring: bool) -> gpui::Div {
    div()
        .relative()
        .flex_none()
        .w(px(TRACK_W))
        .h(px(TRACK_H))
        .rounded(px(tokens::R_PILL))
        .bg(color(if on { tokens::GM_CALLOUT_TIP } else { tokens::GM_CHIP_FILL_HOVER }))
        .child(
            div()
                .absolute()
                .top(px(3.))
                .left(px(3. + if on { TRAVEL } else { 0. }))
                .size(px(KNOB))
                .rounded(px(tokens::R_PILL))
                .bg(color(tokens::C_WHITE))
                // 0 1px 4px rgb(0 0 0 / 0.3)
                .shadow(vec![gpui::BoxShadow {
                    color: color(0x0000004d),
                    offset: gpui::point(px(0.), px(1.)),
                    blur_radius: px(4.),
                    spread_radius: px(0.),
                    inset: false,
                }]),
        )
        .when(ring, |d| d.child(kit::focus_ring_el(TRACK_H / 2.0)))
}

#[derive(IntoElement)]
pub struct Toggle {
    test_id: SharedString,
    tab_index: isize,
    label: SharedString,
    on: bool,
    disabled: bool,
    on_toggle: Option<OnToggle>,
}

impl Toggle {
    /// `label` names it for screen readers (the row's title, when it has one).
    pub fn new(test_id: impl Into<SharedString>, tab_index: isize, label: impl Into<SharedString>, on: bool) -> Self {
        Self { test_id: test_id.into(), tab_index, label: label.into(), on, disabled: false, on_toggle: None }
    }
    pub fn disabled(mut self, on: bool) -> Self {
        self.disabled = on;
        self
    }
    /// Called with the new value.
    pub fn on_toggle(mut self, f: impl Fn(bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_toggle = Some(Rc::new(f));
        self
    }
}

impl RenderOnce for Toggle {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let focus = focus_handle(&self.test_id, self.tab_index, window, cx);
        let ring = !self.disabled && kit::focus_visible(&focus, window);
        let mut el = switch(self.on, ring)
            .id(self.test_id.clone())
            .accessibility_id(self.test_id.clone())
            .role(gpui::Role::Switch)
            .aria_label(self.label.clone())
            .aria_toggled(if self.on { gpui::Toggled::True } else { gpui::Toggled::False })
            .track_focus(&focus);
        if self.disabled {
            el = el.opacity(0.5);
        } else if let Some(f) = self.on_toggle.clone() {
            let on = self.on;
            el = el.cursor_pointer().on_click(move |e, w, cx| {
                let _slow = bakin_core::perf::action("click.toggle");
                if toggles(e) {
                    f(!on, w, cx);
                }
                // one press, one change: a row (or anything) around the switch that also takes
                // the click must not get it too (QA C960)
                cx.stop_propagation();
            });
        }
        el.child(registry::overlay(Meta::new(self.test_id, Role::Toggle).tab(self.tab_index, &focus).label(self.label).enabled(!self.disabled).checked(self.on)))
    }
}

/// One setting: its name (14 px, 600), a line about it (12 px, muted) and the switch at the end.
/// The switch is the tab stop (`test_id`); a click anywhere on the row toggles it. The row is
/// `<test_id>-row`.
#[derive(IntoElement)]
pub struct ToggleRow {
    test_id: SharedString,
    tab_index: isize,
    title: SharedString,
    hint: Option<SharedString>,
    on: bool,
    disabled: bool,
    on_toggle: Option<OnToggle>,
}

impl ToggleRow {
    pub fn new(test_id: impl Into<SharedString>, tab_index: isize, title: impl Into<SharedString>, on: bool) -> Self {
        Self { test_id: test_id.into(), tab_index, title: title.into(), hint: None, on, disabled: false, on_toggle: None }
    }
    pub fn hint(mut self, text: impl Into<SharedString>) -> Self {
        self.hint = Some(text.into());
        self
    }
    pub fn disabled(mut self, on: bool) -> Self {
        self.disabled = on;
        self
    }
    pub fn on_toggle(mut self, f: impl Fn(bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_toggle = Some(Rc::new(f));
        self
    }
}

impl RenderOnce for ToggleRow {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let row_id: SharedString = format!("{}-row", self.test_id).into();
        let mut toggle = Toggle::new(self.test_id.clone(), self.tab_index, self.title.clone(), self.on).disabled(self.disabled);
        if let Some(f) = self.on_toggle.clone() {
            let f2 = f.clone();
            toggle = toggle.on_toggle(move |v, w, cx| f2(v, w, cx));
        }
        let text = div()
            .flex()
            .flex_col()
            .gap(px(tokens::GM_SPACE_2XS))
            .min_w(px(0.))
            .child(
                div()
                    .font(ui_font_weight(FontWeight::SEMIBOLD))
                    .text_size(px(tokens::GM_TEXT_SM))
                    .line_height(lh(tokens::GM_TEXT_SM))
                    .child(self.title.clone()),
            )
            .when_some(self.hint.clone(), |d, h| {
                d.child(
                    div()
                        .text_size(px(tokens::GM_TEXT_XS))
                        .line_height(lh_factor(tokens::GM_TEXT_XS, 1.4))
                        .text_color(color(tokens::GM_INK_MUTED))
                        .child(h),
                )
            });
        let mut row = div()
            .id(row_id.clone())
            .relative()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(tokens::GM_SPACE_LG))
            .font(ui_font())
            .text_color(color(tokens::GM_INK))
            .child(text)
            .child(toggle);
        // The row takes the *click* (down and up on it), like the switch, never the press: with
        // the press the row turned it on at mouse down, the window drew it on, and at mouse up the
        // switch's click (drawn again, now «on») turned it straight back off — or not, when no
        // frame fell between the two (a quick click): the user's «se apaga instantáneo, a veces
        // queda» (QA C960). A click on the switch stops there; one on the text comes here.
        if !self.disabled {
            if let Some(f) = self.on_toggle {
                let on = self.on;
                row = row.cursor_pointer().on_click(move |e, w, cx| {
                    if toggles(e) {
                        f(!on, w, cx);
                    }
                });
            }
        }
        row.child(registry::overlay(Meta::new(row_id, Role::Field).label(self.title)))
    }
}
