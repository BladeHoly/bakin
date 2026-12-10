//! A disclosure («Ver el registro», `<details class="activity dl-log">`): closed, a quiet 13 px
//! muted line, 2rem tall, with a ▸; open, the ▸ turns down and what it holds shows in a faint
//! rounded panel (`--c-fill-1`, radius 16, 8/16/16 padding). Enter or Space toggles it, like a
//! `<summary>`.

use std::rc::Rc;

use gpui::{div, prelude::*, px, AnyElement, App, IntoElement, ParentElement, RenderOnce, SharedString, Window};

use crate::components::focus_handle;
use crate::registry::{self, Meta, Role};
use crate::{color, tokens};

type OnToggle = Rc<dyn Fn(bool, &mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct Disclosure {
    test_id: SharedString,
    tab_index: isize,
    summary: SharedString,
    open: bool,
    on_toggle: Option<OnToggle>,
    children: Vec<AnyElement>,
}

impl Disclosure {
    pub fn new(test_id: impl Into<SharedString>, tab_index: isize, summary: impl Into<SharedString>, open: bool) -> Self {
        Self { test_id: test_id.into(), tab_index, summary: summary.into(), open, on_toggle: None, children: Vec::new() }
    }
    pub fn on_toggle(mut self, f: impl Fn(bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_toggle = Some(Rc::new(f));
        self
    }
    pub fn summary_id(test_id: &str) -> SharedString {
        format!("{test_id}-summary").into()
    }
}

impl ParentElement for Disclosure {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements)
    }
}

impl RenderOnce for Disclosure {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let sid = Disclosure::summary_id(&self.test_id);
        let focus = focus_handle(&sid, self.tab_index, window, cx);
        let ring = crate::components::kit::focus_visible(&focus, window);
        let open = self.open;
        let mut summary = div()
            .id(sid.clone())
            .accessibility_id(sid.clone())
            .role(gpui::Role::Button)
            .aria_label(self.summary.clone())
            .aria_expanded(open)
            .track_focus(&focus)
            .relative()
            .flex()
            .items_center()
            .gap(px(tokens::SP_4))
            .min_h(px(tokens::HIT))
            .rounded(px(tokens::R_8))
            .text_size(px(tokens::FS_13))
            .text_color(color(tokens::GM_INK_MUTED))
            .hover(|s| s.text_color(color(tokens::GM_INK)))
            .child(self.summary.clone())
            .child(if open { "▾" } else { "▸" })
            .when(ring, |d| d.child(crate::components::kit::focus_ring_el(tokens::R_8)));
        if let Some(f) = self.on_toggle.clone() {
            summary = summary.on_click(move |_, w, cx| f(!open, w, cx));
        }
        let summary = summary.child(registry::overlay(Meta::new(sid, Role::Button).tab(self.tab_index, &focus).label(self.summary)));
        div()
            .id(self.test_id.clone())
            .relative()
            .flex()
            .flex_col()
            .px(px(tokens::SP_16))
            .rounded(px(tokens::R_16))
            .when(open, |d| d.pt(px(tokens::SP_8)).pb(px(tokens::SP_16)).bg(color(tokens::C_FILL_1)))
            .child(summary)
            .when(open, |d| d.child(div().mt(px(tokens::SP_12)).flex().flex_col().gap(px(tokens::SP_8)).children(self.children)))
    }
}
