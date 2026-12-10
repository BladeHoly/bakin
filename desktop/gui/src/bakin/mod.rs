//! Bakin's own pieces (PLAN-1.0 §5.2–5.5, §6): the parts the native screens are assembled from,
//! each one drawn like its web original (the web app B3 removed) and compared with it while it
//! existed (`desktop/gui/reference/RESULTS-bakin.md`).
//!
//! * One file per piece; every one is a `RenderOnce` with its `test_id` and `tab_index` in the
//!   constructor (like [`crate::components`]), keeps no state of its own and tells its owner
//!   what the user did through callbacks (`on_*`). The owner keeps the state: that's what a
//!   screen will do, and what the layer-1 tests read.
//! * Sizes, radii and colors come from [`tokens`](crate::tokens); where the CSS says a rem value
//!   that has no token (a column width, `2.2rem`), it's a named constant in the piece's file.
//! * Pictures only through [`images::thumb`](crate::images::thumb) (generated samples here).
//! * [`placeholders`]: a checkbox, a slider and a toggle, minimal and private, until the generic
//!   glass-midas ones land in `components/` (another agent builds them).
//! * [`gallery`]: `bakin --gallery bakin` (every piece with sample data) and
//!   `bakin --piece <name>` (one piece on a flat background, for the comparison with the web).

pub mod catalog;
pub mod color_dots;
pub mod cover;
pub mod disclosure;
pub mod drop_zone;
pub mod pause_banner;
pub mod progress_ring;
pub mod queue;
pub mod spotify_row;
pub mod viewer;
pub mod wallhaven_grid;
pub mod context_menu;
pub mod crop_box;
pub mod download_row;
pub mod eq;
pub mod gallery;
pub mod gallery_more;
pub mod hotkey;
pub mod icons;
pub mod list_header;
pub mod lyrics;
pub mod music_row;
pub mod photo_tile;

pub mod player_bar;
pub mod qr;
pub mod sample;
pub mod sidebar;
pub mod split_button;
pub mod top_tabs;

pub use color_dots::ColorFilter;
pub use context_menu::ContextMenu;
pub use crop_box::CropBox;
pub use download_row::{DownloadAction, DownloadRow};
pub use eq::Equalizer;
pub use hotkey::HotkeyRecorder;
pub use list_header::{ListHeader, SortColumn, SortOrder};
pub use lyrics::LyricsPanel;
pub use music_row::MusicRow;
pub use photo_tile::PhotoTile;
pub use player_bar::PlayerBar;
pub use qr::QrBlock;
pub use sidebar::Sidebar;
pub use split_button::SplitButton;
pub use top_tabs::TopTabs;

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    canvas, div, prelude::*, px, svg, AnyElement, App, Bounds, FontFeatures, IntoElement, MouseButton, MouseMoveEvent,
    MouseUpEvent, Pixels, SharedString, Svg, Window,
};

use crate::{color, tokens};

/// `1rem` of the web interface (logical px).
pub const REM: f32 = 16.0;

/// The digits of times and counters at one width (`font-variant-numeric: tabular-nums`).
pub fn tabular() -> FontFeatures {
    FontFeatures(std::sync::Arc::new(vec![("tnum".into(), 1)]))
}

/// One of the web's inline SVG icons (`viewBox 0 0 24 24`), drawn in `ink` at `size` px.
pub fn icon(svg_src: &'static str, size: f32, ink: u32) -> Svg {
    svg().data(svg_src.as_bytes()).size(px(size)).flex_none().text_color(color(ink))
}

/// A round, plain chip with an icon (`.gm-chip.gm-chip-plain.gm-chip-round`): the icon buttons of
/// the player, the sidebar's «+», the lyrics' ✕. `side` is its width and height. No hover style:
/// GPUI takes one per element, so the caller adds it ([`chip_hover`] or its own).
pub fn round_button(test_id: impl Into<SharedString>, side: f32) -> gpui::Stateful<gpui::Div> {
    let id: SharedString = test_id.into();
    div()
        .id(id.clone())
        .accessibility_id(id)
        .role(gpui::Role::Button)
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(side.max(tokens::HIT_MIN)))
        .rounded(px(tokens::R_PILL))
        .cursor_pointer()
        // a ring, not a GPUI shadow: a shadow fills under the see-through chip and the focused
        // button became a white disc hiding its icon (C775). Fixed size: the icon stays put.
        .focus_visible(|s| s.border_2().border_color(color(0xffffffd9)))
}

