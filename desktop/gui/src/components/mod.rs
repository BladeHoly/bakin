//! Bakin's base components, drawn like glass-midas (PLAN-1.0 A4; the CSS they follow is in
//! `desktop/ui/vendor/glass-midas/components/css`).
//!
//! Rules every one keeps:
//! * **`test_id` in the constructor** (TEST §3.2): it's the element id, the accessibility id
//!   (UIA `AutomationId`) and the key in the [`registry`](crate::registry).
//! * **`tab_index` in the constructor of everything interactive**: a real tab stop with its own
//!   focus handle, a visible 2 px focus ring (DESIGN §7), Enter/Space click it.
//! * Nothing clickable under 24 px ([`HIT_MIN`](crate::tokens::HIT_MIN)); sizes, radii and colors
//!   only from [`tokens`](crate::tokens).
//! * Motion only through [`motion`](crate::motion).

mod button;
mod dialog;
mod input;
mod label;
pub mod menu;
mod segmented;
mod surface;
mod titlebar;
mod toast;
/// polite live regions for screen readers (B6)
mod live;
pub use live::{live_region, LiveRegion};
mod password;
pub use password::PasswordField;

pub use button::{Button, Chip, Pressable};
pub use dialog::Dialog;
pub use input::TextField;
pub use label::Label;
pub use menu::{Menu, MenuItem};
pub use segmented::Segmented;
pub use surface::{Material, Surface};
pub use titlebar::{TitleBar, TITLEBAR_H};
pub use toast::{toast_stack, Toast, ToastSpec, Toasts};

// The rest of the glass-midas kit (compared with the web in desktop/gui/reference, RESULTS.md).
mod actionbar;
mod badge;
mod check;
mod empty;
mod field;
/// glass-midas' glass, layer by layer (tiers, frost, tint, rim, rim light): B13 (e)
pub mod glass;
mod icon;
mod inline;
pub(crate) mod kit;
mod log;
mod meter;
mod note;
mod popover;
mod quantity;
mod scrollbar;
mod search;
mod select;
mod slider;
mod stat;
mod tabs;
mod toggle;
mod tone;
mod tooltip;
pub use actionbar::{Action, ActionBar, IconButton};
pub use check::{Check, CheckState};
pub use badge::Badge;
pub use empty::EmptyState;
pub use log::{mono_font, Log, LogLine};
pub use meter::Meter;
pub use note::Note;
pub use stat::{Stat, StatGrid};
pub use field::{Field, FieldLabel, InputGroup};
pub use icon::{Icon, IconKind};
pub use inline::{CodeInline, Kbd, Link};
pub use popover::Popover;
pub use quantity::Quantity;
pub use scrollbar::{follow_focus, ListScrollbar, ScrollArea};
pub use search::{Search, SearchResult};
pub use select::Select;
pub use slider::Slider;
pub use tone::Tone;
pub use tabs::Tabs;
pub use toggle::{Toggle, ToggleRow};
pub use tooltip::{bubble as tooltip_bubble, hint, Tooltip};

use gpui::{
    font, point, px, App, BoxShadow, ElementId, FocusHandle, Font, FontWeight, SharedString, Window,
};

use crate::{color, tokens};

/// The interface font (DESIGN §2 «Letra»).
pub const FONT_FAMILY: &str = "Segoe UI Variable Text";

pub fn ui_font() -> Font {
    font(FONT_FAMILY)
}

pub fn ui_font_weight(weight: FontWeight) -> Font {
    Font { weight, ..ui_font() }
}

/// A focus handle that lives as long as the element with this test id is drawn, set as a tab stop
/// at `tab_index`.
pub fn focus_handle(test_id: &SharedString, tab_index: isize, window: &mut Window, cx: &mut App) -> FocusHandle {
    let key = ElementId::Name(format!("{test_id}#focus").into());
    window
        .use_keyed_state(key, cx, |_, cx| cx.focus_handle())
        .read(cx)
        .clone()
        .tab_index(tab_index)
        .tab_stop(true)
}

/// glass-midas `--gm-rim`: a 0.5 px inset ring at 0.55. GPUI drops sub-pixel spreads, so it's a
/// 1 px border at the alpha that lands on screen (~0.27, measured in Z2).
pub const RIM: u32 = 0xffffff46;

/// glass-midas `--gm-lift`: `0 8px 28px rgb(0 0 0 / 0.18)`.
pub fn lift() -> Vec<BoxShadow> {
    vec![BoxShadow {
        color: color(0x0000002e),
        offset: point(px(0.), px(8.)),
        blur_radius: px(28.),
        spread_radius: px(0.),
        inset: false,
    }]
}

/// glass-midas `--gm-focus`: `0 0 0 2px rgb(255 255 255 / 0.85)`.
pub fn focus_ring() -> Vec<BoxShadow> {
    vec![BoxShadow {
        color: color(0xffffffd9),
        offset: point(px(0.), px(0.)),
        blur_radius: px(0.),
        spread_radius: px(2.),
        inset: false,
    }]
}

/// The body text size of controls (DESIGN: 14 px buttons, 13 px lists).
pub const TEXT: f32 = tokens::FS_14;
