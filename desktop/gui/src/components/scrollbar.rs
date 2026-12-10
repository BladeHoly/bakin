//! ScrollArea: what scrolls in Bakin (the columns, dialogs, logs) with app.css' one scrollbar
//! style: `scrollbar-width: thin; scrollbar-color: var(--c-line-strong) transparent`. The bar sits
//! in **its own column** at the right (the content never runs under it, and it never sits under
//! the window controls: app.css «each scrollbar stays in its own column»), only while there's
//! something to scroll. The thumb follows the wheel, drags, and a click on the track pages.
//!
//! The bar isn't a tab stop (no scrollbar is; the keyboard scrolls the focused content), and
//! it's thinner than 24 px like every thin scrollbar: the exception DESIGN §2 allows for it is
//! written down in RESULTS.md.

use gpui::{
    canvas, div, point, prelude::*, px, AnyElement, App, Bounds, IntoElement, ListState, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, ParentElement, Pixels, RenderOnce, ScrollEvent, ScrollHandle, SharedString, Window,
};

use super::kit;

/// Keeps the newly focused control in view: when Tab moves the focus to something outside what
/// `handle` shows (above or below), the area scrolls just enough, with 8 px to spare (what a
/// browser does for `:focus`). Call it while rendering the area; it reads the last frame's
/// registry. `key` names the area (its last focused id is kept per area).
pub fn follow_focus(key: &SharedString, handle: &ScrollHandle, window: &mut Window, cx: &mut App) {
    // (the id last followed, frames left): a few frames after each focus change, because what
    // holds the control may move it too (the lyrics centre the focused line); after that the
    // wheel is free to scroll it away
    let last = kit::keyed(key, "follow", window, cx, || (SharedString::default(), 0u8));
    // the focus as it is now (the snapshot is the last frame: Tab may have moved it since)
    let Some(n) = registry::snapshot(window).into_iter().find(|n| n.focus.as_ref().is_some_and(|f| f.is_focused(window))) else { return };
    let (id, left) = last.read(cx).clone();
    let left = if id == n.id { left } else { 4 };
    if left == 0 {
        return;
    }
    last.update(cx, |l, _| *l = (n.id.clone(), left - 1));
    window.refresh();
    let area = handle.bounds();
    let b = n.bounds;
    // only what lies in this area's column, and an area that has been laid out
    if area.size.height <= px(0.) || b.right() <= area.left() || b.left() >= area.right() {
        return;
    }
    let margin = px(tokens::SP_8);
    let mut off = handle.offset();
    if b.bottom() > area.bottom() {
        off.y -= b.bottom() - area.bottom() + margin;
    } else if b.top() < area.top() {
        off.y += area.top() - b.top() + margin;
    } else {
        return;
    }
    let max = handle.max_offset().y;
    off.y = off.y.min(px(0.)).max(-max);
    handle.set_offset(off);
    window.refresh();
}
use crate::registry::{self, Meta, Role};
use crate::{color, tokens};

/// The bar's column (Chromium's thin scrollbar on Windows) and the thumb inside it.
pub const GUTTER: f32 = 11.0;
pub const THUMB_W: f32 = 6.0;
pub const THUMB_MIN: f32 = 20.0;
/// Each arrow button's height (the track is the column minus both).
pub const ARROW: f32 = 12.0;

/// The two arrows: small triangles in the bar's color, centered at each end of the column.
fn paint_arrows(gutter: Bounds<Pixels>, window: &mut Window) {
    let cx = gutter.origin.x + gutter.size.width / 2.0;
    let (w, h) = (px(5.), px(3.));
    let tri = |tip_y: Pixels, down: bool| -> Option<gpui::Path<Pixels>> {
        let base_y = if down { tip_y - h } else { tip_y + h };
        let mut b = gpui::PathBuilder::fill();
        b.move_to(point(cx, tip_y));
        b.line_to(point(cx + w / 2.0, base_y));
        b.line_to(point(cx - w / 2.0, base_y));
        b.close();
        b.build().ok()
    };
    let top = gutter.origin.y + px(ARROW / 2.0 - 1.5);
    let bottom = gutter.origin.y + gutter.size.height - px(ARROW / 2.0 - 1.5);
    for (y, down) in [(top, false), (bottom, true)] {
        if let Some(p) = tri(y, down) {
            window.paint_path(p, color(tokens::C_LINE_STRONG));
        }
    }
}

