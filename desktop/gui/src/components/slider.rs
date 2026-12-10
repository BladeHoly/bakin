//! Slider (glass-midas `gm-slider` as Bakin's player restyles it, app.css «finer bars»): a thin
//! track (4 px) filled with the ink up to the value, a small white knob (12 px) that grows a
//! little while held, 24 px of height to grab (DESIGN §2), and the value under the pointer in a
//! small dark label above it (`.pl-hover`) while hovering.
//!
//! Keyboard, like `<input type=range>`: ←/↓ one step down, →/↑ one up, PageDown/PageUp a tenth of
//! the range, Home/End the ends. A click on the track jumps there; dragging follows the pointer
//! anywhere in the window until the button is released. The owner keeps the value
//! ([`Slider::on_change`] on every move; [`Slider::on_commit`] once, when the drag or key ends).

use std::rc::Rc;

use gpui::{
    canvas, div, point, prelude::*, px, App, Bounds, IntoElement, KeyDownEvent, MouseButton, MouseMoveEvent,
    MouseUpEvent, Pixels, RenderOnce, SharedString, Window,
};

use super::kit;
use super::{focus_handle, ui_font};
use crate::registry::{self, Meta, Role};
use crate::{color, tokens};

type OnValue = Rc<dyn Fn(f32, &mut Window, &mut App)>;
type Format = Rc<dyn Fn(f32) -> SharedString>;

/// The grab height (`#player gm-slider input { height: 1.5rem }`).
pub const HEIGHT: f32 = 24.0;
/// The track (`height: 0.25rem`).
pub const TRACK: f32 = 4.0;
/// The knob (`0.75rem`); held, it grows to `scale: 1.25`.
pub const KNOB: f32 = 12.0;

#[derive(Clone, Copy, Default)]
struct Drag {
    held: bool,
    /// The pointer over the bar, as a fraction of its length (the hover label).
    hover: Option<f32>,
    bounds: Option<Bounds<Pixels>>,
}

