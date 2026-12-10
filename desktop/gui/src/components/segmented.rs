//! Segmented (glass-midas `gm-segmented`): one choice among a few, the chosen one on a droplet.
//! Each segment is a tab stop (`tab_index`, `tab_index + 1`, ...) with id `<test_id>-<value>`.

use std::rc::Rc;

use gpui::{div, prelude::*, px, App, IntoElement, RenderOnce, SharedString, Window};

use super::kit::{self, frost_layers, lh};
use super::{focus_handle, lift, ui_font};
use crate::registry::{self, Meta, Role};
use crate::{color, tokens};

type OnChange = Rc<dyn Fn(&SharedString, &mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct Segmented {
    test_id: SharedString,
    tab_index: isize,
    options: Vec<(SharedString, SharedString)>,
    value: SharedString,
    label: SharedString,
    compact: bool,
    on_change: Option<OnChange>,
}

impl Segmented {
    /// `options` = (value, text); `label` names the group for screen readers ("Vista").
    pub fn new(
        test_id: impl Into<SharedString>,
        tab_index: isize,
        label: impl Into<SharedString>,
        options: impl IntoIterator<Item = (SharedString, SharedString)>,
        value: impl Into<SharedString>,
    ) -> Self {
        Self {
            test_id: test_id.into(),
            tab_index,
            options: options.into_iter().collect(),
            value: value.into(),
            label: label.into(),
            compact: false,
            on_change: None,
        }
    }

    /// Smaller segments: 12 px to the sides, 13 px text (`.lib-filters .gm-segment`).
    pub fn compact(mut self) -> Self {
        self.compact = true;
        self
    }

    pub fn on_change(mut self, f: impl Fn(&SharedString, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(f));
        self
    }

    /// The test id of one segment.
    pub fn segment_id(test_id: &str, value: &str) -> SharedString {
        format!("{test_id}-{value}").into()
    }
}

impl RenderOnce for Segmented {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let mut row = div()
            .id(self.test_id.clone())
            .accessibility_id(self.test_id.clone())
            .role(gpui::Role::RadioGroup)
            .aria_label(self.label.clone())
            .relative()
            .flex()
            .flex_none()
            .gap(px(tokens::SP_2))
            .p(px(tokens::SP_4))
            .rounded(px(tokens::R_PILL))
            .shadow(lift())
            // gm-segmented material="frost" (Bakin's view switch): the frost, its tint and the rim
            .children(frost_layers(tokens::R_PILL));
        for (i, (value, text)) in self.options.iter().enumerate() {
            let id = Segmented::segment_id(&self.test_id, value);
            let tab = self.tab_index + i as isize;
            let focus = focus_handle(&id, tab, window, cx);
            let on = *value == self.value;
            let mut seg = div()
                .id(id.clone())
                .accessibility_id(id.clone())
                .role(gpui::Role::RadioButton)
                .aria_label(text.clone())
                .track_focus(&focus)
                .relative()
                .flex()
                .items_center()
                .justify_center()
                .min_h(px(tokens::HIT_MIN))
                .px(px(if self.compact { tokens::SP_12 } else { tokens::SP_16 }))
                // .gm-segment: 0.45rem of padding over and under (app.css sets the sides)
                .py(px(7.2))
                .rounded(px(tokens::R_PILL))
                .font(ui_font())
                .text_size(px(if self.compact { tokens::FS_13 } else { tokens::FS_14 }))
                .line_height(lh(if self.compact { tokens::FS_13 } else { tokens::FS_14 }))
                .whitespace_nowrap()
                .text_color(color(if on { tokens::GM_INK } else { tokens::GM_INK_MUTED }))
                // the droplet: an overlay, so the chosen one isn't 2 px bigger
                .when(on, |d| d.child(kit::droplet(tokens::R_PILL, Some(tokens::GM_HIGHLIGHT_GLOW))))
                .cursor_pointer()
                .child(div().relative().child(text.clone()))
                .when(kit::focus_visible(&focus, window), |d| d.child(kit::focus_ring_el(tokens::R_PILL)));
            if let Some(f) = self.on_change.clone() {
                let v = value.clone();
                seg = seg.on_click(move |_, w, cx| f(&v, w, cx));
            }
            row = row.child(seg.child(registry::overlay(Meta::new(id, Role::Segment).tab(tab, &focus).label(text.clone()))));
        }
        row.child(registry::overlay(Meta::new(self.test_id, Role::Segmented).label(self.label)))
    }
}
