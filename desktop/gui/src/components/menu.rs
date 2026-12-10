//! Menu (glass-midas `gm-menu`): frosted glass next to what opened it, items of `--r-12`,
//! separators, group names (`.gm-menu-label`). Items can be **disabled** (dimmed, not a tab stop:
//! «Hasta 1:05 (B)» before A + 1 s), **danger** («Eliminar»), **checked** (`menuitemcheckbox`: a
//! green ✓ after it, the tabs of «+»), **chosen** (one of a few, its text green with no ✓: the
//! shuffle kinds) and carry a **second line** under the text (`#shuffle-menu small`).
//!
//! The owner shows it in an `anchored` + `deferred` layer (or [`crate::bakin::ContextMenu`] at the
//! pointer, [`crate::bakin::context_menu::under`] under a button) and closes it on
//! [`Menu::on_dismiss`] (Escape, a click outside, or after an item runs unless
//! [`Menu::keep_open`]). An item runs its own action and then [`Menu::on_pick`] with its id.
//!
//! Sizes are gm-menu's: padding 0.3rem, `min-width: 11rem`, items `0.5rem 0.75rem` at 0.9rem.

use std::rc::Rc;

use gpui::{div, prelude::*, px, AnyElement, App, IntoElement, KeyDownEvent, RenderOnce, SharedString, Window};

use super::{focus_handle, lift, ui_font};
use crate::registry::{self, Meta, Role};
use crate::{color, tokens};

type Action = Rc<dyn Fn(&mut Window, &mut App)>;
pub type OnPick = Rc<dyn Fn(&SharedString, &mut Window, &mut App)>;

/// `1rem` of the web interface.
const REM: f32 = 16.0;
/// `gm-menu`: padding 0.3rem; `gm-popover`: 0.75rem.
pub const MENU_PAD: f32 = 0.3 * REM;
pub const POPOVER_PAD: f32 = 0.75 * REM;
/// `gm-menu > button`: `font-size: 0.9rem`.
pub const ITEM_TEXT: f32 = 0.9 * REM;
/// `gm-menu`: `min-width: 11rem`.
pub const MIN_W: f32 = 11.0 * REM;

/// One entry of a menu.
#[derive(Clone)]
pub struct ItemSpec {
    pub test_id: SharedString,
    pub text: SharedString,
    pub sub: Option<SharedString>,
    pub disabled: bool,
    pub danger: bool,
    /// `Some`: a check item (`menuitemcheckbox`); `Some(true)` shows the ✓.
    pub checked: Option<bool>,
    /// The chosen one of a few: its text green, no ✓.
    pub green: bool,
    action: Option<Action>,
}

#[derive(Clone)]
pub enum MenuItem {
    Item(ItemSpec),
    Separator,
    Group(SharedString),
}

impl MenuItem {
    /// An item that runs `action` (and then the menu's `on_pick`, if any).
    pub fn new(test_id: impl Into<SharedString>, text: impl Into<SharedString>, action: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        let mut it = Self::plain(test_id, text);
        if let MenuItem::Item(s) = &mut it {
            s.action = Some(Rc::new(action));
        }
        it
    }
    /// An item with no action of its own: the menu's `on_pick` hears it by id.
    pub fn plain(test_id: impl Into<SharedString>, text: impl Into<SharedString>) -> Self {
        MenuItem::Item(ItemSpec {
            test_id: test_id.into(),
            text: text.into(),
            sub: None,
            disabled: false,
            danger: false,
            checked: None,
            green: false,
            action: None,
        })
    }
    fn spec(mut self, f: impl FnOnce(&mut ItemSpec)) -> Self {
        if let MenuItem::Item(s) = &mut self {
            f(s);
        }
        self
    }
    /// Dimmed, can't be chosen, not a tab stop.
    pub fn disabled(self, on: bool) -> Self {
        self.spec(|s| s.disabled = on)
    }
    /// The danger ink («Eliminar» when it should stand out).
    pub fn danger(self) -> Self {
        self.spec(|s| s.danger = true)
    }
    /// A check item: a green ✓ after the text when on.
    pub fn checked(self, on: bool) -> Self {
        self.spec(|s| s.checked = Some(on))
    }
    /// One choice among a few: the chosen one's text green, no ✓.
    pub fn chosen(self, on: bool) -> Self {
        self.spec(|s| {
            s.checked = Some(false);
            s.green = on;
        })
    }
    /// A second, smaller line under the text.
    pub fn second_line(self, line: impl Into<SharedString>) -> Self {
        let line = line.into();
        self.spec(move |s| s.sub = Some(line))
    }
}

