//! TextField: gpui-kit's `Input` (IME, dead keys, selection, clipboard: Z5) in glass-midas'
//! `.gm-input` look: a light fill inside glass, radius `--gm-radius-sm`, the focus ring on the one
//! being typed in. The view owns the `InputState`; this only draws it.

use gpui::{div, prelude::*, px, App, Entity, Focusable, IntoElement, RenderOnce, SharedString, Window};
use gpui_kit::component::input::{Input, InputState};

use super::ui_font;
use crate::registry::{self, Meta, Role};
use crate::{color, tokens};

#[derive(IntoElement)]
pub struct TextField {
    test_id: SharedString,
    tab_index: isize,
    state: Entity<InputState>,
    label: SharedString,
}

impl TextField {
    /// `label` is the accessible name ("Buscar en la biblioteca").
    pub fn new(test_id: impl Into<SharedString>, tab_index: isize, label: impl Into<SharedString>, state: &Entity<InputState>) -> Self {
        Self { test_id: test_id.into(), tab_index, state: state.clone(), label: label.into() }
    }
}

impl RenderOnce for TextField {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        // gpui-kit 0.9.0 stores Input::tab_index but never applies it: set it on the handle
        let focus = self.state.read(cx).focus_handle(cx).tab_index(self.tab_index).tab_stop(true);
        let focused = focus.is_focused(window);
        div()
            .id(self.test_id.clone())
            .accessibility_id(self.test_id.clone())
            .relative()
            .flex()
            .items_center()
            .min_h(px(tokens::HIT + tokens::SP_8 + tokens::SP_4))
            .px(px(tokens::SP_12))
            .rounded(px(tokens::GM_RADIUS_SM))
            .bg(color(if focused { tokens::GM_CHIP_FILL_HOVER } else { tokens::GM_CHIP_FILL }))
            .hover(|s| s.bg(color(tokens::GM_CHIP_FILL_HOVER)))
            .when(focused, |d| d.child(super::kit::focus_ring_el(tokens::GM_RADIUS_SM)))
            .font(ui_font())
            .text_size(px(tokens::FS_14))
            .text_color(color(tokens::GM_INK))
            .child(
                Input::new(&self.state)
                    .id(SharedString::from(format!("{}-edit", self.test_id)))
                    // the name a screen reader says (B6, QA C596): the same as the probe's
                    .aria_label(self.label.clone())
                    .appearance(false)
                    .tab_index(self.tab_index)
                    .w_full(),
            )
            .child(registry::overlay(Meta::new(self.test_id, Role::Input).tab(self.tab_index, &focus).label(self.label)))
    }
}
