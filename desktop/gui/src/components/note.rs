//! Note (glass-midas `.gm-note`): a short message in a box of its tone.

use gpui::{div, prelude::*, px, App, FontWeight, IntoElement, RenderOnce, SharedString, Window};

use super::kit::{self, lh_factor};
use super::tone::Tone;
use super::{ui_font, ui_font_weight};
use crate::registry::{self, Meta, Role};
use crate::{color, tokens};

/// A short message in a box of the tone (14 % fill, 60 % hairline): an optional bold heading and
/// the text, 14 px at 1.5.
#[derive(IntoElement)]
pub struct Note {
    test_id: SharedString,
    tone: Tone,
    heading: Option<SharedString>,
    text: SharedString,
}

impl Note {
    pub fn new(test_id: impl Into<SharedString>, text: impl Into<SharedString>) -> Self {
        Self { test_id: test_id.into(), tone: Tone::Neutral, heading: None, text: text.into() }
    }
    pub fn tone(mut self, t: Tone) -> Self {
        self.tone = t;
        self
    }
    pub fn heading(mut self, h: impl Into<SharedString>) -> Self {
        self.heading = Some(h.into());
        self
    }
}

impl RenderOnce for Note {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let tone = self.tone.color();
        let fs = tokens::GM_TEXT_SM;
        div()
            .id(self.test_id.clone())
            .accessibility_id(self.test_id.clone())
            .role(gpui::Role::Note)
            .relative()
            .flex()
            .flex_col()
            .gap(px(tokens::GM_SPACE_2XS))
            .px(px(tokens::GM_SPACE_LG))
            .py(px(tokens::GM_SPACE_MD))
            .rounded(px(tokens::GM_RADIUS_SM))
            .bg(color(kit::mix(tone, 0.14)))
            .font(ui_font())
            .text_size(px(fs))
            .line_height(lh_factor(fs, 1.5))
            .text_color(color(tokens::GM_INK))
            // inset 0 0 0 0.5px tone 60 %: a 1 px hairline at half that, like the rim
            .child(div().absolute().top_0().left_0().size_full().rounded(px(tokens::GM_RADIUS_SM)).border_1().border_color(color(kit::mix(tone, 0.30))))
            .when_some(self.heading.clone(), |d, h| d.child(div().font(ui_font_weight(FontWeight::SEMIBOLD)).child(h)))
            .child(self.text.clone())
            .child(registry::overlay(Meta::new(self.test_id, Role::Note).label(self.text)))
    }
}