type OnRight = Rc<dyn Fn(f32, gpui::Point<Pixels>, &mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct Slider {
    test_id: SharedString,
    tab_index: isize,
    label: SharedString,
    value: f32,
    min: f32,
    max: f32,
    step: f32,
    disabled: bool,
    vertical: bool,
    track: f32,
    knob: f32,
    fill: u32,
    rest: u32,
    band: Option<(f32, f32)>,
    dim: bool,
    hover_text: Option<Format>,
    on_change: Option<OnValue>,
    on_commit: Option<OnValue>,
    on_right_click: Option<OnRight>,
    style: gpui::StyleRefinement,
}

impl Slider {
    /// `label` names it ("Posición", "Volumen").
    pub fn new(test_id: impl Into<SharedString>, tab_index: isize, label: impl Into<SharedString>, value: f32, min: f32, max: f32) -> Self {
        Self {
            test_id: test_id.into(),
            tab_index,
            label: label.into(),
            value,
            min,
            max: if max > min { max } else { min + 1.0 },
            step: 1.0,
            disabled: false,
            vertical: false,
            track: TRACK,
            knob: KNOB,
            fill: tokens::GM_INK,
            rest: tokens::GM_CHIP_FILL_HOVER,
            band: None,
            dim: false,
            hover_text: None,
            on_change: None,
            on_commit: None,
            on_right_click: None,
            style: Default::default(),
        }
    }
    pub fn step(mut self, s: f32) -> Self {
        self.step = s.abs().max(f32::EPSILON);
        self
    }
    pub fn disabled(mut self, on: bool) -> Self {
        self.disabled = on;
        self
    }
    /// Standing up (the EQ's bands): the bottom is `min`, the top `max`; ↑/→ raise it.
    pub fn vertical(mut self) -> Self {
        self.vertical = true;
        self
    }
    /// The track's thickness and the knob's diameter (the player: 4 and 12; the EQ: 4 and 12.8).
    pub fn track(mut self, thickness: f32, knob: f32) -> Self {
        self.track = thickness;
        self.knob = knob;
        self
    }
    /// The filled part and the rest of the track.
    pub fn colors(mut self, fill: u32, rest: u32) -> Self {
        self.fill = fill;
        self.rest = rest;
        self
    }
    /// A stretch drawn over the track (the player's A–B, `.pl-ab`), in values.
    pub fn band(mut self, band: Option<(f32, f32)>) -> Self {
        self.band = band;
        self
    }
    /// Dimmed but still usable (the EQ while it's off: 0.45).
    pub fn dim(mut self, on: bool) -> Self {
        self.dim = on;
        self
    }
    /// What the label above the pointer says for a value (the player: the time there).
    pub fn hover_text(mut self, f: impl Fn(f32) -> SharedString + 'static) -> Self {
        self.hover_text = Some(Rc::new(f));
        self
    }
    pub fn on_change(mut self, f: impl Fn(f32, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(f));
        self
    }
    pub fn on_commit(mut self, f: impl Fn(f32, &mut Window, &mut App) + 'static) -> Self {
        self.on_commit = Some(Rc::new(f));
        self
    }
    /// A right click on the bar, with the value under the pointer and where it was.
    pub fn on_right_click(mut self, f: impl Fn(f32, gpui::Point<Pixels>, &mut Window, &mut App) + 'static) -> Self {
        self.on_right_click = Some(Rc::new(f));
        self
    }
}

impl Styled for Slider {
    fn style(&mut self) -> &mut gpui::StyleRefinement {
        &mut self.style
    }
}

/// The value at `k` (0–1 of the length), on a step.
fn value_at(k: f32, min: f32, max: f32, step: f32) -> f32 {
    let v = min + k.clamp(0.0, 1.0) * (max - min);
    let v = min + ((v - min) / step).round() * step;
    v.clamp(min, max)
}

/// Where a key moves `v` (`<input type=range>`: PageUp/Down a tenth of the range, at least a step).
pub fn key_value(key: &str, v: f32, min: f32, max: f32, step: f32) -> Option<f32> {
    let page = ((max - min) / 10.0).max(step);
    let next = match key {
        "left" | "down" => v - step,
        "right" | "up" => v + step,
        "pagedown" => v - page,
        "pageup" => v + page,
        "home" => min,
        "end" => max,
        _ => return None,
    };
    Some(next.clamp(min, max))
}

/// The pointer's place over the bar as a fraction of its length (from the bottom when standing).
fn fraction(p: gpui::Point<Pixels>, b: Bounds<Pixels>, vertical: bool) -> f32 {
    let k = if vertical {
        1.0 - f32::from(p.y - b.origin.y) / f32::from(b.size.height).max(1.0)
    } else {
        f32::from(p.x - b.origin.x) / f32::from(b.size.width).max(1.0)
    };
    k.clamp(0.0, 1.0)
}

impl RenderOnce for Slider {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let focus = focus_handle(&self.test_id, self.tab_index, window, cx);
        let drag = kit::keyed(&self.test_id, "drag", window, cx, Drag::default);
        let d = *drag.read(cx);
        let (min, max, step, vertical) = (self.min, self.max, self.step, self.vertical);
        let value = self.value.clamp(min, max);
        let k = (value - min) / (max - min);
        let ring = !self.disabled && kit::focus_visible(&focus, window);
        let base_knob = self.knob;
        let knob = if d.held { base_knob * 1.25 } else { base_knob };
        let track = self.track;

        let set = {
            let on_change = self.on_change.clone();
            move |v: f32, w: &mut Window, cx: &mut App| {
                if let Some(f) = &on_change {
                    f(v, w, cx);
                }
            }
        };
        let commit = self.on_commit.clone();

        // the knob's center: Chromium keeps the thumb inside the track (half a knob from each end)
        let knob_center = move |b: Bounds<Pixels>| -> gpui::Point<Pixels> {
            if vertical {
                let h = b.size.height;
                point(b.origin.x + b.size.width / 2.0, b.origin.y + h - px(base_knob / 2.0) - (h - px(base_knob)) * k)
            } else {
                point(b.origin.x + px(base_knob / 2.0) + (b.size.width - px(base_knob)) * k, b.origin.y + b.size.height / 2.0)
            }
        };

        let mut el = div()
            .id(self.test_id.clone())
            .accessibility_id(self.test_id.clone())
            .role(gpui::Role::Slider)
            .aria_label(self.label.clone())
            .aria_numeric_value(value as f64)
            .aria_min_numeric_value(min as f64)
            .aria_max_numeric_value(max as f64)
            .aria_numeric_value_step(step as f64)
            .track_focus(&focus)
            .relative()
            .font(ui_font());
        el = if vertical { el.w(px(HEIGHT)).h_full().min_h(px(tokens::HIT)) } else { el.h(px(HEIGHT)).min_w(px(tokens::HIT)) };
        el.style().refine(&self.style);
        // track and fill
        let mut rail = div().absolute().rounded(px(tokens::R_PILL)).bg(color(self.rest)).overflow_hidden();
        let mut filled = div().absolute().bg(color(self.fill));
        if vertical {
            rail = rail.top_0().bottom_0().w(px(track)).left(gpui::relative(0.5)).ml(px(-track / 2.0));
            filled = filled.left_0().right_0().bottom_0().h(gpui::relative(k));
        } else {
            rail = rail.left_0().right_0().h(px(track)).top(gpui::relative(0.5)).mt(px(-track / 2.0));
            filled = filled.top_0().bottom_0().left_0().w(gpui::relative(k));
        }
        el = el.child(rail.child(filled));
        // the A–B band (.pl-ab: 0.5rem tall, radius 4, the green at 45 %, at least 2 px)
        if let Some((a, b)) = self.band {
            let (a, b) = (((a.min(b) - min) / (max - min)).clamp(0.0, 1.0), ((a.max(b) - min) / (max - min)).clamp(0.0, 1.0));
            el = el.child(
                div()
                    .absolute()
                    .top(gpui::relative(0.5))
                    .mt(px(-4.0))
                    .h(px(8.0))
                    .left(gpui::relative(a))
                    .w(gpui::relative(b - a))
                    .min_w(px(2.0))
                    .rounded(px(tokens::R_4))
                    .bg(color(0x5ad29673)),
            );
        }
        // the knob, and the drag/hover bookkeeping, drawn where the layout put the bar
        let drag_paint = drag.clone();
        let set_paint = set.clone();
        let commit_paint = commit.clone();
        let disabled = self.disabled;
        el = el.child(
            canvas(
                |_, _, _| {},
                move |bounds, _, window, _| {
                    let b = bounds;
                    let center = knob_center(b);
                    let half = px(knob / 2.0);
                    let kb = Bounds { origin: point(center.x - half, center.y - half), size: gpui::size(half * 2.0, half * 2.0) };
                    // 0 1px 3px rgb(0 0 0 / 0.36)
                    window.paint_drop_shadows(
                        kb,
                        gpui::Corners::all(half),
                        &[gpui::BoxShadow {
                            color: color(tokens::C_SHADE_2),
                            offset: point(px(0.), px(1.)),
                            blur_radius: px(3.),
                            spread_radius: px(0.),
                            inset: false,
                        }],
                    );
                    if ring {
                        let r = Bounds { origin: point(kb.origin.x - px(2.), kb.origin.y - px(2.)), size: gpui::size(kb.size.width + px(4.), kb.size.height + px(4.)) };
                        window.paint_quad(gpui::fill(r, color(0xffffffd9)).corner_radii(half + px(2.)));
                    }
                    window.paint_quad(gpui::fill(kb, color(tokens::C_WHITE)).corner_radii(half));
                    if disabled {
                        return;
                    }
                    let st = drag_paint.clone();
                    let set = set_paint.clone();
                    window.on_mouse_event(move |e: &MouseMoveEvent, phase, window, cx| {
                        if !phase.bubble() {
                            return;
                        }
                        let s = *st.read(cx);
                        if s.held {
                            set(value_at(fraction(e.position, b, vertical), min, max, step), window, cx);
                        }
                        let over = b.contains(&e.position);
                        let hover = (over || s.held).then(|| fraction(e.position, b, vertical));
                        if hover != s.hover {
                            st.update(cx, |s, cx| {
                                s.hover = hover;
                                cx.notify();
                            });
                            window.refresh();
                        }
                    });
                    let st = drag_paint.clone();
                    let commit = commit_paint.clone();
                    window.on_mouse_event(move |e: &MouseUpEvent, phase, window, cx| {
                        if phase.bubble() && st.read(cx).held {
                            st.update(cx, |s, cx| {
                                s.held = false;
                                cx.notify();
                            });
                            if let Some(f) = &commit {
                                f(value_at(fraction(e.position, b, vertical), min, max, step), window, cx);
                            }
                            window.refresh();
                        }
                    });
                },
            )
            .absolute()
            .top_0()
            .left_0()
            .size_full(),
        );
        // the value under the pointer
        if let (Some(h), Some(f), false) = (d.hover, &self.hover_text, vertical) {
            if !self.disabled {
                el = el.child(centered_above(h, 21.6, super::tooltip::bubble(f(value_at(h, min, max, step)))));
            }
        }
        if self.dim {
            el = el.opacity(0.45);
        }
        if self.disabled {
            el = el.opacity(0.5);
        } else {
            let st = drag.clone();
            let set_down = set.clone();
            let focus_down = focus.clone();
            let key_set = set.clone();
            let key_commit = commit.clone();
            // a bar you click or drag: the pointing hand, like every other control (QA C1003: the
            // resize arrows of its axis read as «this resizes something»)
            el = el.cursor(gpui::CursorStyle::PointingHand);
            el = el
                .on_mouse_down(MouseButton::Left, move |e, w, cx| {
                    cx.stop_propagation();
                    focus_down.focus(w, cx);
                    let b = st.read(cx).bounds;
                    st.update(cx, |s, cx| {
                        s.held = true;
                        cx.notify();
                    });
                    if let Some(b) = b {
                        set_down(value_at(fraction(e.position, b, vertical), min, max, step), w, cx);
                    }
                    w.refresh();
                })
                .on_hover({
                    let st = drag.clone();
                    move |over, w, cx| {
                        if !*over && !st.read(cx).held {
                            st.update(cx, |s, cx| {
                                s.hover = None;
                                cx.notify();
                            });
                            w.refresh();
                        }
                    }
                })
                .on_key_down(move |e: &KeyDownEvent, w, cx| {
                    if kit::modified(e) {
                        return;
                    }
                    if let Some(v) = key_value(kit::key(e), value, min, max, step) {
                        cx.stop_propagation();
                        key_set(v, w, cx);
                        if let Some(f) = &key_commit {
                            f(v, w, cx);
                        }
                    }
                });
            if let Some(f) = self.on_right_click.clone() {
                let st = drag.clone();
                el = el.on_mouse_down(MouseButton::Right, move |e: &gpui::MouseDownEvent, w, cx| {
                    if let Some(b) = st.read(cx).bounds {
                        cx.stop_propagation();
                        f(value_at(fraction(e.position, b, vertical), min, max, step), e.position, w, cx);
                    }
                });
            }
        }
        // remember the bar's bounds for the next mouse-down (from the registry: last frame)
        if let Some(n) = registry::find(window, &self.test_id) {
            drag.update(cx, |s, _| s.bounds = Some(n.bounds));
        }
        el.child(registry::overlay(
            Meta::new(self.test_id, Role::Slider).tab(self.tab_index, &focus).label(self.label),
        ))
    }
}

