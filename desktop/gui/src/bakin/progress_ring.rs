//! The downloads' ring on top (`#tb-progress`, `.tb-progress`): a 40 px round button before
//! «Descargar» with the current job's progress as a green arc (from 12 o'clock, clockwise) on a
//! faint track, and how many downloads are left (the one running included) when more than one.
//! Without a total the web spins a 22 % arc; Bakin's native interface never loops (A11), so it's a
//! still 22 % arc. A click opens Descargas.

use std::f32::consts::PI;
use std::rc::Rc;

use gpui::{canvas, div, point, prelude::*, px, App, IntoElement, PathBuilder, RenderOnce, SharedString, Window};

use super::{round_button, tabular, REM};
use crate::components::{focus_handle, hint};
use crate::registry::{self, Meta, Role};
use crate::{color, tokens};

/// `.toolbar { --tb-h: 2.5rem }`.
pub const SIDE: f32 = 2.5 * REM;
/// The svg is 4 px inside: 32 px for a 36 unit viewBox.
const SCALE: f32 = (SIDE - 8.0) / 36.0;

type OnClick = Rc<dyn Fn(&mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct ProgressRing {
    test_id: SharedString,
    tab_index: isize,
    /// 0–1 of the job running; None: no total yet.
    done: Option<f32>,
    /// Downloads left, the running one included.
    left: usize,
    paused: Option<SharedString>,
    on_click: Option<OnClick>,
}

impl ProgressRing {
    pub fn new(test_id: impl Into<SharedString>, tab_index: isize, done: Option<f32>, left: usize) -> Self {
        Self { test_id: test_id.into(), tab_index, done: done.map(|d| d.clamp(0.0, 1.0)), left, paused: None, on_click: None }
    }
    /// Why the queue waits (the tooltip says it).
    pub fn paused(mut self, why: Option<SharedString>) -> Self {
        self.paused = why;
        self
    }
    pub fn on_click(mut self, f: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(f));
        self
    }
    /// The tooltip (`syncProgressRing`).
    pub fn title(left: usize, paused: Option<&str>) -> String {
        match paused {
            Some(why) => format!("Descargas en pausa: {why}"),
            None if left == 1 => "1 descarga · clic para ver".into(),
            None => format!("{left} descargas · clic para ver"),
        }
    }
}

/// An arc of the circle (`cx`, `cy`, `r`) from 12 o'clock, clockwise, over `share` of the turn.
fn arc(b: &mut PathBuilder, cx: f32, cy: f32, r: f32, share: f32, o: gpui::Point<gpui::Pixels>) {
    let steps = (share * 96.0).ceil().max(2.0) as usize;
    for i in 0..=steps {
        let a = -PI / 2.0 + 2.0 * PI * share * i as f32 / steps as f32;
        let p = point(o.x + px(cx + r * a.cos()), o.y + px(cy + r * a.sin()));
        if i == 0 {
            b.move_to(p);
        } else {
            b.line_to(p);
        }
    }
}

impl RenderOnce for ProgressRing {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let focus = focus_handle(&self.test_id, self.tab_index, window, cx);
        let title = ProgressRing::title(self.left, self.paused.as_deref());
        let share = self.done.unwrap_or(0.22);
        let n = if self.left > 1 { self.left.to_string() } else { String::new() };
        let ring = canvas(|_, _, _| {}, move |b, _, window, _| {
            let o = point(b.origin.x + px(4.0), b.origin.y + px(4.0));
            let (c, r, w) = (18.0 * SCALE, 15.0 * SCALE, 3.2 * SCALE);
            let style = |w: f32| {
                gpui::PathStyle::Stroke(
                    lyon_tessellation::StrokeOptions::default()
                        .with_line_width(w)
                        .with_line_cap(lyon_tessellation::LineCap::Round)
                        .with_tolerance(0.05),
                )
            };
            let mut track = PathBuilder::stroke(px(w)).with_style(style(w));
            arc(&mut track, c, c, r, 1.0, o);
            if let Ok(p) = track.build() {
                window.paint_path(p, color(tokens::C_FILL_3));
            }
            if share > 0.0 {
                let mut a = PathBuilder::stroke(px(w)).with_style(style(w));
                arc(&mut a, c, c, r, share, o);
                if let Ok(p) = a.build() {
                    window.paint_path(p, color(tokens::C_OK));
                }
            }
        })
        .absolute()
        .top_0()
        .left_0()
        .size_full();
        let mut el = round_button(self.test_id.clone(), SIDE)
            .aria_label("Ver las descargas")
            .track_focus(&focus)
            .hover(|s| s.bg(color(tokens::GM_CHIP_FILL_HOVER)))
            .tooltip(hint(title.clone()))
            .child(ring)
            .child(div().relative().text_size(px(tokens::FS_12)).font_weight(gpui::FontWeight::BOLD).font_features(tabular()).text_color(color(tokens::GM_INK)).child(n));
        if let Some(f) = self.on_click {
            el = el.on_click(move |_, w, cx| f(w, cx));
        }
        el.child(registry::overlay(Meta::new(self.test_id, Role::Button).tab(self.tab_index, &focus).label("Ver las descargas")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_title_says_how_many_or_why_it_waits() {
        assert_eq!(ProgressRing::title(1, None), "1 descarga · clic para ver");
        assert_eq!(ProgressRing::title(4, None), "4 descargas · clic para ver");
        assert_eq!(ProgressRing::title(4, Some("Límite diario alcanzado.")), "Descargas en pausa: Límite diario alcanzado.");
    }
}
