//! `bakin-ui`: Bakin's native interface on GPUI (PLAN-1.0 §3, α1).
//!
//! * [`tokens`]: the design tokens, generated from glass-midas and `desktop/ui/tokens.css` (A4).
//! * [`components`]: Surface, Button, Chip, Segmented, Menu, Dialog, Toast, Label, Input, and the
//!   rest of the glass-midas kit (Select, Slider, Toggle, Check, Field, Search, Popover...). Every
//!   interactive one takes a `test_id` and a `tab_index` in its constructor (A4, TEST §3.2).
//! * [`bakin`]: Bakin's own pieces (music row, list header, photo tile, player bar, sidebar, tabs,
//!   menus, downloads row, EQ, lyrics, colour filter, crop box, hotkey recorder, QR), compared with
//!   the web ones before B3 (`gui/reference/RESULTS-bakin.md`).
//! * [`backdrop`]: the static procedural background and its pre-blurred copy (the frost).
//! * [`window`]: frameless window, own title bar, show without activating, [`window::bring_to_front`]
//!   as the only way to the foreground (A6).
//! * [`images`]: the byte-capped LRU image cache; images reach GPUI only through it (A7).
//! * [`motion`]: animations 150–250 ms, none looping, off with Windows' «animation effects» or
//!   `BAKIN_NO_ANIM=1` (A11).
//! * [`registry`]: what each frame drew, by test id (bounds, role, tab index, focus, clipped):
//!   layer-1 tests read it, the probe serves it.
//! * [`probe`] (only with `feature = "probe"`, never in a build that ships): the test probe for
//!   `packaging/ui-smoke.mjs` (A5).
//! * [`main_window`]: the main window's frame (α4 U2–U4): chrome, top bar, background, sidebar.
//! * [`shell`] and [`gallery`]: the frame of the other windows and `bakin --gallery`.
//! * [`kit_gallery`]: the rest of the kit's samples (in the gallery) and the comparison stage.

pub mod backdrop;
pub mod bakin;
pub mod components;
pub mod gallery;
/// the glass comparison's native board (B13 (e), `bakin --glass-board`)
pub mod glass_board;
pub mod images;
pub mod kit_gallery;
/// Apariencia (α7 P8): presets and «Personalizado» on glass-midas' tokens.
pub mod look;
pub mod main_window;
/// «Refractar el escritorio» (α7 P9): the contract, with tests.
pub mod refract;
/// «Modo mínimo» (α2, M1): the mini window's view, its memory and its Win32 bits.
pub mod mini;
pub mod motion;
#[cfg(feature = "probe")]
pub mod probe;
pub mod registry;
pub mod shell;
pub mod system;
pub mod tokens;
pub mod window;

use gpui::{rgba, App, Hsla};

/// A token color (0xRRGGBBAA) as GPUI's color.
pub fn color(token: u32) -> Hsla {
    rgba(token).into()
}

/// Sets up the libraries Bakin's windows use. Call once, before opening a window.
pub fn init(cx: &mut App) {
    gpui_kit::init(cx);
    // gpui-component draws the Input's text and caret from its theme: Bakin is always dark.
    gpui_kit::component::theme::Theme::change(gpui_kit::component::theme::ThemeMode::Dark, None, cx);
    motion::init();
}
