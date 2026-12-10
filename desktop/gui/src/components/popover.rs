//! Popover (glass-midas `gm-popover`): frosted glass that floats next to the button that opened
//! it, 8 px under it and centered on it (gm-popover's `anchorTo`), `0.75rem` of padding, radius
//! 18, rim and lift. Escape or a click outside closes it ([`Popover::on_dismiss`]); when it opens,
//! focus moves into it (so Escape reaches it) and the owner puts focus back on the button.
//!
//! The owner draws it inside a `relative()` box around the button:
//! `div().relative().child(button).when(open, |d| d.child(Popover::new(..)...))`.

use std::rc::Rc;

use gpui::{
    anchored, deferred, div, prelude::*, px, AnyElement, App, IntoElement, KeyDownEvent, MouseButton, ParentElement,
    RenderOnce, SharedString, Window,
};

use super::kit::{self, frost_layers};
use super::{lift, ui_font};
use crate::registry::{self, Meta, Role};
use crate::{color, tokens};

type Action = Rc<dyn Fn(&mut Window, &mut App)>;

pub const GAP: f32 = 8.0;
pub const RADIUS: f32 = 18.0;

#[derive(IntoElement)]
pub struct Popover {
    test_id: SharedString,
    label: SharedString,
    children: Vec<AnyElement>,
    on_dismiss: Option<Action>,
    padding: f32,
}

impl Popover {
    /// `label` names it ("Color").
    pub fn new(test_id: impl Into<SharedString>, label: impl Into<SharedString>) -> Self {
        Self { test_id: test_id.into(), label: label.into(), children: Vec::new(), on_dismiss: None, padding: 12.0 }
    }
    pub fn on_dismiss(mut self, f: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_dismiss = Some(Rc::new(f));
        self
    }
    /// Padding inside (12 by default; a menu-like list uses 4.8).
    pub fn padding(mut self, p: f32) -> Self {
        self.padding = p;
        self
    }
}

impl ParentElement for Popover {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements)
    }
}

impl RenderOnce for Popover {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let focus = super::focus_handle(&self.test_id, 0, window, cx).tab_stop(false);
        let opened = kit::keyed(&self.test_id, "opened", window, cx, || false);
        if !*opened.read(cx) {
            opened.update(cx, |o, _| *o = true);
            let f = focus.clone();
            window.defer(cx, move |w, cx| {
                if !f.contains_focused(w, cx) {
                    f.focus(w, cx);
                }
            });
        }
        // centered on the anchor: half of the panel's width (from the last frame) to the left; the
        // first frame it isn't known, so the panel waits invisible (as gm-popover does)
        let width = registry::find(window, &self.test_id).map(|n| n.bounds.size.width);
        let dismiss_key = self.on_dismiss.clone();
        let dismiss_out = self.on_dismiss.clone();
        let panel = div()
            .id(self.test_id.clone())
            .accessibility_id(self.test_id.clone())
            .role(gpui::Role::Dialog)
            .aria_label(self.label.clone())
            .track_focus(&focus)
            .relative()
            .mt(px(GAP))
            .when_some(width, |d, w| d.left(-w / 2.0))
            .when(width.is_none(), |d| d.opacity(0.))
            .rounded(px(RADIUS))
            .shadow(lift())
            .occlude()
            .font(ui_font())
            .text_color(color(tokens::GM_INK))
            .on_key_down(move |e: &KeyDownEvent, w, cx| {
                if kit::key(e) == "escape" {
                    cx.stop_propagation();
                    if let Some(f) = &dismiss_key {
                        f(w, cx);
                    }
                }
            })
            .on_mouse_down(MouseButton::Left, kit::stop)
            .on_mouse_down_out(move |_, w, cx| {
                if let Some(f) = &dismiss_out {
                    f(w, cx);
                }
            })
            .child(super::menu::Backing(RADIUS))
            .children(frost_layers(RADIUS))
            .child(div().relative().flex().flex_col().p(px(self.padding)).children(self.children))
            .child(registry::overlay(Meta::new(self.test_id.clone(), Role::Popover).label(self.label)));
        div()
            .absolute()
            .left_0()
            .right_0()
            .top(gpui::relative(1.))
            .flex()
            .justify_center()
            .child(div().w(px(0.)).child(deferred(anchored().snap_to_window().child(panel)).with_priority(1)))
    }
}
