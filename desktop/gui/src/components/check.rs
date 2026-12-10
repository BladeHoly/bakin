//! Check (glass-midas `.gm-check`, a checkbox): a 1.25 rem box of `--gm-chip-fill-hover` with a
//! hairline of `--gm-chip-fill-on` when off; the ink with a mark when on (a tick) or «some» (a
//! dash: indeterminate, like the «Seleccionar todo» tick with part of the list chosen).
//!
//! The box is 20 px but its hit area is 24 (DESIGN §2: 2 px of padding around it, taken back with
//! a negative margin so the line doesn't move). With [`Check::label`] it's `.gm-check-label`: the
//! box and its text side by side, at least 2.25 rem tall, all of it clickable. Space toggles;
//! from «some» it goes to on.

use std::rc::Rc;

use gpui::{div, prelude::*, px, App, ClickEvent, IntoElement, KeyboardButton, RenderOnce, SharedString, Window};

use super::icon::{Icon, IconKind};
use super::kit::{self, lh};
use super::{focus_handle, ui_font};
use crate::registry::{self, Meta, Role};
use crate::{color, tokens};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CheckState {
    Off,
    On,
    /// Some of what it stands for (indeterminate).
    Some,
}

impl CheckState {
    /// What a click makes of it.
    pub fn next(self) -> CheckState {
        match self {
            CheckState::On => CheckState::Off,
            _ => CheckState::On,
        }
    }
}

type OnChange = Rc<dyn Fn(CheckState, &mut Window, &mut App)>;

pub const BOX: f32 = 20.0;

#[derive(IntoElement)]
pub struct Check {
    test_id: SharedString,
    tab_index: isize,
    label: SharedString,
    state: CheckState,
    visible_label: bool,
    disabled: bool,
    invalid: bool,
    mark: bool,
    concealed: bool,
    on_change: Option<OnChange>,
}

impl Check {
    /// `label` names it; it's shown only with [`Check::label`].
    pub fn new(test_id: impl Into<SharedString>, tab_index: isize, label: impl Into<SharedString>, state: CheckState) -> Self {
        Self {
            test_id: test_id.into(),
            tab_index,
            label: label.into(),
            state,
            visible_label: false,
            disabled: false,
            invalid: false,
            mark: false,
            concealed: false,
            on_change: None,
        }
    }
    /// Shows the label next to the box (`.gm-check-label`).
    pub fn label(mut self) -> Self {
        self.visible_label = true;
        self
    }
    pub fn disabled(mut self, on: bool) -> Self {
        self.disabled = on;
        self
    }
    /// The danger hairline (`aria-invalid`).
    pub fn invalid(mut self, on: bool) -> Self {
        self.invalid = on;
        self
    }
    pub fn on_change(mut self, f: impl Fn(CheckState, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(f));
        self
    }
}

impl Check {
    /// Only the look, inside something that takes the click itself (a row's or a tile's tick,
    /// `tabindex=-1` on the web): no focus, no tab stop, no input of its own. Still the kit's
    /// checkbox (registered as [`Role::CheckMark`]).
    pub fn mark(mut self) -> Self {
        self.mark = true;
        self
    }
    /// Invisible until it has the focus (the list header's select-all shows only while the
    /// pointer is over the list or it's selecting; Tab still reaches it and then it shows).
    pub fn concealed(mut self, on: bool) -> Self {
        self.concealed = on;
        self
    }
}

/// The `.gm-check` box: 20 px, radius 6, the hairline when off (or the danger one), the ink with a
/// tick or a dash when on / «some», and the focus ring.
fn draw_box(state: CheckState, invalid: bool, ring: bool) -> gpui::Div {
    let filled = state != CheckState::Off;
    let mut boxed = div()
        .relative()
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .size(px(BOX))
        .rounded(px(6.))
        .bg(color(if filled { tokens::GM_INK } else { tokens::GM_CHIP_FILL_HOVER }));
    if !filled || invalid {
        let line = if invalid { tokens::GM_STATUS_DANGER } else { tokens::GM_CHIP_FILL_ON };
        boxed = boxed.child(div().absolute().top_0().left_0().size_full().rounded(px(6.)).border_1().border_color(color(line)));
    }
    match state {
        CheckState::On => boxed = boxed.child(Icon::new(IconKind::Check).size(12.8).color(tokens::GM_INK_INVERSE)),
        CheckState::Some => boxed = boxed.child(Icon::new(IconKind::Dash).size(12.8).color(tokens::GM_INK_INVERSE)),
        CheckState::Off => {}
    }
    if ring {
        boxed = boxed.child(kit::focus_ring_el(6.));
    }
    boxed
}

impl RenderOnce for Check {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        if self.mark {
            return div()
                .id(self.test_id.clone())
                .relative()
                .flex_none()
                .child(draw_box(self.state, self.invalid, false))
                .child(registry::overlay(Meta::new(self.test_id, Role::CheckMark).label(self.label)))
                .into_any_element();
        }
        let focus = focus_handle(&self.test_id, self.tab_index, window, cx);
        let ring = !self.disabled && kit::focus_visible(&focus, window);
        let boxed = draw_box(self.state, self.invalid, ring);
        let toggled = match self.state {
            CheckState::Off => gpui::Toggled::False,
            CheckState::On => gpui::Toggled::True,
            CheckState::Some => gpui::Toggled::Mixed,
        };
        let mut el = div()
            .id(self.test_id.clone())
            .accessibility_id(self.test_id.clone())
            .role(gpui::Role::CheckBox)
            .aria_label(self.label.clone())
            .aria_toggled(toggled)
            .track_focus(&focus)
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .font(ui_font())
            .text_color(color(tokens::GM_INK));
        el = if self.visible_label {
            el.gap(px(tokens::GM_SPACE_SM))
                .min_h(px(36.))
                .child(boxed)
                .child(div().text_size(px(16.)).line_height(lh(16.)).whitespace_nowrap().child(self.label.clone()))
        } else {
            // 24 px to hit, the box where a 20 px one would be
            el.p(px(2.)).m(px(-2.)).child(boxed)
        };
        if self.concealed && !focus.is_focused(window) {
            el = el.opacity(0.0);
        }
        if self.disabled {
            el = el.opacity(0.5);
        } else if let Some(f) = self.on_change.clone() {
            let next = self.state.next();
            el = el.cursor_pointer().on_click(move |e: &ClickEvent, w, cx| {
                if matches!(e, ClickEvent::Keyboard(k) if k.button == KeyboardButton::Enter) {
                    return;
                }
                f(next, w, cx);
            });
        }
        el.child(registry::overlay(Meta::new(self.test_id, Role::Check).tab(self.tab_index, &focus).label(self.label).enabled(!self.disabled)))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn some_goes_to_on_and_on_to_off() {
        assert_eq!(CheckState::Some.next(), CheckState::On);
        assert_eq!(CheckState::On.next(), CheckState::Off);
        assert_eq!(CheckState::Off.next(), CheckState::On);
    }
}
