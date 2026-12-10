//! Label: one line of text that never overflows its box: it ends in «…» and the registry marks
//! it `clipped` (measured with the real text layout against its bounds, every frame). When the
//! last frame cut it, the full text goes in a tooltip (DESIGN §4).

use gpui::{div, prelude::*, px, App, FontWeight, IntoElement, RenderOnce, SharedString, Window};

use super::{ui_font, ui_font_weight};
use crate::registry::{self, Meta, Role};
use crate::{color, tokens};

#[derive(IntoElement)]
pub struct Label {
    test_id: SharedString,
    text: SharedString,
    size: f32,
    color: u32,
    weight: FontWeight,
    wrap: bool,
    style: gpui::StyleRefinement,
}

impl Label {
    pub fn new(test_id: impl Into<SharedString>, text: impl Into<SharedString>) -> Self {
        Self {
            test_id: test_id.into(),
            text: text.into(),
            size: tokens::FS_13,
            color: tokens::GM_INK,
            weight: FontWeight::NORMAL,
            wrap: false,
            style: Default::default(),
        }
    }
    /// Size in px (a `FS_*` token).
    pub fn size(mut self, px: f32) -> Self {
        self.size = px;
        self
    }
    pub fn muted(mut self) -> Self {
        self.color = tokens::GM_INK_MUTED;
        self
    }
    pub fn weight(mut self, w: FontWeight) -> Self {
        self.weight = w;
        self
    }
    /// A paragraph instead of one line: it wraps to its box and is never cut (a dialog's text: a
    /// long file name, a sentence that doesn't fit, C774).
    pub fn wrap(mut self) -> Self {
        self.wrap = true;
        self
    }
}

impl Styled for Label {
    fn style(&mut self) -> &mut gpui::StyleRefinement {
        &mut self.style
    }
}

struct FullText(SharedString);
impl Render for FullText {
    fn render(&mut self, _: &mut Window, _: &mut gpui::Context<Self>) -> impl IntoElement {
        div()
            .px(px(tokens::SP_8))
            .py(px(tokens::SP_4))
            .rounded(px(tokens::R_8))
            .bg(color(tokens::GM_TINT_SOLID))
            .text_color(color(tokens::GM_INK))
            .text_size(px(tokens::FS_12))
            .font(ui_font())
            .child(self.0.clone())
    }
}

impl RenderOnce for Label {
    fn render(self, window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let was_clipped = !self.wrap && registry::find(window, &self.test_id).is_some_and(|n| n.clipped);
        let font = ui_font_weight(self.weight);
        let mut el = div()
            .id(self.test_id.clone())
            .accessibility_id(self.test_id.clone())
            .relative()
            .min_w(px(0.))
            .when(!self.wrap, |d| d.overflow_hidden().whitespace_nowrap().text_ellipsis())
            .font(font.clone())
            .text_size(px(self.size))
            .line_height(px((self.size * 1.35).round()))
            .text_color(color(self.color))
            .child(self.text.clone());
        el.style().refine(&self.style);
        if was_clipped {
            let full = self.text.clone();
            el = el.tooltip(move |_, cx| cx.new(|_| FullText(full.clone())).into());
        }
        let meta = Meta::new(self.test_id, Role::Label).label(self.text.clone()).text(self.text, font, px(self.size));
        // a paragraph wraps instead of being cut: not `clipped` for being wider than one line
        el.child(registry::overlay(if self.wrap { meta.wraps() } else { meta }))
    }
}
