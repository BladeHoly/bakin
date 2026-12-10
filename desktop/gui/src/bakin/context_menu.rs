//! A menu at the pointer (`pointerAnchor` + `gm-menu`): what a right click opens on a song, a
//! photo, the progress bar («Repetir un tramo») or ⤨. It's the base [`Menu`] (disabled, danger,
//! checked items and a second line live there), opened where the pointer is and kept inside the
//! window (`snap_to_window`). [`under`] opens one under a button.

use gpui::{anchored, deferred, div, prelude::*, px, AnyElement, App, IntoElement, Pixels, Point, RenderOnce, SharedString, Window};

pub use crate::components::menu::{frost_panel as panel, ITEM_TEXT, MENU_PAD, POPOVER_PAD};
use crate::components::{Menu, MenuItem};
use crate::tokens;

#[derive(IntoElement)]
pub struct ContextMenu {
    at: Point<Pixels>,
    menu: Menu,
}

impl ContextMenu {
    /// A menu whose top-left corner is at `at` (window coordinates: where the right click was).
    pub fn new(test_id: impl Into<SharedString>, tab_index: isize, at: Point<Pixels>) -> Self {
        Self { at, menu: Menu::new(test_id, tab_index) }
    }
    pub fn label(mut self, name: impl Into<SharedString>) -> Self {
        self.menu = self.menu.group(name);
        self
    }
    pub fn item(mut self, item: MenuItem) -> Self {
        self.menu = self.menu.item(item);
        self
    }
    pub fn separator(mut self) -> Self {
        self.menu = self.menu.separator();
        self
    }
    pub fn min_width(mut self, w: f32) -> Self {
        self.menu = self.menu.min_width(w);
        self
    }
    /// An item was chosen (by its id); the menu then closes (`on_dismiss`).
    pub fn on_pick(mut self, f: impl Fn(&SharedString, &mut Window, &mut App) + 'static) -> Self {
        self.menu = self.menu.on_pick(f);
        self
    }
    /// Escape, a click outside, or after an item.
    pub fn on_dismiss(mut self, f: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.menu = self.menu.on_dismiss(f);
        self
    }

    /// The panel alone, in place (no anchored layer): for the gallery and the comparison.
    pub fn inline(self, window: &mut Window, cx: &mut App) -> AnyElement {
        self.menu.build(window, cx)
    }
}

impl RenderOnce for ContextMenu {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let at = self.at;
        let el = self.inline(window, cx);
        // glass-midas' anchor: centred on the 1 px anchor at the pointer, 8 px below it, inside the
        // window with 8 px to spare
        deferred(
            anchored()
                .position(gpui::point(at.x, at.y + px(1. + tokens::SP_8)))
                .anchor(gpui::Anchor::TopCenter)
                .snap_to_window_with_margin(px(tokens::SP_8))
                .child(el),
        )
        .with_priority(1)
    }
}

/// A menu that opens under a button (gm-menu's `anchor`): centred under it, 8 px below. Put it
/// inside the button's `relative()` box.
pub fn under(menu: impl IntoElement) -> impl IntoElement {
    div()
        .absolute()
        .left(gpui::relative(0.5))
        .top(gpui::relative(1.0))
        .mt(px(tokens::SP_8))
        .size_0()
        .child(deferred(anchored().anchor(gpui::Anchor::TopCenter).snap_to_window_with_margin(px(tokens::SP_8)).child(menu)).with_priority(1))
}
