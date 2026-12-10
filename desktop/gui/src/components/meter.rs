//! Meter (glass-midas `.gm-meter`): progress, determinate or not, in one of the tones.

use gpui::{div, prelude::*, px, App, FontWeight, IntoElement, RenderOnce, SharedString, Window};

use super::kit::{self, lh};
use super::tone::Tone;
use super::ui_font_weight;
use crate::registry::{self, Meta, Role};
use crate::{color, tokens};

/// Progress: a 0.4 rem bar of the tone on 22 % of it. `value: None` is «working, no total»
/// (indeterminate). On the web that one slides in a loop; Bakin's native interface never loops an
/// animation (PLAN-1.0 A11, GPU at rest), so it's the reduced-motion look, held still: the whole
/// bar at 55 %. With [`Meter::text`] it's the tall one (1.25 rem) with the number on it.
#[derive(IntoElement)]
pub struct Meter {
    test_id: SharedString,
    label: SharedString,
    value: Option<f32>,
    tone: Tone,
    text: Option<SharedString>,
    style: gpui::StyleRefinement,
}

/// The opacity of an indeterminate meter's still bar.
pub const INDETERMINATE_ALPHA: f32 = 0.55;

impl Meter {
    /// `label` names it ("Progreso"); `value` 0–1, or `None` while there's no total.
    pub fn new(test_id: impl Into<SharedString>, label: impl Into<SharedString>, value: Option<f32>) -> Self {
        Self { test_id: test_id.into(), label: label.into(), value, tone: Tone::Neutral, text: None, style: Default::default() }
    }
    pub fn tone(mut self, t: Tone) -> Self {
        self.tone = t;
        self
    }
    /// The number on the bar ("62 %"): the 1.25 rem meter.
    pub fn text(mut self, t: impl Into<SharedString>) -> Self {
        self.text = Some(t.into());
        self
    }
}

impl Styled for Meter {
    fn style(&mut self) -> &mut gpui::StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for Meter {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let fill = if self.tone == Tone::Neutral { tokens::GM_INK } else { self.tone.color() };
        let h = if self.text.is_some() { 20.0 } else { 6.4 };
        let mut el = div()
            .id(self.test_id.clone())
            .accessibility_id(self.test_id.clone())
            .role(if self.value.is_some() { gpui::Role::Meter } else { gpui::Role::ProgressIndicator })
            .aria_label(self.label.clone())
            .relative()
            .w_full()
            .h(px(h))
            .rounded(px(tokens::R_PILL))
            .bg(color(kit::mix(fill, 0.22)))
            .overflow_hidden();
        if let Some(v) = self.value {
            el = el.aria_numeric_value((v.clamp(0.0, 1.0) * 100.0) as f64);
        }
        el.style().refine(&self.style);
        el = match self.value {
            Some(v) => el.child(div().absolute().top_0().left_0().h_full().w(gpui::relative(v.clamp(0.0, 1.0))).rounded(px(tokens::R_PILL)).bg(color(fill))),
            None => el.child(div().absolute().top_0().left_0().size_full().rounded(px(tokens::R_PILL)).bg(color(fill)).opacity(INDETERMINATE_ALPHA)),
        };
        if let Some(t) = self.text.clone() {
            // the web draws it with mix-blend-mode: difference; GPUI has no blending: the ink, with
            // the inverse ink over the filled part's left half is close enough at 12 px
            el = el.child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .font(ui_font_weight(FontWeight::SEMIBOLD))
                    .text_size(px(tokens::GM_TEXT_XS))
                    .line_height(lh(tokens::GM_TEXT_XS))
                    .text_color(color(if self.value.unwrap_or(0.0) > 0.5 { tokens::GM_INK_INVERSE } else { 0xffffffb0 }))
                    .child(t),
            );
        }
        el.child(registry::overlay(Meta::new(self.test_id, Role::Meter).label(self.label)))
    }
}
