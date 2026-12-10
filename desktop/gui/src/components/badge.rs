//! Badge (glass-midas `.gm-badge`): a short state in one of the tones.

use gpui::{div, prelude::*, px, App, FontWeight, IntoElement, RenderOnce, SharedString, Window};

use super::kit::{self, lh_factor};
use super::tone::Tone;
use super::ui_font_weight;
use crate::registry::{self, Meta, Role};
use crate::{color, tokens};

/// A short state: a dot of the tone, the text in the ink, on 16 % of the tone. 12 px, 600.
#[derive(IntoElement)]
pub struct Badge {
    test_id: SharedString,
    text: SharedString,
    tone: Tone,
}

impl Badge {
    pub fn new(test_id: impl Into<SharedString>, text: impl Into<SharedString>) -> Self {
        Self { test_id: test_id.into(), text: text.into(), tone: Tone::Neutral }
    }
    pub fn tone(mut self, t: Tone) -> Self {
        self.tone = t;
        self
    }
}

impl RenderOnce for Badge {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let tone = self.tone.color();
        let fs = tokens::GM_TEXT_XS;
        div()
            .id(self.test_id.clone())
            .accessibility_id(self.test_id.clone())
            .aria_label(self.text.clone())
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(fs * 0.45))
            .px(px(fs * 0.65))
            .py(px(fs * 0.2))
            .rounded(px(tokens::R_PILL))
            .bg(color(kit::mix(tone, 0.16)))
            .text_color(color(tokens::GM_INK))
            .font(ui_font_weight(FontWeight::SEMIBOLD))
            .text_size(px(fs))
            .line_height(lh_factor(fs, 1.5))
            .whitespace_nowrap()
            .child(div().flex_none().size(px(fs * 0.45)).rounded(px(tokens::R_PILL)).bg(color(tone)))
            .child(self.text.clone())
            .child(registry::overlay(Meta::new(self.test_id, Role::Badge).label(self.text)))
    }
}
