//! TitleBar: Bakin's own (the window is frameless). The drag area and the three caption buttons
//! are window-control areas: Windows hit-tests them as `HTCAPTION`, `HTMINBUTTON`, `HTMAXBUTTON`
//! (that's what shows Windows 11's snap layouts) and `HTCLOSE` (Z1: 5/5). Double click maximizes,
//! the system menu (Alt+Space) works: Windows does all of it. They're not tab stops, like any
//! window's caption buttons; the keyboard has Alt+Space and Alt+F4.

use gpui::{div, prelude::*, px, App, IntoElement, RenderOnce, SharedString, Window, WindowControlArea};

use super::ui_font;
use crate::registry::{self, Meta, Role};
use crate::{color, tokens};

/// The title bar's height (logical px).
pub const TITLEBAR_H: f32 = 36.0;
/// A caption button's width (Windows' own: 46 px).
pub const CAPTION_W: f32 = 46.0;

#[derive(IntoElement)]
pub struct TitleBar {
    title: SharedString,
}

impl TitleBar {
    pub fn new(title: impl Into<SharedString>) -> Self {
        Self { title: title.into() }
    }
}

fn caption(id: &'static str, glyph: &'static str, label: &'static str, area: WindowControlArea, hover: u32) -> impl IntoElement {
    div()
        .id(id)
        .accessibility_id(id)
        .aria_label(label)
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .w(px(CAPTION_W))
        .h(px(TITLEBAR_H))
        .text_size(px(tokens::FS_12))
        .text_color(color(tokens::C_INK_SOFT))
        .hover(move |s| s.bg(color(hover)).text_color(color(tokens::C_WHITE)))
        .window_control_area(area)
        .child(glyph)
        .child(registry::overlay(Meta::new(id, Role::Caption).label(label)))
}

impl RenderOnce for TitleBar {
    fn render(self, window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let max_glyph = if window.is_maximized() { "❐" } else { "☐" };
        let max_label = if window.is_maximized() { "Restaurar" } else { "Maximizar" };
        div()
            .flex()
            .flex_none()
            .flex_row()
            .w_full()
            .h(px(TITLEBAR_H))
            .font(ui_font())
            .child(
                div()
                    .id("titlebar-drag")
                    .relative()
                    .flex_1()
                    .h_full()
                    .flex()
                    .items_center()
                    .pl(px(tokens::SP_16))
                    .text_size(px(tokens::FS_12))
                    .text_color(color(tokens::C_INK_DIM))
                    .window_control_area(WindowControlArea::Drag)
                    .child(self.title.clone())
                    .child(registry::overlay(Meta::new("titlebar-drag", Role::Caption).label(self.title))),
            )
            .child(caption("titlebar-min", "—", "Minimizar", WindowControlArea::Min, tokens::C_FILL_3))
            .child(caption("titlebar-max", max_glyph, max_label, WindowControlArea::Max, tokens::C_FILL_3))
            .child(caption("titlebar-close", "✕", "Cerrar", WindowControlArea::Close, tokens::C_CLOSE))
    }
}
