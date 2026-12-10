//! The lyrics panel (`#lyrics-panel`, `showLyrics`, `syncLyricsTime`): the song's title and ✕,
//! then the lines. Synced lyrics: the current one in the ink and a little bigger, centred; the
//! others (past and coming) faint; a click on a line jumps there. Plain lyrics: all in the ink,
//! not clickable. An empty line is «♪». Without lyrics: the reason («Instrumental: sin letra.»,
//! «Este tema no tiene letra guardada.») and «Buscar en LRCLIB» when it can look online.

use std::rc::Rc;

use gpui::{div, prelude::*, px, App, FontWeight, IntoElement, RenderOnce, SharedString, Window};

use super::{chip_hover, round_button, REM};
use crate::components::{focus_handle, ui_font, Material, Surface};
use crate::registry::{self, Meta, Role};
use crate::{color, tokens};

/// `.ly-lines p`: 16 px at 1.35; the current one `scale(1.03)`.
pub const LINE_TEXT: f32 = tokens::FS_16;
pub const LINE_H: f32 = 21.6;
pub const NOW_SCALE: f32 = 1.03;
/// Each line clicks at 24 px (C105; the web's are 21.6 tall), so the gap gives back the
/// difference: the same 27.6 px from line to line as the web.
const LINE_BOX: f32 = tokens::HIT_MIN;
const LINE_GAP: f32 = LINE_H + tokens::SP_6 - LINE_BOX;
/// `min(26rem, 40vw)`.
pub const WIDTH: f32 = 26.0 * REM;
/// A browser's `h3`: 1.17em of 16 px.
const H3: f32 = 18.72;