#[derive(Clone, Default)]
struct Drag {
    /// Where the thumb was grabbed: pointer y minus the thumb's top.
    grab: Option<Pixels>,
}

#[derive(IntoElement)]
pub struct ScrollArea {
    test_id: SharedString,
    children: Vec<AnyElement>,
    style: gpui::StyleRefinement,
}

impl ScrollArea {
    pub fn new(test_id: impl Into<SharedString>) -> Self {
        Self { test_id: test_id.into(), children: Vec::new(), style: Default::default() }
    }
}

impl ParentElement for ScrollArea {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements)
    }
}

impl Styled for ScrollArea {
    fn style(&mut self) -> &mut gpui::StyleRefinement {
        &mut self.style
    }
}

/// The thumb's place in the track: (top, height), for a viewport of `view` px showing content of
/// `content` px scrolled `scrolled` px down, in a track of `track` px.
pub fn thumb(view: f32, content: f32, scrolled: f32, track: f32) -> Option<(f32, f32)> {
    if content <= view + 0.5 || track <= 0.0 {
        return None;
    }
    let h = (track * view / content).clamp(THUMB_MIN.min(track), track);
    let max_scroll = content - view;
    let top = (track - h) * (scrolled / max_scroll).clamp(0.0, 1.0);
    Some((top, h))
}

