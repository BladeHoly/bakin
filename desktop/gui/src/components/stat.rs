//! Stat and StatGrid (glass-midas `.gm-stat`, `.gm-stat-grid`): Consumo, Estadísticas.

use gpui::{div, prelude::*, px, AnyElement, App, FontWeight, IntoElement, RenderOnce, SharedString, Window};

use super::kit::{lh, lh_factor};
use super::tone::Tone;
use super::{ui_font, ui_font_weight};
use crate::registry::{self, Meta, Role};
use crate::{color, tokens};

/// A number with its name: `--gm-chip-fill`, radius `--gm-radius-md`, 16 px of padding (12
/// compact), the name 14 px muted, the number 1.75 rem (1.375 compact), 600, colored by tone.
#[derive(IntoElement)]
pub struct Stat {
    test_id: SharedString,
    label: SharedString,
    value: SharedString,
    tone: Option<Tone>,
    compact: bool,
}

impl Stat {
    pub fn new(test_id: impl Into<SharedString>, label: impl Into<SharedString>, value: impl Into<SharedString>) -> Self {
        Self { test_id: test_id.into(), label: label.into(), value: value.into(), tone: None, compact: false }
    }
    /// Success, Warning or Danger color the number (`data-tone` good / warning / bad).
    pub fn tone(mut self, t: Tone) -> Self {
        self.tone = Some(t);
        self
    }
    pub fn compact(mut self, on: bool) -> Self {
        self.compact = on;
        self
    }
}

impl RenderOnce for Stat {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let vs = if self.compact { tokens::GM_TEXT_XL } else { tokens::GM_TEXT_2XL };
        let value_color = match self.tone {
            Some(t @ (Tone::Success | Tone::Warning | Tone::Danger)) => t.color(),
            _ => tokens::GM_INK,
        };
        div()
            .id(self.test_id.clone())
            .accessibility_id(self.test_id.clone())
            .aria_label(SharedString::from(format!("{}: {}", self.label, self.value)))
            .relative()
            .flex()
            .flex_col()
            .gap(px(tokens::GM_SPACE_XS))
            .min_w(px(0.))
            .p(px(if self.compact { tokens::GM_SPACE_MD } else { tokens::GM_SPACE_LG }))
            .rounded(px(tokens::GM_RADIUS_MD))
            .bg(color(tokens::GM_CHIP_FILL))
            .font(ui_font())
            .text_color(color(tokens::GM_INK))
            .child(
                div()
                    .text_size(px(tokens::GM_TEXT_SM))
                    .line_height(lh(tokens::GM_TEXT_SM))
                    .text_color(color(tokens::GM_INK_MUTED))
                    .child(self.label.clone()),
            )
            .child(
                div()
                    .font(ui_font_weight(FontWeight::SEMIBOLD))
                    .text_size(px(vs))
                    .line_height(lh_factor(vs, 1.15))
                    .text_color(color(value_color))
                    .child(self.value.clone()),
            )
            .child(registry::overlay(Meta::new(self.test_id, Role::Stat).label(self.label)))
    }
}

/// Stats in equal columns, 8 px apart (`data-columns`); Bakin's Estadísticas use 3, one under
/// 760 px.
#[derive(IntoElement)]
pub struct StatGrid {
    test_id: SharedString,
    columns: usize,
    stats: Vec<AnyElement>,
}

impl StatGrid {
    pub fn new(test_id: impl Into<SharedString>, columns: usize) -> Self {
        Self { test_id: test_id.into(), columns: columns.max(1), stats: Vec::new() }
    }
    pub fn stat(mut self, s: Stat) -> Self {
        self.stats.push(s.into_any_element());
        self
    }
}

impl RenderOnce for StatGrid {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let mut rows = div().id(self.test_id.clone()).relative().flex().flex_col().gap(px(tokens::GM_SPACE_SM)).w_full();
        let n = self.columns;
        let mut it = self.stats.into_iter().peekable();
        while it.peek().is_some() {
            let mut row = div().flex().gap(px(tokens::GM_SPACE_SM)).w_full();
            for _ in 0..n {
                row = match it.next() {
                    Some(s) => row.child(div().flex_1().min_w(px(0.)).flex().flex_col().child(s)),
                    None => row.child(div().flex_1()),
                };
            }
            rows = rows.child(row);
        }
        rows.child(registry::overlay(Meta::new(self.test_id, Role::Region)))
    }
}
