//! Small pieces the rest of the kit shares: per-element state, the frost layers of a floating
//! panel, key names, a color with another alpha.

use gpui::{div, prelude::*, px, AnyElement, App, ElementId, Entity, KeyDownEvent, SharedString, Window};

use super::RIM;
use crate::color;

/// Segoe UI (Variable)'s ascent and descent over its em (hhea 2210 / 514 of 2048).
const ASCENT: f32 = 2210.0 / 2048.0;
const DESCENT: f32 = 514.0 / 2048.0;

/// CSS `line-height: normal` at `size`, in px, as Chromium (WebView2) computes it: ascent and
/// descent each rounded, then added (14.4 px → 16 + 4 = 20, not 19.15).
pub(crate) fn lh(size: f32) -> gpui::Pixels {
    px((size * ASCENT).round() + (size * DESCENT).round())
}

/// CSS `line-height: <factor>` (unitless) at `size`.
pub(crate) fn lh_factor(size: f32, factor: f32) -> gpui::Pixels {
    px(size * factor)
}

/// The keyboard focus ring (`--gm-focus`: `0 0 0 2px rgb(255 255 255 / 0.85)`) as a 2 px ring
/// just outside the element. Not a GPUI shadow: a shadow is painted under the whole box, so on
/// the kit's see-through fills (`--gm-chip-fill` is 10 % white) it would show through as a white
/// fill; CSS never paints an outer shadow under its box. `radius` is the element's.
pub(crate) fn focus_ring_el(radius: f32) -> gpui::Div {
    div()
        .absolute()
        .top(px(-2.))
        .left(px(-2.))
        .right(px(-2.))
        .bottom(px(-2.))
        .rounded(px(radius + 2.))
        .border_2()
        .border_color(color(0xffffffd9))
}

/// The focus ring drawn just inside the element (rows and menu items packed edge to edge, where
/// a ring outside would cover the neighbours).
pub(crate) fn focus_ring_inset(radius: f32) -> gpui::Div {
    div().absolute().top_0().left_0().size_full().rounded(px(radius)).border_2().border_color(color(0xffffffd9))
}

/// The droplet / rim over an element (`--gm-highlight-glow` and `--gm-rim`, an inset hairline):
/// absolute, so it takes no room, like the CSS box-shadow (a GPUI border would add 2 px).
pub(crate) fn droplet(radius: f32, fill: Option<u32>) -> gpui::Div {
    div()
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .rounded(px(radius))
        .when_some(fill, |d, f| d.bg(color(f)))
        .border_1()
        .border_color(color(RIM))
}

/// Whether `focus` shows its ring now: focused, and the last input was the keyboard
/// (`:focus-visible`).
pub(crate) fn focus_visible(focus: &gpui::FocusHandle, window: &Window) -> bool {
    focus.is_focused(window) && window.last_input_was_keyboard()
}

/// State that lives as long as the element with this test id is drawn (open, the active row...).
pub(crate) fn keyed<T: 'static>(
    test_id: &SharedString,
    what: &str,
    window: &mut Window,
    cx: &mut App,
    init: impl FnOnce() -> T,
) -> Entity<T> {
    window.use_keyed_state(ElementId::Name(format!("{test_id}#{what}").into()), cx, move |_, _| init())
}

/// The key of a key-down, without modifiers ("down", "enter", "a").
pub(crate) fn key(e: &KeyDownEvent) -> &str {
    e.keystroke.key.as_str()
}

/// Whether a modifier other than Shift is held (then the key isn't ours).
pub(crate) fn modified(e: &KeyDownEvent) -> bool {
    let m = &e.keystroke.modifiers;
    m.control || m.alt || m.platform || m.function
}

/// `c` (0xRRGGBBAA) with its alpha multiplied by `f`: CSS `color-mix(in srgb, c f%, transparent)`.
pub(crate) fn mix(c: u32, f: f32) -> u32 {
    let a = ((c & 0xff) as f32 * f).round().clamp(0.0, 255.0) as u32;
    (c & 0xffff_ff00) | a
}

/// The layers under a floating panel of frosted glass (menus, popovers, a select's list, search
/// results, the segmented control): glass-midas' glass at the refraction tier (the frost, the
/// tint, the rim and the rim light, [`super::glass`]), following Apariencia («Sobrio»: solid).
/// Put them first in a `relative()` panel; its content goes on top. The bezel is glass-midas'
/// `glassDefaults` of the floating ones (popover, menu, segmented, tabs, toast: 14).
/// Kept with this shape for the screens that build their own pill (`let [frost, tint] = ...`).
pub(crate) fn frost_layers(radius: f32) -> [AnyElement; 2] {
    let bezel = 14.0;
    [
        div().absolute().top_0().left_0().size_full().child(FrostLayer { radius, bezel, part: 0 }).into_any_element(),
        div().absolute().top_0().left_0().size_full().child(FrostLayer { radius, bezel, part: 1 }).into_any_element(),
    ]
}

/// One of [`frost_layers`]' two layers, built when it renders (it needs the app for the look).
#[derive(IntoElement)]
struct FrostLayer {
    radius: f32,
    bezel: f32,
    part: usize,
}

impl RenderOnce for FrostLayer {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let [frost, skin] = super::glass::layers(self.radius, self.bezel, false, cx);
        if self.part == 0 { frost } else { skin }
    }
}

/// Swallows a mouse-down so it doesn't reach what's under a floating panel.
pub(crate) fn stop(_: &gpui::MouseDownEvent, _: &mut Window, cx: &mut App) {
    cx.stop_propagation();
}