impl RenderOnce for ScrollArea {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let handle = kit::keyed(&self.test_id, "scroll", window, cx, ScrollHandle::new).read(cx).clone();
        follow_focus(&self.test_id, &handle, window, cx);
        let drag = kit::keyed(&self.test_id, "drag", window, cx, Drag::default);
        let bar_id: SharedString = format!("{}-bar", self.test_id).into();
        let view = f32::from(handle.bounds().size.height);
        let shows = f32::from(handle.max_offset().y) > 0.5;
        let mut root = div().id(SharedString::from(format!("{}-area", self.test_id))).relative().flex().min_h(px(0.));
        root.style().refine(&self.style);
        let content = div()
            .id(self.test_id.clone())
            .accessibility_id(self.test_id.clone())
            .relative()
            .flex_1()
            .min_w(px(0.))
            .flex()
            .flex_col()
            .overflow_y_scroll()
            .track_scroll(&handle)
            .children(self.children)
            .child(registry::overlay(Meta::new(self.test_id.clone(), Role::Region)));
        root = root.child(content);
        if shows {
            let h = handle.clone();
            let d = drag.clone();
            root = root.child(
                div()
                    .id(bar_id.clone())
                    .relative()
                    .flex_none()
                    .w(px(GUTTER))
                    .child(
                        canvas(|_, _, _| {}, move |gutter: Bounds<Pixels>, _, window, _| {
                            // read at paint time: the wheel moves the offset between renders
                            let view = f32::from(h.bounds().size.height);
                            let max = f32::from(h.max_offset().y);
                            let scrolled = -f32::from(h.offset().y);
                            // Chromium's thin bar keeps its two small arrow buttons, one at each end
                            let track = Bounds {
                                origin: point(gutter.origin.x, gutter.origin.y + px(ARROW)),
                                size: gpui::size(gutter.size.width, (gutter.size.height - px(2.0 * ARROW)).max(px(0.))),
                            };
                            paint_arrows(gutter, window);
                            let th = f32::from(track.size.height);
                            let Some((top, height)) = thumb(view, view + max, scrolled, th) else { return };
                            let tb = Bounds {
                                origin: point(track.origin.x + px((GUTTER - THUMB_W) / 2.0), track.origin.y + px(top)),
                                size: gpui::size(px(THUMB_W), px(height)),
                            };
                            window.paint_quad(gpui::fill(tb, color(tokens::C_LINE_STRONG)).corner_radii(px(THUMB_W / 2.0)));
                            let to_offset = move |thumb_top: f32| -> f32 {
                                let free = (th - height).max(1.0);
                                (thumb_top / free).clamp(0.0, 1.0) * max
                            };
                            let (h1, d1) = (h.clone(), d.clone());
                            window.on_mouse_event(move |e: &MouseDownEvent, phase, window, cx| {
                                if !phase.bubble() || e.button != MouseButton::Left || !gutter.contains(&e.position) {
                                    return;
                                }
                                cx.stop_propagation();
                                let y = e.position.y - track.origin.y;
                                if !track.contains(&e.position) {
                                    // an arrow: a line (40 px) that way
                                    let dir = if e.position.y < track.origin.y { -1.0 } else { 1.0 };
                                    h1.set_offset(point(px(0.), px(-(scrolled + dir * 40.0).clamp(0.0, max))));
                                } else if tb.contains(&e.position) {
                                    d1.update(cx, |s, _| s.grab = Some(y - px(top)));
                                } else {
                                    // a page toward the click
                                    let page = if f32::from(y) < top { -view } else { view };
                                    let next = (scrolled + page * 0.9).clamp(0.0, max);
                                    h1.set_offset(point(px(0.), px(-next)));
                                }
                                window.refresh();
                            });
                            let (h2, d2) = (h.clone(), d.clone());
                            window.on_mouse_event(move |e: &MouseMoveEvent, phase, window, cx| {
                                if !phase.bubble() {
                                    return;
                                }
                                if let Some(grab) = d2.read(cx).grab {
                                    let y = f32::from(e.position.y - track.origin.y - grab);
                                    h2.set_offset(point(px(0.), px(-to_offset(y))));
                                    window.refresh();
                                }
                            });
                            let d3 = d.clone();
                            window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
                                if phase.bubble() && d3.read(cx).grab.is_some() {
                                    d3.update(cx, |s, _| s.grab = None);
                                }
                            });
                        })
                        .size_full(),
                    )
                    .child(registry::overlay(Meta::new(bar_id, Role::Scrollbar))),
            );
        }
        // the handle learns its sizes while painting: draw once more if the bar's need changed
        let was = kit::keyed(&self.test_id, "shown", window, cx, || false);
        if *was.read(cx) != shows {
            was.update(cx, |w, _| *w = shows);
        }
        if view == 0.0 {
            window.request_animation_frame();
        }
        root
    }
}

/// The same thin bar for a virtual `list` (GPUI's `ListState`: Música's songs, Cola, the
/// cards): a column of its own, [`GUTTER`] wide, put by the owner where the web's column bar is
/// (right of the card, B13). Only while there's something to scroll ([`ListScrollbar::shows`]);
/// the wheel over it scrolls the list, the thumb drags, a click on the track pages, the arrows
/// step a line.
#[derive(IntoElement)]
pub struct ListScrollbar {
    test_id: SharedString,
    state: ListState,
}

impl ListScrollbar {
    pub fn new(test_id: impl Into<SharedString>, state: ListState) -> Self {
        Self { test_id: test_id.into(), state }
    }
    /// The list is longer than what it shows (as measured so far).
    pub fn shows(state: &ListState) -> bool {
        f32::from(state.max_offset_for_scrollbar().y) > 0.5
    }
}

