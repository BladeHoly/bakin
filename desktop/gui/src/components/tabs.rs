//! Tabs (glass-midas `gm-tabs`' `.gm-tablist`): tabs on a glass pill (`--gm-tint-light`, rim,
//! lift), 2 px apart, 4 px in; the selected one on a droplet (`--gm-highlight-glow` + rim) in the
//! ink, the rest muted. 0.875 rem, `0.4rem 0.95rem` of padding.
//!
//! Keyboard like gm-tabs: ←/→ select the previous/next tab (wrapping) and move focus to it, Home
//! and End the first and last. Each tab is also a tab stop (`<test_id>-<value>`, `tab_index + i`),
//! like [`super::Segmented`]. The owner keeps the value and shows the panel.

use std::rc::Rc;

use gpui::{div, prelude::*, px, App, FocusHandle, IntoElement, KeyDownEvent, RenderOnce, SharedString, Window};

use super::kit::{self, lh};
use super::{focus_handle, lift, ui_font, RIM};
use crate::registry::{self, Meta, Role};
use crate::{color, tokens};

type OnChange = Rc<dyn Fn(&SharedString, &mut Window, &mut App)>;

pub const TEXT: f32 = 14.0;

#[derive(IntoElement)]
pub struct Tabs {
    test_id: SharedString,
    tab_index: isize,
    label: SharedString,
    tabs: Vec<(SharedString, SharedString)>,
    value: SharedString,
    on_change: Option<OnChange>,
}

impl Tabs {
    /// `tabs` = (value, text); `label` names the list ("Secciones").
    pub fn new(
        test_id: impl Into<SharedString>,
        tab_index: isize,
        label: impl Into<SharedString>,
        tabs: impl IntoIterator<Item = (SharedString, SharedString)>,
        value: impl Into<SharedString>,
    ) -> Self {
        Self { test_id: test_id.into(), tab_index, label: label.into(), tabs: tabs.into_iter().collect(), value: value.into(), on_change: None }
    }
    pub fn on_change(mut self, f: impl Fn(&SharedString, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(f));
        self
    }
    pub fn tab_id(test_id: &str, value: &str) -> SharedString {
        format!("{test_id}-{value}").into()
    }
}

/// Where an arrow key goes from tab `i` of `n` (wrapping, as gm-tabs and gm-segmented do).
pub fn arrow_target(key: &str, i: usize, n: usize) -> Option<usize> {
    if n == 0 {
        return None;
    }
    match key {
        "right" | "down" => Some((i + 1) % n),
        "left" | "up" => Some((i + n - 1) % n),
        "home" => Some(0),
        "end" => Some(n - 1),
        _ => None,
    }
}

impl RenderOnce for Tabs {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let values: Rc<Vec<SharedString>> = Rc::new(self.tabs.iter().map(|(v, _)| v.clone()).collect());
        let handles: Rc<Vec<FocusHandle>> = Rc::new(
            self.tabs
                .iter()
                .enumerate()
                .map(|(i, (v, _))| focus_handle(&Tabs::tab_id(&self.test_id, v), self.tab_index + i as isize, window, cx))
                .collect(),
        );
        let mut list = div()
            .id(self.test_id.clone())
            .accessibility_id(self.test_id.clone())
            .role(gpui::Role::TabList)
            .aria_label(self.label.clone())
            .relative()
            .flex()
            .flex_none()
            .gap(px(tokens::SP_2))
            .p(px(tokens::SP_4))
            .rounded(px(tokens::R_PILL))
            .bg(color(tokens::GM_TINT_LIGHT))
            .shadow(lift())
            .child(div().absolute().top_0().left_0().size_full().rounded(px(tokens::R_PILL)).border_1().border_color(color(RIM)));
        for (i, (value, text)) in self.tabs.iter().enumerate() {
            let id = Tabs::tab_id(&self.test_id, value);
            let tab = self.tab_index + i as isize;
            let focus = handles[i].clone();
            let on = *value == self.value;
            let ring = kit::focus_visible(&focus, window);
            let mut el = div()
                .id(id.clone())
                .accessibility_id(id.clone())
                .role(gpui::Role::Tab)
                .aria_label(text.clone())
                .aria_selected(on)
                .track_focus(&focus)
                .relative()
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .min_h(px(tokens::HIT_MIN))
                .px(px(TEXT * 0.95 / 0.875))
                .py(px(6.4))
                .rounded(px(tokens::R_PILL))
                .font(ui_font())
                .text_size(px(TEXT))
                .line_height(lh(TEXT))
                .whitespace_nowrap()
                .text_color(color(if on { tokens::GM_INK } else { tokens::GM_INK_MUTED }))
                .cursor_pointer()
                .when(on, |d| d.child(kit::droplet(tokens::R_PILL, Some(tokens::GM_HIGHLIGHT_GLOW))))
                .child(div().relative().child(text.clone()))
                .when(ring, |d| d.child(kit::focus_ring_el(tokens::R_PILL)));
            if let Some(f) = self.on_change.clone() {
                let v = value.clone();
                let f2 = f.clone();
                el = el.on_click(move |_, w, cx| f(&v, w, cx));
                let values = values.clone();
                let handles = handles.clone();
                el = el.on_key_down(move |e: &KeyDownEvent, w, cx| {
                    if kit::modified(e) {
                        return;
                    }
                    if let Some(t) = arrow_target(kit::key(e), i, values.len()) {
                        cx.stop_propagation();
                        handles[t].focus(w, cx);
                        f2(&values[t], w, cx);
                    }
                });
            }
            list = list.child(el.child(registry::overlay(Meta::new(id, Role::Tab).tab(tab, &focus).label(text.clone()))));
        }
        list.child(registry::overlay(Meta::new(self.test_id, Role::Region).label(self.label)))
    }
}

#[cfg(test)]
mod tests {
    use super::arrow_target;

    #[test]
    fn arrows_wrap_and_home_end_jump() {
        assert_eq!(arrow_target("right", 2, 3), Some(0));
        assert_eq!(arrow_target("left", 0, 3), Some(2));
        assert_eq!(arrow_target("end", 0, 3), Some(2));
        assert_eq!(arrow_target("home", 2, 3), Some(0));
        assert_eq!(arrow_target("enter", 1, 3), None);
    }
}
