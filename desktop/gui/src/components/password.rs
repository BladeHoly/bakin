//! PasswordField: a [`TextField`](super::TextField) whose text is masked (`type=password`), with
//! a button at its end that shows it while you check what you typed («Mostrar la clave» /
//! «Ocultar la clave»). The Wallhaven API key. The web field has no such button (a finding of
//! the 1.0 checklist: you can't check a pasted key); the text is masked again whenever the field
//! is drawn hidden, and the owner never keeps the text after saving it.
//!
//! The owner makes the state with `InputState::new(..).masked(true)` and keeps `revealed`.

use std::rc::Rc;

use gpui::{div, prelude::*, px, App, Entity, Focusable, IntoElement, RenderOnce, SharedString, Window};
use gpui_kit::component::input::{Input, InputState};

use super::icon::IconKind;
use super::{kit, ui_font, IconButton};
use crate::registry::{self, Meta, Role};
use crate::{color, tokens};

type OnReveal = Rc<dyn Fn(bool, &mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct PasswordField {
    test_id: SharedString,
    tab_index: isize,
    label: SharedString,
    state: Entity<InputState>,
    revealed: bool,
    on_reveal: Option<OnReveal>,
}

impl PasswordField {
    /// Tab stops: the field at `tab_index`, the eye after it.
    pub fn new(test_id: impl Into<SharedString>, tab_index: isize, label: impl Into<SharedString>, state: &Entity<InputState>) -> Self {
        Self { test_id: test_id.into(), tab_index, label: label.into(), state: state.clone(), revealed: false, on_reveal: None }
    }
    /// Shown as plain text.
    pub fn revealed(mut self, on: bool) -> Self {
        self.revealed = on;
        self
    }
    pub fn on_reveal(mut self, f: impl Fn(bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_reveal = Some(Rc::new(f));
        self
    }
    /// The eye's test id.
    pub fn eye_id(test_id: &str) -> SharedString {
        format!("{test_id}-reveal").into()
    }
}

impl RenderOnce for PasswordField {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        // mask or unmask the text when it changes (only then: set_masked re-lays the text)
        let masked = !self.revealed;
        let applied = kit::keyed(&self.test_id, "masked", window, cx, || None::<bool>);
        if *applied.read(cx) != Some(masked) {
            applied.update(cx, |a, _| *a = Some(masked));
            self.state.update(cx, |s, cx| s.set_masked(masked, window, cx));
        }
        let focus = self.state.read(cx).focus_handle(cx).tab_index(self.tab_index).tab_stop(true);
        let focused = focus.is_focused(window);
        let eye = IconButton::new(
            PasswordField::eye_id(&self.test_id),
            self.tab_index + 1,
            if self.revealed { IconKind::EyeOff } else { IconKind::Eye },
            if self.revealed { "Ocultar la clave" } else { "Mostrar la clave" },
        )
        .size(tokens::HIT)
        .icon_size(17.0);
        let eye = match self.on_reveal.clone() {
            Some(f) => {
                let next = !self.revealed;
                eye.on_click(move |_, w, cx| f(next, w, cx))
            }
            None => eye,
        };
        div()
            .id(self.test_id.clone())
            .accessibility_id(self.test_id.clone())
            .relative()
            .flex()
            .items_center()
            .gap(px(tokens::SP_4))
            .min_h(px(tokens::HIT + tokens::SP_8 + tokens::SP_4))
            .pl(px(tokens::SP_12))
            .pr(px(tokens::SP_4))
            .rounded(px(tokens::GM_RADIUS_SM))
            .bg(color(if focused { tokens::GM_CHIP_FILL_HOVER } else { tokens::GM_CHIP_FILL }))
            .hover(|s| s.bg(color(tokens::GM_CHIP_FILL_HOVER)))
            .when(focused, |d| d.child(kit::focus_ring_el(tokens::GM_RADIUS_SM)))
            .font(ui_font())
            .text_size(px(tokens::FS_14))
            .text_color(color(tokens::GM_INK))
            // the field's registry entry first: the eye, drawn after it, keeps its own hand
            .child(registry::overlay(Meta::new(self.test_id.clone(), Role::Input).tab(self.tab_index, &focus).label(self.label.clone())))
            .child(
                div().flex_1().min_w(px(0.)).child(
                    Input::new(&self.state)
                        .id(SharedString::from(format!("{}-edit", self.test_id)))
                        .appearance(false)
                        .tab_index(self.tab_index)
                        .w_full(),
                ),
            )
            .child(eye)
    }
}
