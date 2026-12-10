//! Log (glass-midas `.gm-log`): the activity lines, monospaced, colored by tone.

use gpui::{div, prelude::*, px, App, IntoElement, RenderOnce, SharedString, Window};

use super::kit::lh_factor;
use super::tone::Tone;
use crate::registry::{self, Meta, Role};
use crate::{color, tokens};

/// One line of a [`Log`].
#[derive(Clone)]
pub struct LogLine {
    pub time: SharedString,
    pub text: SharedString,
    pub tone: Option<Tone>,
}

impl LogLine {
    pub fn new(time: impl Into<SharedString>, text: impl Into<SharedString>) -> Self {
        Self { time: time.into(), text: text.into(), tone: None }
    }
    /// Info, Success, Warning, Danger, or Neutral (muted).
    pub fn tone(mut self, t: Tone) -> Self {
        self.tone = Some(t);
        self
    }
}

/// The monospaced font of logs and code (glass-midas `--gm-font-mono`: Cascadia Code when it's
/// installed, Consolas otherwise, as on the web).
pub fn mono_font() -> gpui::Font {
    gpui::Font {
        fallbacks: Some(gpui::FontFallbacks::from_fonts(vec!["Consolas".into()])),
        ..gpui::font("Cascadia Code")
    }
}

/// Activity lines: the time (muted, tabular) and the text, 0.82 rem monospace at 1.55, 2 px apart,
/// colored by tone; up to 16 rem tall, then it scrolls (in a [`super::ScrollArea`]).
#[derive(IntoElement)]
pub struct Log {
    test_id: SharedString,
    lines: Vec<LogLine>,
}

pub const LOG_TEXT: f32 = 13.12;

impl Log {
    pub fn new(test_id: impl Into<SharedString>) -> Self {
        Self { test_id: test_id.into(), lines: Vec::new() }
    }
    pub fn line(mut self, l: LogLine) -> Self {
        self.lines.push(l);
        self
    }
    pub fn lines(mut self, ls: impl IntoIterator<Item = LogLine>) -> Self {
        self.lines.extend(ls);
        self
    }
}

impl RenderOnce for Log {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        div()
            .id(self.test_id.clone())
            .accessibility_id(self.test_id.clone())
            .role(gpui::Role::Log)
            .relative()
            .flex()
            .flex_col()
            .gap(px(2.))
            .font(mono_font())
            .text_size(px(LOG_TEXT))
            .line_height(lh_factor(LOG_TEXT, 1.55))
            .text_color(color(tokens::GM_INK))
            .children(self.lines.into_iter().map(|l| {
                let c = match l.tone {
                    None => tokens::GM_INK,
                    Some(t) => t.color(),
                };
                div()
                    .flex()
                    .gap(px(tokens::GM_SPACE_MD))
                    .min_w(px(0.))
                    .text_color(color(c))
                    .child(div().flex_none().text_color(color(tokens::GM_INK_MUTED)).child(l.time))
                    .child(div().flex_1().min_w(px(0.)).child(l.text))
            }))
            .child(registry::overlay(Meta::new(self.test_id, Role::Log)))
    }
}