/// A frosted panel (gm-menu / gm-popover): the frost, `--gm-frost-tint`, the rim and the lift.
/// Menus, popovers and the colour picker share it.
pub fn frost_panel(test_id: SharedString, pad: f32) -> gpui::Stateful<gpui::Div> {
    div()
        .id(test_id.clone())
        .accessibility_id(test_id)
        .relative()
        .flex()
        .flex_col()
        .p(px(pad))
        .rounded(px(tokens::GM_RADIUS_MD))
        .shadow(lift())
        .occlude()
        .font(ui_font())
        .text_color(color(tokens::GM_INK))
        .child(Backing(tokens::GM_RADIUS_MD))
        // glass-midas' glass (gm-popover: radius 18, bezel 14), following Apariencia
        .children(super::kit::frost_layers(tokens::GM_RADIUS_MD))
}

/// Under a floating panel's glass when the glass doesn't cover what's beneath: Cristal's
/// see-through frost lets the list's text show through the menu's (the native frost can't blur
/// what's under it, only the window's background; B13 final, C772). The window's base colour,
/// like the dialog's. Nothing in Vidrio, and nothing in Sobrio: its panels keep glass-midas' solid
/// tint at 88 % (the user's decision, C840; [`super::glass::panel_backed`]).
#[derive(IntoElement)]
pub(crate) struct Backing(pub(crate) f32);

impl RenderOnce for Backing {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        #[cfg(feature = "probe")]
        super::glass::publish_panel("menu", cx);
        let backed = super::glass::panel_backed(cx);
        div().absolute().top_0().left_0().size_full().rounded(px(self.0)).when(backed, |d| d.bg(color(tokens::C_BASE)))
    }
}

#[derive(IntoElement)]
pub struct Menu {
    test_id: SharedString,
    /// The first item's tab index; the rest follow.
    tab_index: isize,
    items: Vec<MenuItem>,
    min_w: f32,
    keep_open: bool,
    on_pick: Option<OnPick>,
    on_dismiss: Option<Action>,
}

impl Menu {
    pub fn new(test_id: impl Into<SharedString>, tab_index: isize) -> Self {
        Self { test_id: test_id.into(), tab_index, items: Vec::new(), min_w: MIN_W, keep_open: false, on_pick: None, on_dismiss: None }
    }
    pub fn item(mut self, item: MenuItem) -> Self {
        self.items.push(item);
        self
    }
    pub fn items(mut self, items: impl IntoIterator<Item = MenuItem>) -> Self {
        self.items.extend(items);
        self
    }
    pub fn separator(mut self) -> Self {
        self.items.push(MenuItem::Separator);
        self
    }
    pub fn group(mut self, name: impl Into<SharedString>) -> Self {
        self.items.push(MenuItem::Group(name.into()));
        self
    }
    /// `#wallpaper-menu`: 15rem; `.shuffle-menu`: 17rem.
    pub fn min_width(mut self, w: f32) -> Self {
        self.min_w = w;
        self
    }
    /// Stays open after an item (check items: the tabs of «+»).
    pub fn keep_open(mut self, on: bool) -> Self {
        self.keep_open = on;
        self
    }
    /// After an item's own action: its id.
    pub fn on_pick(mut self, f: impl Fn(&SharedString, &mut Window, &mut App) + 'static) -> Self {
        self.on_pick = Some(Rc::new(f));
        self
    }
    pub(crate) fn on_pick_rc(mut self, f: Option<OnPick>) -> Self {
        self.on_pick = f;
        self
    }
    /// Escape, a click outside, or after an item (unless `keep_open`).
    pub fn on_dismiss(mut self, f: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_dismiss = Some(Rc::new(f));
        self
    }
    pub(crate) fn on_dismiss_rc(mut self, f: Option<Action>) -> Self {
        self.on_dismiss = f;
        self
    }

