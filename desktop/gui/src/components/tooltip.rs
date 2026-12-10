//! Tooltip: what the web's `title` hints become. A small dark label (Bakin's own `.pl-hover`, the
//! player's time under the pointer: `--c-shade-4`, white, 12 px, radius 8), shown by GPUI after
//! the usual hover delay next to the pointer, gone when it leaves. Text only, one line.
//!
//! `div().id(..).tooltip(hint("Más acciones"))` on anything with an id; [`IconButton`] does it for
//! its label. The web's tooltip is Windows'/WebView2's own and can't be screenshotted headless:
//! the comparison is with `.pl-hover`, the label Bakin itself draws (RESULTS.md).
//!
//! [`IconButton`]: super::IconButton

use gpui::{div, prelude::*, px, AnyView, App, Context, IntoElement, Render, SharedString, Window};

use super::kit::lh;
use super::ui_font;
use crate::{color, tokens};

/// The label itself (also the slider's value over the pointer).
pub fn bubble(text: SharedString) -> gpui::Div {
    div()
        .flex_none()
        .px(px(tokens::SP_6))
        .py(px(tokens::SP_2))
        .rounded(px(tokens::R_8))
        .bg(color(tokens::C_SHADE_4))
        .text_color(color(tokens::C_WHITE))
        .font(ui_font())
        .text_size(px(tokens::FS_12))
        .line_height(lh(tokens::FS_12))
        .whitespace_nowrap()
        .child(text)
}

/// The view GPUI shows as a tooltip.
pub struct Tooltip {
    text: SharedString,
}

impl Tooltip {
    pub fn new(text: impl Into<SharedString>) -> Self {
        Self { text: text.into() }
    }
    pub fn text(&self) -> &SharedString {
        &self.text
    }
}

impl Render for Tooltip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        // a little room from the pointer, as Windows leaves it
        div().pl(px(tokens::SP_10)).pt(px(tokens::SP_16 + tokens::SP_4)).child(bubble(self.text.clone()))
    }
}

/// A `title` hint for `.tooltip(...)`.
pub fn hint(text: impl Into<SharedString>) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    let text: SharedString = text.into();
    move |_, cx| cx.new(|_| Tooltip::new(text.clone())).into()
}
