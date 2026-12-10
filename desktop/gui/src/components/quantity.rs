//! Quantity (glass-midas `gm-quantity`, a stepper): a pill of `--gm-chip-fill`, a round step
//! button at each end and the number in the middle (600, tabular).
//!
//! Three tab stops, like the web: «uno menos» (`<id>-less`, `tab_index`), the number (`<id>`, a
//! spin button, `tab_index + 1`) and «uno más» (`<id>-more`, `tab_index + 2`). On the number:
//! ↑/↓ a step, PageUp/PageDown ten, Home/End the ends, digits type a new value (a pause of a
//! second starts over), Backspace erases. A button at its end is disabled, as gm-quantity does.

use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{div, prelude::*, px, App, FontWeight, IntoElement, KeyDownEvent, RenderOnce, SharedString, Window};

use super::icon::{Icon, IconKind};
use super::kit::{self, lh};
use super::{focus_handle, ui_font_weight};
use crate::registry::{self, Meta, Role};
use crate::{color, tokens};

type OnChange = Rc<dyn Fn(f64, &mut Window, &mut App)>;

pub const STEP_SIZE: f32 = 36.0;
pub const NUMBER_W: f32 = 44.0;

#[derive(Clone, Default)]
struct Typed {
    text: String,
    at: Option<Instant>,
}

#[derive(IntoElement)]
pub struct Quantity {
    test_id: SharedString,
    tab_index: isize,
    label: SharedString,
    value: f64,
    min: f64,
    max: f64,
    step: f64,
    disabled: bool,
    less_label: SharedString,
    more_label: SharedString,
    on_change: Option<OnChange>,
}

impl Quantity {
    /// `label` names the number ("Calidad de imagen").
    pub fn new(test_id: impl Into<SharedString>, tab_index: isize, label: impl Into<SharedString>, value: f64) -> Self {
        Self {
            test_id: test_id.into(),
            tab_index,
            label: label.into(),
            value,
            min: f64::NEG_INFINITY,
            max: f64::INFINITY,
            step: 1.0,
            disabled: false,
            less_label: "Uno menos".into(),
            more_label: "Uno más".into(),
            on_change: None,
        }
    }
    pub fn range(mut self, min: f64, max: f64) -> Self {
        self.min = min;
        self.max = max;
        self
    }
    pub fn step(mut self, s: f64) -> Self {
        self.step = s.abs().max(f64::EPSILON);
        self
    }
    pub fn disabled(mut self, on: bool) -> Self {
        self.disabled = on;
        self
    }
    /// The buttons' names (gm-quantity's `label-decrease` / `label-increase`).
    pub fn step_labels(mut self, less: impl Into<SharedString>, more: impl Into<SharedString>) -> Self {
        self.less_label = less.into();
        self.more_label = more.into();
        self
    }
    pub fn on_change(mut self, f: impl Fn(f64, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(f));
        self
    }
}

/// Where a key on the number moves `v`.
pub fn key_value(key: &str, v: f64, min: f64, max: f64, step: f64) -> Option<f64> {
    let next = match key {
        "up" => v + step,
        "down" => v - step,
        "pageup" => v + step * 10.0,
        "pagedown" => v - step * 10.0,
        "home" if min.is_finite() => min,
        "end" if max.is_finite() => max,
        _ => return None,
    };
    Some(next.clamp(min, max))
}

fn shown(v: f64) -> SharedString {
    if v.fract() == 0.0 {
        format!("{}", v as i64).into()
    } else {
        format!("{v}").into()
    }
}

#[allow(clippy::too_many_arguments)]
fn step_button(
    id: SharedString,
    tab: isize,
    label: SharedString,
    icon: IconKind,
    enabled: bool,
    to: f64,
    on_change: Option<OnChange>,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement {
    let focus = focus_handle(&id, tab, window, cx);
    let ring = enabled && kit::focus_visible(&focus, window);
    let mut b = div()
        .id(id.clone())
        .accessibility_id(id.clone())
        .role(gpui::Role::Button)
        .aria_label(label.clone())
        .track_focus(&focus)
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(STEP_SIZE))
        .rounded(px(tokens::R_PILL))
        .child(Icon::new(icon).size(16.));
    if enabled {
        b = b.cursor_pointer().hover(|s| s.bg(color(tokens::GM_CHIP_FILL_HOVER)));
        if let Some(f) = on_change {
            b = b.on_click(move |_, w, cx| f(to, w, cx));
        }
    } else {
        b = b.opacity(0.35);
    }
    if ring {
        b = b.child(kit::focus_ring_el(STEP_SIZE / 2.0));
    }
    b.child(registry::overlay(Meta::new(id, Role::Button).tab(tab, &focus).label(label).enabled(enabled)))
}

