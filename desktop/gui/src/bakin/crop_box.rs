//! «Ajustar encuadre» (`#frame-box`, `openFrame`, `wireFrame`): the photo with a box the shape
//! of the monitor; outside it the photo darkens. Only the side that's cut moves: drag it, or the
//! arrows (2 %, Shift 10 %). The hint under it says what to do, or that the photo already has the
//! monitor's shape. The focus is (fx, fy) in 0..=1, the box's place along each free axis.

use std::rc::Rc;

use gpui::{div, prelude::*, px, App, IntoElement, KeyDownEvent, MouseButton, MouseDownEvent, RenderOnce, SharedString, Window};

use super::{bounds_cell, drag_layer};
use crate::components::focus_handle;
use crate::registry::{self, Meta, Role};
use crate::{color, images, tokens};

/// The box inside a `w`×`h` picture for a monitor of aspect `ar` (`frameBox`): (box w, box h).
pub fn box_size(w: f32, h: f32, ar: f32) -> (f32, f32) {
    if w / h > ar {
        (h * ar, h)
    } else {
        (w, w / ar)
    }
}

/// Which axis moves: 'x', 'y' or none (the photo already has the monitor's shape).
pub fn axis(w: f32, h: f32, ar: f32) -> Option<char> {
    let (bw, bh) = box_size(w, h, ar);
    if w - bw > 1.0 {
        Some('x')
    } else if h - bh > 1.0 {
        Some('y')
    } else {
        None
    }
}

/// The arrow keys: 2 %, with Shift 10 %, clamped.
pub fn nudge(f: (f32, f32), key: &str, shift: bool) -> Option<(f32, f32)> {
    let s = if shift { 0.1 } else { 0.02 };
    let (dx, dy) = match key {
        "left" => (-s, 0.0),
        "right" => (s, 0.0),
        "up" => (0.0, -s),
        "down" => (0.0, s),
        _ => return None,
    };
    Some(((f.0 + dx).clamp(0.0, 1.0), (f.1 + dy).clamp(0.0, 1.0)))
}

type OnMove = Rc<dyn Fn((f32, f32), &mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct CropBox {
    test_id: SharedString,
    tab_index: isize,
    picture: SharedString,
    w: f32,
    h: f32,
    aspect: f32,
    focus: (f32, f32),
    on_move: Option<OnMove>,
}

impl CropBox {
    /// The photo drawn at `w`×`h`; the monitor's aspect (width / height).
    pub fn new(test_id: impl Into<SharedString>, tab_index: isize, picture: impl Into<SharedString>, w: f32, h: f32, aspect: f32) -> Self {
        Self { test_id: test_id.into(), tab_index, picture: picture.into(), w, h, aspect, focus: (0.5, 0.5), on_move: None }
    }
    pub fn focus(mut self, f: (f32, f32)) -> Self {
        self.focus = f;
        self
    }
    pub fn on_move(mut self, f: impl Fn((f32, f32), &mut Window, &mut App) + 'static) -> Self {
        self.on_move = Some(Rc::new(f));
        self
    }

    pub fn hint(w: f32, h: f32, ar: f32) -> &'static str {
        if axis(w, h, ar).is_some() {
            "Arrastra el recuadro: es lo que va a verse en ese monitor."
        } else {
            "La foto ya tiene la forma de ese monitor: se ve entera."
        }
    }
}

#[derive(Clone, Copy, Default)]
struct Drag {
    on: bool,
    x: f32,
    y: f32,
    fx: f32,
    fy: f32,
}

impl RenderOnce for CropBox {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let box_id: SharedString = format!("{}-box", self.test_id).into();
        let focus = focus_handle(&box_id, self.tab_index, window, cx);
        let cell = bounds_cell(&self.test_id, window, cx);
        let drag = window.use_keyed_state(gpui::ElementId::Name(format!("{}#drag", self.test_id).into()), cx, |_, _| Drag::default());
        let (w, h, ar) = (self.w, self.h, self.aspect);
        let (bw, bh) = box_size(w, h, ar);
        let ax = axis(w, h, ar);
        let (fx, fy) = self.focus;
        let (left, top) = ((w - bw) * fx, (h - bh) * fy);