/// `.gm-chip:hover`: the hover fill.
pub fn chip_hover(d: gpui::Stateful<gpui::Div>) -> gpui::Stateful<gpui::Div> {
    d.hover(|s| s.bg(color(tokens::GM_CHIP_FILL_HOVER)))
}

/// What `.gm-chip[aria-pressed='true']` adds: the «on» fill and the rim.
pub fn pressed(d: gpui::Stateful<gpui::Div>, on: bool) -> gpui::Stateful<gpui::Div> {
    if on {
        // the rim as an inset ring, not a border: a border would shrink what's inside (and the
        // registry's bounds) by 2 px
        d.bg(color(tokens::GM_CHIP_FILL_ON)).shadow(vec![gpui::BoxShadow {
            color: color(crate::components::RIM),
            offset: gpui::point(px(0.), px(0.)),
            blur_radius: px(0.),
            spread_radius: px(1.),
            inset: true,
        }])
    } else {
        d
    }
}

/// A box that remembers where it was laid out last frame (for turning a click into a value).
#[derive(Clone, Default)]
pub struct BoundsCell(pub Rc<Cell<Option<Bounds<Pixels>>>>);

impl BoundsCell {
    pub fn get(&self) -> Option<Bounds<Pixels>> {
        self.0.get()
    }
    /// An invisible layer over the element (which must be `relative()`) that records its bounds.
    pub fn track(&self) -> impl IntoElement {
        let cell = self.0.clone();
        canvas(move |b, _, _| cell.set(Some(b)), |_, _, _, _| {}).absolute().top_0().left_0().size_full()
    }
}

/// Bounds remembered per test id (the drag of a slider or the crop box asks for them while the
/// pointer moves): kept in the window's element state.
pub fn bounds_cell(test_id: &SharedString, window: &mut Window, cx: &mut App) -> BoundsCell {
    let key = gpui::ElementId::Name(format!("{test_id}#bounds").into());
    window.use_keyed_state(key, cx, |_, _| BoundsCell::default()).read(cx).clone()
}

/// While a drag is on: a layer that hears every move and the release anywhere in the window
/// (a div's own `on_mouse_move` only hears the pointer while it's over it).
pub fn drag_layer(
    on_move: impl Fn(&MouseMoveEvent, &mut Window, &mut App) + 'static,
    on_up: impl Fn(&MouseUpEvent, &mut Window, &mut App) + 'static,
) -> AnyElement {
    let on_move = Rc::new(on_move);
    let on_up = Rc::new(on_up);
    canvas(|_, _, _| {}, move |_, _, window, _| {
        let m = on_move.clone();
        window.on_mouse_event(move |e: &MouseMoveEvent, phase, w, cx| {
            if phase == gpui::DispatchPhase::Bubble && e.pressed_button == Some(MouseButton::Left) {
                m(e, w, cx);
            }
        });
        let u = on_up.clone();
        window.on_mouse_event(move |e: &MouseUpEvent, phase, w, cx| {
            if phase == gpui::DispatchPhase::Bubble && e.button == MouseButton::Left {
                u(e, w, cx);
            }
        });
    })
    .absolute()
    .size_0()
    .into_any_element()
}

/// The small caps title of a card section (`.card h3`): 12 px, semibold, muted, spaced.
pub fn section_title(text: impl Into<SharedString>) -> impl IntoElement {
    let t: SharedString = text.into();
    div()
        .text_size(px(tokens::FS_12))
        // `line-height: normal`: 16 px at 12 (B13: GPUI's default made «Mixes» 3 px taller)
        .line_height(crate::components::kit::lh(tokens::FS_12))
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(color(tokens::GM_INK_MUTED))
        .child(t.to_uppercase())
}

/// Whether a key event is a «click» key (Enter or Space).
pub fn is_activate(key: &str) -> bool {
    matches!(key, "enter" | "space")
}

/// `m:ss` (or `h:mm:ss`), like the web's `fmtDur` / `fmtClock`.
pub fn clock(secs: f32) -> String {
    let s = secs.max(0.0).round() as u64;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, (s / 60) % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clock_reads_like_the_web() {
        assert_eq!(clock(0.0), "0:00");
        assert_eq!(clock(61.4), "1:01");
        assert_eq!(clock(3725.0), "1:02:05");
    }
}
