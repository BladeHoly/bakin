//! Inline pieces of text (glass-midas `inline.css`): Link (`.gm-link`, a button that looks like a
//! link: underlined, a thicker line on hover, the focus ring), CodeInline (`.gm-code-inline`) and
//! Kbd (`.gm-kbd`, a key: the same box with a line under it). Code and keys are 0.82 em of the
//! monospaced font on `--gm-chip-fill`, radius 6.

use std::rc::Rc;

use gpui::{div, prelude::*, px, App, ClickEvent, IntoElement, RenderOnce, SharedString, Window};

use super::log::mono_font;
use super::kit::{self, lh, lh_factor};
use super::{focus_handle, ui_font};
use crate::registry::{self, Meta, Role};
use crate::{color, tokens};

type OnClick = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// The text size these sit in (the web page's 16 px); code and keys are 0.82 of it.
pub const TEXT: f32 = 16.0;

#[derive(IntoElement)]
pub struct Link {
    test_id: SharedString,
    tab_index: isize,
    text: SharedString,
    size: f32,
    on_click: Option<OnClick>,
}

impl Link {
    pub fn new(test_id: impl Into<SharedString>, tab_index: isize, text: impl Into<SharedString>) -> Self {
        Self { test_id: test_id.into(), tab_index, text: text.into(), size: TEXT, on_click: None }
    }
    /// The size of the text around it.
    pub fn size(mut self, px: f32) -> Self {
        self.size = px;
        self
    }
    pub fn on_click(mut self, f: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(f));
        self
    }
}

impl RenderOnce for Link {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let focus = focus_handle(&self.test_id, self.tab_index, window, cx);
        let ring = kit::focus_visible(&focus, window);
        let line = lh(self.size);
        // a 24 px hit area around one line of text, without moving the line (DESIGN §2)
        let pad = ((tokens::HIT_MIN - f32::from(line)) / 2.0).max(0.0);
        let mut el = div()
            .id(self.test_id.clone())
            .accessibility_id(self.test_id.clone())
            .role(gpui::Role::Link)
            .aria_label(self.text.clone())
            .track_focus(&focus)
            .relative()
            .flex_none()
            .py(px(pad))
            .my(px(-pad))
            .font(ui_font())
            .text_size(px(self.size))
            .line_height(line)
            .cursor_pointer()
            .child(
                div()
                    .relative()
                    .rounded(px(2.))
                    .underline()
                    .text_decoration_1()
                    .when(ring, |d| d.child(kit::focus_ring_el(2.)))
                    .child(self.text.clone()),
            )
            .hover(|s| s.text_decoration_2());
        if let Some(f) = self.on_click {
            el = el.on_click(move |e, w, cx| f(e, w, cx));
        }
        el.child(registry::overlay(Meta::new(self.test_id, Role::Link).tab(self.tab_index, &focus).label(self.text)))
    }
}

fn mono_box(text: SharedString, size: f32) -> gpui::Div {
    let fs = size * 0.82;
    div()
        .relative()
        .flex_none()
        .px(px(fs * 0.4))
        .py(px(fs * 0.1))
        .rounded(px(6.))
        .bg(color(tokens::GM_CHIP_FILL))
        .text_color(color(tokens::GM_INK))
        .font(mono_font())
        .text_size(px(fs))
        .line_height(lh_factor(fs, 1.4))
        .whitespace_nowrap()
        .child(text)
}

#[derive(IntoElement)]
pub struct CodeInline {
    test_id: SharedString,
    text: SharedString,
    size: f32,
}

impl CodeInline {
    pub fn new(test_id: impl Into<SharedString>, text: impl Into<SharedString>) -> Self {
        Self { test_id: test_id.into(), text: text.into(), size: TEXT }
    }
    pub fn size(mut self, px: f32) -> Self {
        self.size = px;
        self
    }
}

impl RenderOnce for CodeInline {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        mono_box(self.text.clone(), self.size)
            .id(self.test_id.clone())
            .accessibility_id(self.test_id.clone())
            .role(gpui::Role::Code)
            .child(registry::overlay(Meta::new(self.test_id, Role::Region).label(self.text)))
    }
}

#[derive(IntoElement)]
pub struct Kbd {
    test_id: SharedString,
    keys: SharedString,
    size: f32,
}

impl Kbd {
    pub fn new(test_id: impl Into<SharedString>, keys: impl Into<SharedString>) -> Self {
        Self { test_id: test_id.into(), keys: keys.into(), size: TEXT }
    }
    pub fn size(mut self, px: f32) -> Self {
        self.size = px;
        self
    }
}

impl RenderOnce for Kbd {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        mono_box(self.keys.clone(), self.size)
            .id(self.test_id.clone())
            .accessibility_id(self.test_id.clone())
            .aria_label(self.keys.clone())
            // inset 0 -1px 0 (ink 22 %): the key's edge
            .child(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .bottom_0()
                    .h(px(6.))
                    .rounded_b(px(6.))
                    .border_b_1()
                    .border_color(color(kit::mix(tokens::GM_INK, 0.22))),
            )
            .child(registry::overlay(Meta::new(self.test_id, Role::Region).label(self.keys)))
    }
}