impl RenderOnce for Quantity {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let id = self.test_id.clone();
        let (v, min, max, step) = (self.value, self.min, self.max, self.step);
        let less = step_button(
            format!("{id}-less").into(),
            self.tab_index,
            self.less_label.clone(),
            IconKind::Minus,
            !self.disabled && v > min,
            (v - step).clamp(min, max),
            self.on_change.clone(),
            window,
            cx,
        );
        let more = step_button(
            format!("{id}-more").into(),
            self.tab_index + 2,
            self.more_label.clone(),
            IconKind::Plus,
            !self.disabled && v < max,
            (v + step).clamp(min, max),
            self.on_change.clone(),
            window,
            cx,
        );
        let tab = self.tab_index + 1;
        let focus = focus_handle(&id, tab, window, cx);
        let typed = kit::keyed(&id, "typed", window, cx, Typed::default);
        let ring = !self.disabled && kit::focus_visible(&focus, window);
        let on_change = self.on_change.clone();
        let disabled = self.disabled;
        let mut number = div()
            .id(id.clone())
            .accessibility_id(id.clone())
            .role(gpui::Role::SpinButton)
            .aria_label(self.label.clone())
            .aria_numeric_value(v)
            .track_focus(&focus)
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .w(px(NUMBER_W))
            .min_h(px(tokens::HIT_MIN))
            .font(ui_font_weight(FontWeight::SEMIBOLD))
            .text_size(px(16.))
            .line_height(lh(16.))
            .child(shown(v));
        if ring {
            number = number.child(kit::focus_ring_el(6.));
        }
        if !disabled {
            number = number.on_key_down(move |e: &KeyDownEvent, w, cx| {
                if kit::modified(e) {
                    return;
                }
                let k = kit::key(e);
                let set = |n: f64, w: &mut Window, cx: &mut App| {
                    if let Some(f) = &on_change {
                        f(n, w, cx);
                    }
                };
                if let Some(n) = key_value(k, v, min, max, step) {
                    cx.stop_propagation();
                    typed.update(cx, |t, _| t.text.clear());
                    set(n, w, cx);
                } else if k.len() == 1 && k.chars().all(|c| c.is_ascii_digit()) || k == "backspace" || k == "-" {
                    cx.stop_propagation();
                    let now = Instant::now();
                    let t = typed.read(cx).clone();
                    let fresh = t.at.is_some_and(|at| now.duration_since(at) < Duration::from_secs(1));
                    let mut text = if fresh { t.text } else { String::new() };
                    if k == "backspace" {
                        if !fresh {
                            text = shown(v).to_string();
                        }
                        text.pop();
                    } else {
                        text.push_str(k);
                    }
                    if let Ok(n) = text.parse::<f64>() {
                        set(n.clamp(min, max), w, cx);
                    }
                    typed.update(cx, |t, _| {
                        t.text = text;
                        t.at = Some(now);
                    });
                }
            });
        }
        let number = number.child(registry::overlay(Meta::new(id.clone(), Role::Spin).tab(tab, &focus).label(self.label.clone()).enabled(!disabled)));
        div()
            .id(SharedString::from(format!("{id}-pill")))
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .p(px(3.2))
            .rounded(px(tokens::R_PILL))
            .bg(color(tokens::GM_CHIP_FILL))
            .text_color(color(tokens::GM_INK))
            .child(less)
            .child(number)
            .child(more)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_step_and_stop_at_the_ends() {
        assert_eq!(key_value("up", 90., 1., 100., 5.), Some(95.));
        assert_eq!(key_value("up", 98., 1., 100., 5.), Some(100.));
        assert_eq!(key_value("pagedown", 90., 1., 100., 5.), Some(40.));
        assert_eq!(key_value("home", 90., 1., 100., 5.), Some(1.));
        assert_eq!(key_value("home", 9., f64::NEG_INFINITY, 100., 1.), None);
        assert_eq!(shown(90.0), "90");
    }
}