    /// The panel, laid out in place (the owner anchors it).
    pub fn build(self, window: &mut Window, cx: &mut App) -> AnyElement {
        let mut panel = frost_panel(self.test_id.clone(), MENU_PAD).min_w(px(self.min_w)).role(gpui::Role::Menu);
        let mut tab = self.tab_index;
        for it in self.items {
            panel = match it {
                // hr: calc(100% − 1rem), 1 px, 0.25rem auto
                MenuItem::Separator => panel.child(div().mx(px(8.)).my(px(4.)).h(px(1.)).bg(color(tokens::GM_CHIP_FILL))),
                // .gm-menu-label: 0.35rem 0.75rem 0.15rem, 0.75rem, muted
                MenuItem::Group(name) => panel.child(
                    div()
                        .relative()
                        .px(px(12.))
                        .pt(px(5.6))
                        .pb(px(2.4))
                        .text_size(px(tokens::GM_TEXT_XS))
                        .line_height(px(16.))
                        .text_color(color(tokens::GM_INK_MUTED))
                        .child(name),
                ),
                MenuItem::Item(s) => {
                    let row = item_row(&s, tab, self.keep_open, self.on_pick.clone(), self.on_dismiss.clone(), window, cx);
                    tab += 1;
                    panel.child(row)
                }
            };
        }
        let (d_key, d_out) = (self.on_dismiss.clone(), self.on_dismiss);
        panel
            .on_key_down(move |e: &KeyDownEvent, w, cx| {
                if e.keystroke.key == "escape" {
                    if let Some(f) = &d_key {
                        cx.stop_propagation();
                        f(w, cx);
                    }
                }
            })
            .on_mouse_down_out(move |_, w, cx| {
                if let Some(f) = &d_out {
                    f(w, cx);
                }
            })
            .child(registry::overlay(Meta::new(self.test_id, Role::Menu)))
            .into_any_element()
    }
}

fn item_row(
    s: &ItemSpec,
    tab: isize,
    keep_open: bool,
    on_pick: Option<OnPick>,
    on_dismiss: Option<Action>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let focus = focus_handle(&s.test_id, tab, window, cx);
    let on = s.checked.unwrap_or(false);
    let ink = if s.danger {
        tokens::C_DANGER_SOFT
    } else if s.green {
        tokens::C_OK
    } else {
        tokens::GM_INK
    };
    let mut row = div()
        .id(s.test_id.clone())
        .accessibility_id(s.test_id.clone())
        .role(if s.checked.is_some() { gpui::Role::MenuItemCheckBox } else { gpui::Role::MenuItem })
        .aria_label(s.text.clone())
        .relative()
        .flex()
        .flex_col()
        .justify_center()
        .min_h(px(tokens::HIT_MIN))
        .px(px(12.))
        .py(px(8.))
        .rounded(px(tokens::R_12))
        .text_size(px(ITEM_TEXT))
        .line_height(px(20.))
        .text_color(color(ink))
        .child(
            div()
                .flex()
                .items_center()
                .child(div().flex_1().child(s.text.clone()))
                .when(on, |d| d.child(div().pl(px(tokens::SP_16)).text_color(color(tokens::C_OK)).child("✓"))),
        )
        // `gap: 0.6rem` between the text and its second line
        .when(s.sub.is_some(), |d| d.gap(px(0.6 * REM)))
        .when_some(s.sub.clone(), |d, sub| {
            d.child(
                div()
                    .max_w(px(17.0 * REM))
                    .text_size(px(tokens::FS_12))
                    .line_height(px(16.))
                    .text_color(color(if s.green { 0x5ad296bf } else { tokens::GM_INK_MUTED }))
                    .child(sub),
            )
        });
    // the focus ring inside the item (outside it would sit on its neighbours)
    if !s.disabled && super::kit::focus_visible(&focus, window) {
        row = row.child(super::kit::focus_ring_inset(tokens::R_12));
    }
    if s.disabled {
        // not a tab stop and no input (gm-menu skips it with the arrows)
        row = row.opacity(0.5).cursor_default();
    } else {
        let (action, id) = (s.action.clone(), s.test_id.clone());
        row = row
            .track_focus(&focus)
            .cursor_pointer()
            .hover(|st| st.bg(color(tokens::GM_CHIP_FILL)))
            .focus_visible(|st| st.bg(color(tokens::GM_CHIP_FILL_HOVER)))
            .on_click(move |_, w, cx| {
                if let Some(f) = &action {
                    f(w, cx);
                }
                if let Some(f) = &on_pick {
                    f(&id, w, cx);
                }
                if !keep_open {
                    if let Some(f) = &on_dismiss {
                        f(w, cx);
                    }
                }
            });
    }
    // a disabled item is only something to read (no tab stop, no input)
    let mut meta = Meta::new(s.test_id.clone(), if s.disabled { Role::Label } else { Role::MenuItem }).label(s.text.clone()).enabled(!s.disabled);
    if !s.disabled {
        meta = meta.tab(tab, &focus);
    }
    row.child(registry::overlay(meta)).into_any_element()
}

impl RenderOnce for Menu {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        self.build(window, cx)
    }
}