type OnSeek = Rc<dyn Fn(f32, &mut Window, &mut App)>;
type OnUnit = Rc<dyn Fn(&mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct LyricsPanel {
    test_id: SharedString,
    tab_index: isize,
    title: SharedString,
    lines: Vec<(Option<f32>, SharedString)>,
    now: Option<usize>,
    empty: Option<SharedString>,
    can_fetch: bool,
    height: f32,
    on_seek: Option<OnSeek>,
    on_close: Option<OnUnit>,
    on_fetch: Option<OnUnit>,
}

impl LyricsPanel {
    pub fn new(test_id: impl Into<SharedString>, tab_index: isize, title: impl Into<SharedString>) -> Self {
        Self {
            test_id: test_id.into(),
            tab_index,
            title: title.into(),
            lines: Vec::new(),
            now: None,
            empty: None,
            can_fetch: false,
            height: 360.0,
            on_seek: None,
            on_close: None,
            on_fetch: None,
        }
    }
    /// Synced lyrics: (second, line).
    pub fn synced(mut self, lines: &[(f32, SharedString)]) -> Self {
        self.lines = lines.iter().map(|(t, s)| (Some(*t), s.clone())).collect();
        self
    }
    /// Plain lyrics, no times.
    pub fn plain(mut self, text: &str) -> Self {
        self.lines = text.lines().map(|l| (None, SharedString::from(l.to_string()))).collect();
        self
    }
    /// The line playing (the web finds it with the time + 0.25 s: [`line_at`]).
    pub fn now(mut self, i: Option<usize>) -> Self {
        self.now = i;
        self
    }
    /// No lyrics: why, and whether «Buscar en LRCLIB» shows.
    pub fn empty(mut self, why: impl Into<SharedString>, can_fetch: bool) -> Self {
        self.empty = Some(why.into());
        self.can_fetch = can_fetch;
        self
    }
    /// The panel's height (fixed between the top bar and the player in the window).
    pub fn height(mut self, h: f32) -> Self {
        self.height = h;
        self
    }
    pub fn on_seek(mut self, f: impl Fn(f32, &mut Window, &mut App) + 'static) -> Self {
        self.on_seek = Some(Rc::new(f));
        self
    }
    pub fn on_close(mut self, f: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_close = Some(Rc::new(f));
        self
    }
    pub fn on_fetch(mut self, f: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_fetch = Some(Rc::new(f));
        self
    }

    pub fn line_id(test_id: &str, i: usize) -> SharedString {
        format!("{test_id}-line{i}").into()
    }
}

/// The line that plays at `time` (`syncLyricsTime`: the last one at or before time + 0.25 s).
pub fn line_at(lines: &[(f32, SharedString)], time: f32) -> Option<usize> {
    let t = time + 0.25;
    lines.iter().take_while(|(at, _)| *at <= t).count().checked_sub(1)
}

impl RenderOnce for LyricsPanel {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let mut tab = self.tab_index;
        let close_id: SharedString = format!("{}-close", self.test_id).into();
        let close_focus = focus_handle(&close_id, tab, window, cx);
        tab += 1;
        // ✕ is text in the web (`.gm-chip-round` at 16 px: 2.5em)
        let mut close = chip_hover(round_button(close_id.clone(), 2.5 * tokens::GM_TEXT_MD))
            .aria_label("Cerrar la letra")
            .track_focus(&close_focus)
            .text_size(px(16.))
            .text_color(color(tokens::GM_INK))
            .child("✕");
        if let Some(f) = self.on_close.clone() {
            close = close.on_click(move |_, w, cx| f(w, cx));
        }
        let close = close.child(registry::overlay(Meta::new(close_id, Role::Button).tab(self.tab_index, &close_focus).label("Cerrar la letra")));
        // the title is a plain `h3` there (the panel isn't a `.card`): 1.17em, bold, 1em above and below
        let h3 = div()
            .min_w(px(0.))
            .my(px(H3))
            .overflow_hidden()
            .whitespace_nowrap()
            .text_ellipsis()
            .text_size(px(H3))
            .line_height(px(25.))
            .font_weight(FontWeight::BOLD)
            .child(self.title.clone());
        let head = div().flex().items_center().justify_between().gap(px(tokens::SP_12)).child(h3).child(close);

        // the lines: 30 % of the width above the first one, the current one centred
        let inner_w = WIDTH - 2.0 * tokens::SP_16;
        let pad_top = 0.3 * inner_w; // a percentage padding is of the containing block's width
        let synced = self.lines.iter().any(|(t, _)| t.is_some());
        // the web panel is a 3-row grid (head, lines, the empty-state row): two gaps even when
        // the last row is hidden
        let view_h = (self.height - 2.0 * tokens::SP_12 - (25.0 + 2.0 * H3) - 2.0 * tokens::SP_6).max(0.0);
        // a line Tab reached is the one centred (otherwise the keyboard walks into lines out of view)
        let keyboard = window.last_input_was_keyboard();
        let focused_line = (0..self.lines.len()).filter(|_| keyboard).find(|i| {
            self.lines[*i].0.is_some() && focus_handle(&LyricsPanel::line_id(&self.test_id, *i), 0, window, cx).is_focused(window)
        });
        let shift = match (synced, focused_line.or(self.now)) {
            (true, Some(i)) => (pad_top + i as f32 * (LINE_BOX + LINE_GAP) + LINE_BOX / 2.0 - view_h / 2.0).max(0.0),
            _ => 0.0,
        };
        let mut lines = div().flex().flex_col().gap(px(LINE_GAP)).px(px(tokens::SP_4)).pt(px(pad_top - (LINE_BOX - LINE_H) / 2.0)).mt(px(-shift));
        for (i, (t, text)) in self.lines.iter().enumerate() {
            let now = synced && self.now == Some(i);
            let id = LyricsPanel::line_id(&self.test_id, i);
            let shown: SharedString = if text.trim().is_empty() { "♪".into() } else { text.clone() };
            let ink = if !synced || now { tokens::GM_INK } else { tokens::C_INK_FAINT };
            let mut p = div()
                .id(id.clone())
                .relative()
                .text_size(px(if now { LINE_TEXT * NOW_SCALE } else { LINE_TEXT }))
                .line_height(px(LINE_H))
                .h(px(LINE_BOX))
                .py(px((LINE_BOX - LINE_H) / 2.0))
                .text_color(color(ink))
                .when(now, |d| d.font_weight(FontWeight::NORMAL))
                .child(shown.clone());
            if let (Some(at), true) = (t, synced) {
                let focus = focus_handle(&id, tab, window, cx);
                p = p
                    .accessibility_id(id.clone())
                    .role(gpui::Role::Button)
                    .aria_label(shown.clone())
                    .track_focus(&focus)
                    .cursor_pointer()
                    .rounded(px(tokens::R_4))
                    // a ring around it: a GPUI shadow fills under the see-through line (C775)
                    .when(crate::components::kit::focus_visible(&focus, window), |d| d.child(crate::components::kit::focus_ring_el(tokens::R_4)));
                if let Some(f) = self.on_seek.clone() {
                    let at = *at;
                    p = p.on_click(move |_, w, cx| f(at, w, cx));
                }
                p = p.child(registry::overlay(Meta::new(id, Role::Button).tab(tab, &focus).label(shown)));
                tab += 1;
            }
            lines = lines.child(p);
        }
        let body = if let Some(why) = self.empty.clone() {
            let mut b = div().flex().flex_col().items_start().gap(px(tokens::SP_10)).child(
                div().text_size(px(tokens::FS_12)).line_height(px(16.)).text_color(color(tokens::GM_INK_MUTED)).child(why),
            );
            if self.can_fetch {
                let id: SharedString = format!("{}-fetch", self.test_id).into();
                let mut chip = crate::components::Chip::new(id, tab, "Buscar en LRCLIB");
                if let Some(f) = self.on_fetch.clone() {
                    chip = chip.on_click(move |_, w, cx| f(w, cx));
                }
                b = b.child(chip);
            }
            b.into_any_element()
        } else {
            div().flex_1().min_h(px(0.)).overflow_hidden().child(lines).into_any_element()
        };

        Surface::new(self.test_id.clone())
            .material(Material::Frost)
            .radius(tokens::R_24)
            .padding(0.0)
            .w(px(WIDTH))
            .h(px(self.height))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(tokens::SP_6))
                    .size_full()
                    .px(px(tokens::SP_16))
                    .py(px(tokens::SP_12))
                    .font(ui_font())
                    .child(head)
                    .child(body),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_line_playing_is_the_last_one_started_with_a_quarter_second_ahead() {
        let lines = crate::bakin::sample::lyrics();
        assert_eq!(line_at(&lines, 0.0), None);
        assert_eq!(line_at(&lines, 7.8), Some(0));
        assert_eq!(line_at(&lines, 12.3), Some(1));
        assert_eq!(line_at(&lines, 100.0), Some(lines.len() - 1));
    }
}