impl RenderOnce for ListScrollbar {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let drag = kit::keyed(&self.test_id, "drag", window, cx, Drag::default);
        let st = self.state.clone();
        let wheel = self.state.clone();
        div()
            .id(self.test_id.clone())
            .relative()
            .flex_none()
            .w(px(GUTTER))
            .h_full()
            .on_scroll(move |e: &ScrollEvent, window, _| {
                let d = e.delta.pixel_delta(px(20.));
                wheel.scroll_by(-d.y);
                window.refresh();
            })
            .child(
                canvas(|_, _, _| {}, move |gutter: Bounds<Pixels>, _, window, _| {
                    let h = st.clone();
                    let view = f32::from(h.viewport_bounds().size.height);
                    let max = f32::from(h.max_offset_for_scrollbar().y);
                    let scrolled = -f32::from(h.scroll_px_offset_for_scrollbar().y);
                    let track = Bounds {
                        origin: point(gutter.origin.x, gutter.origin.y + px(ARROW)),
                        size: gpui::size(gutter.size.width, (gutter.size.height - px(2.0 * ARROW)).max(px(0.))),
                    };
                    paint_arrows(gutter, window);
                    let th = f32::from(track.size.height);
                    let Some((top, height)) = thumb(view, view + max, scrolled, th) else { return };
                    let tb = Bounds {
                        origin: point(track.origin.x + px((GUTTER - THUMB_W) / 2.0), track.origin.y + px(top)),
                        size: gpui::size(px(THUMB_W), px(height)),
                    };
                    window.paint_quad(gpui::fill(tb, color(tokens::C_LINE_STRONG)).corner_radii(px(THUMB_W / 2.0)));
                    let to_offset = move |thumb_top: f32| -> f32 {
                        let free = (th - height).max(1.0);
                        (thumb_top / free).clamp(0.0, 1.0) * max
                    };
                    let (h1, d1) = (h.clone(), drag.clone());
                    window.on_mouse_event(move |e: &MouseDownEvent, phase, window, cx| {
                        if !phase.bubble() || e.button != MouseButton::Left || !gutter.contains(&e.position) {
                            return;
                        }
                        cx.stop_propagation();
                        let y = e.position.y - track.origin.y;
                        if !track.contains(&e.position) {
                            let dir = if e.position.y < track.origin.y { -1.0 } else { 1.0 };
                            h1.set_offset_from_scrollbar(point(px(0.), px(-(scrolled + dir * 40.0).clamp(0.0, max))));
                        } else if tb.contains(&e.position) {
                            h1.scrollbar_drag_started();
                            d1.update(cx, |s, _| s.grab = Some(y - px(top)));
                        } else {
                            let page = if f32::from(y) < top { -view } else { view };
                            h1.set_offset_from_scrollbar(point(px(0.), px(-(scrolled + page * 0.9).clamp(0.0, max))));
                        }
                        window.refresh();
                    });
                    let (h2, d2) = (h.clone(), drag.clone());
                    window.on_mouse_event(move |e: &MouseMoveEvent, phase, window, cx| {
                        if !phase.bubble() {
                            return;
                        }
                        if let Some(grab) = d2.read(cx).grab {
                            let y = f32::from(e.position.y - track.origin.y - grab);
                            h2.set_offset_from_scrollbar(point(px(0.), px(-to_offset(y))));
                            window.refresh();
                        }
                    });
                    let (h3, d3) = (h.clone(), drag.clone());
                    window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
                        if phase.bubble() && d3.read(cx).grab.is_some() {
                            d3.update(cx, |s, _| s.grab = None);
                            h3.scrollbar_drag_ended();
                        }
                    });
                })
                .size_full(),
            )
            .child(registry::overlay(Meta::new(self.test_id, Role::Scrollbar)))
    }
}

#[cfg(test)]
mod tests {
    use super::thumb;

    #[test]
    fn the_thumb_is_proportional_and_travels_the_track() {
        assert_eq!(thumb(100., 100., 0., 100.), None);
        assert_eq!(thumb(100., 400., 0., 100.), Some((0., 25.)));
        assert_eq!(thumb(100., 400., 300., 100.), Some((75., 25.)));
        // never smaller than 20 px
        assert_eq!(thumb(100., 10_000., 0., 100.).unwrap().1, 20.);
    }
}