/// `child` centered on `k` (0–1) of the width, its bottom `bottom` px above the element's bottom
/// (CSS `left: k%; translate: -50% 0`): a zero-width flex box centers what overflows it.
pub(crate) fn centered_above(k: f32, bottom: f32, child: impl IntoElement) -> gpui::Div {
    div()
        .absolute()
        .bottom(px(bottom))
        .left(gpui::relative(k))
        .w(px(0.))
        .flex()
        .justify_center()
        .child(child)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_step_like_a_range_input() {
        assert_eq!(key_value("right", 50., 0., 100., 1.), Some(51.));
        assert_eq!(key_value("down", 0., 0., 100., 1.), Some(0.));
        assert_eq!(key_value("pageup", 50., 0., 100., 1.), Some(60.));
        assert!((key_value("pagedown", 3., 0., 12., 1.).unwrap() - 1.8).abs() < 1e-5);
        assert_eq!(key_value("end", 3., 0., 12., 1.), Some(12.));
        assert_eq!(key_value("a", 3., 0., 12., 1.), None);
    }

    #[test]
    fn values_snap_to_the_step() {
        assert_eq!(value_at(0.5, 0., 1000., 1.), 500.);
        assert_eq!(value_at(0.33, -12., 12., 1.), -4.);
        assert_eq!(value_at(2.0, 0., 10., 1.), 10.);
    }
}