        // the shade outside (`box-shadow: 0 0 0 100vmax --c-shade-3`): four bands around the box
        // (a GPUI shadow also fills under its element)
        let band = |l: f32, t: f32, bw_: f32, bh_: f32| div().absolute().left(px(l)).top(px(t)).w(px(bw_)).h(px(bh_)).bg(color(tokens::C_SHADE_3));
        let shade = [
            band(0.0, 0.0, w, top),
            band(0.0, top + bh, w, (h - top - bh).max(0.0)),
            band(0.0, top, left, bh),
            band(left + bw, top, (w - left - bw).max(0.0), bh),
        ];
        let mut frame = div()
            .id(box_id.clone())
            .accessibility_id(box_id.clone())
            .role(gpui::Role::Slider)
            .aria_label("Encuadre: arrastra o usa las flechas")
            .track_focus(&focus)
            .absolute()
            .left(px(left))
            .top(px(top))
            .w(px(bw))
            .h(px(bh))
            .rounded(px(tokens::R_8))
            .border_2()
            .border_color(color(tokens::C_INK_STRONG))
            // it moves the frame, it doesn't resize anything: the hand (QA C1003)
            .when(ax.is_some(), |d| d.cursor(gpui::CursorStyle::PointingHand))
            // focus: `outline: 2px solid --c-ok; offset 2px`
            .focus_visible(|s| s.border_color(color(tokens::C_OK)));
        if let Some(f) = self.on_move.clone() {
            let d = drag.clone();
            frame = frame.on_mouse_down(MouseButton::Left, move |e: &MouseDownEvent, w, cx| {
                d.update(cx, |d, _| *d = Drag { on: true, x: f32::from(e.position.x), y: f32::from(e.position.y), fx, fy });
                w.refresh();
            });
            frame = frame.on_key_down(move |e: &KeyDownEvent, w, cx| {
                if let Some(n) = nudge((fx, fy), e.keystroke.key.as_str(), e.keystroke.modifiers.shift) {
                    cx.stop_propagation();
                    // only the side that's cut moves
                    let n = match ax {
                        Some('x') => (n.0, fy),
                        Some('y') => (fx, n.1),
                        _ => (fx, fy),
                    };
                    f(n, w, cx);
                }
            });
        }
        // a frame you drag (or move with the arrows): the hand, not the text beam (QA C1003)
        let frame = frame.child(registry::overlay(Meta::new(box_id, Role::Input).tab(self.tab_index, &focus).label("Encuadre").cursor(gpui::CursorStyle::PointingHand)));

        let mut stage = div()
            .id(self.test_id.clone())
            .relative()
            .flex_none()
            .w(px(w))
            .h(px(h))
            .rounded(px(tokens::R_12))
            .overflow_hidden()
            .child(images::thumb(&self.picture, w, h, window, cx).rounded(px(tokens::R_12)))
            .children(shade)
            .child(frame)
            .child(cell.track());
        let st = *drag.read(cx);
        if st.on {
            if let Some(f) = self.on_move.clone() {
                let d2 = drag.clone();
                stage = stage.child(drag_layer(
                    move |e, win, cx| {
                        let (mut nx, mut ny) = (st.fx, st.fy);
                        if w - bw > 1.0 {
                            nx = (st.fx + (f32::from(e.position.x) - st.x) / (w - bw)).clamp(0.0, 1.0);
                        }
                        if h - bh > 1.0 {
                            ny = (st.fy + (f32::from(e.position.y) - st.y) / (h - bh)).clamp(0.0, 1.0);
                        }
                        f((nx, ny), win, cx);
                    },
                    move |_, win, cx| {
                        d2.update(cx, |d, _| d.on = false);
                        win.refresh();
                    },
                ));
            }
        }
        stage.child(registry::overlay(Meta::new(self.test_id, Role::Region).label("Ajustar encuadre")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_box_takes_the_monitors_shape_and_only_the_cut_side_moves() {
        // a 16:9 photo on a vertical monitor: the box is tall, it moves sideways
        let (bw, bh) = box_size(320.0, 180.0, 9.0 / 16.0);
        assert!((bh - 180.0).abs() < 0.01 && (bw - 101.25).abs() < 0.01);
        assert_eq!(axis(320.0, 180.0, 9.0 / 16.0), Some('x'));
        // same shape: nothing to move
        assert_eq!(axis(320.0, 180.0, 16.0 / 9.0), None);
        // a 16:9 photo on a 21:9 monitor: it moves up and down
        assert_eq!(axis(320.0, 180.0, 21.0 / 9.0), Some('y'));
        let (x, y) = nudge((0.5, 0.5), "right", false).unwrap();
        assert!((x - 0.52).abs() < 1e-6 && y == 0.5);
        assert_eq!(nudge((0.95, 0.5), "right", true), Some((1.0, 0.5)));
        assert_eq!(nudge((0.5, 0.5), "a", false), None);
    }
}
