//! ActionBar (glass-midas `.gm-actionbar`, Bakin's selection bar `.selbar`): a dark pill in the
//! filters' place while something is selected, «N seleccionadas» at the start and the actions at
//! the end. The actions are plain chips (13 px, `padding-inline: 12px`, 2 rem tall: app.css
//! `.selbar .gm-chip`), a danger one, the primary «Listo», and round icon buttons with their
//! name as a tooltip ([`IconButton`]).

use std::rc::Rc;

use gpui::{div, prelude::*, px, AnyElement, App, ClickEvent, FontWeight, IntoElement, RenderOnce, SharedString, Window};

use super::icon::{Icon, IconKind};
use super::kit::{self, lh};
use super::tooltip::hint;
use super::{focus_handle, ui_font, ui_font_weight};
use crate::registry::{self, Meta, Role};
use crate::{color, tokens};

type OnClick = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// The bar's fill and hairline (`--gm-actionbar-fill`, `--gm-actionbar-rim` at its 0.5 px).
pub const FILL: u32 = 0x242132f0;
pub const RIM: u32 = 0xffffff12;
pub const CHIP_TEXT: f32 = tokens::FS_13;
pub const CHIP_H: f32 = 32.0;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ActionKind {
    Plain,
    Danger,
    Primary,
}

/// One action of the bar: a plain chip with text.
#[derive(IntoElement)]
pub struct Action {
    test_id: SharedString,
    tab_index: isize,
    text: SharedString,
    kind: ActionKind,
    on_click: Option<OnClick>,
}

impl Action {
    pub fn new(test_id: impl Into<SharedString>, tab_index: isize, text: impl Into<SharedString>) -> Self {
        Self { test_id: test_id.into(), tab_index, text: text.into(), kind: ActionKind::Plain, on_click: None }
    }
    pub fn danger(mut self) -> Self {
        self.kind = ActionKind::Danger;
        self
    }
    pub fn primary(mut self) -> Self {
        self.kind = ActionKind::Primary;
        self
    }
    pub fn on_click(mut self, f: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(f));
        self
    }
}

impl RenderOnce for Action {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let focus = focus_handle(&self.test_id, self.tab_index, window, cx);
        let ring = kit::focus_visible(&focus, window);
        let (fill, hover, ink) = match self.kind {
            ActionKind::Primary => (Some(tokens::C_INK_STRONG), kit::mix(tokens::C_INK_STRONG, 0.86), tokens::GM_INK_INVERSE),
            ActionKind::Danger => (None, tokens::GM_CHIP_FILL_HOVER, tokens::C_DANGER_SOFT),
            ActionKind::Plain => (None, tokens::GM_CHIP_FILL_HOVER, tokens::GM_INK),
        };
        let mut el = div()
            .id(self.test_id.clone())
            .accessibility_id(self.test_id.clone())
            .role(gpui::Role::Button)
            .aria_label(self.text.clone())
            .track_focus(&focus)
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .min_h(px(CHIP_H))
            .px(px(tokens::SP_12))
            .py(px(CHIP_TEXT * 0.45))
            .rounded(px(tokens::R_PILL))
            .when_some(fill, |d, f| d.bg(color(f)))
            .text_color(color(ink))
            .font(if self.kind == ActionKind::Primary { ui_font_weight(FontWeight::SEMIBOLD) } else { ui_font() })
            .text_size(px(CHIP_TEXT))
            .line_height(lh(CHIP_TEXT))
            .whitespace_nowrap()
            .cursor_pointer()
            .hover(move |s| s.bg(color(hover)))
            .child(self.text.clone())
            .when(ring, |d| d.child(kit::focus_ring_el(CHIP_H / 2.0)));
        if let Some(f) = self.on_click {
            el = el.on_click(move |e, w, cx| f(e, w, cx));
        }
        el.child(registry::overlay(Meta::new(self.test_id, Role::Chip).tab(self.tab_index, &focus).label(self.text)))
    }
}

/// A round button with only an icon (`.gm-chip-round`, plain): its name is the accessible label
/// and the tooltip (the web's `aria-label` + `title`).
#[derive(IntoElement)]
pub struct IconButton {
    test_id: SharedString,
    tab_index: isize,
    icon: IconKind,
    label: SharedString,
    size: f32,
    icon_size: f32,
    /// Its menu is open: no tooltip over the menu (the web's `title` doesn't show then), B13.
    expanded: bool,
    on_click: Option<OnClick>,
}

impl IconButton {
    pub fn new(test_id: impl Into<SharedString>, tab_index: isize, icon: IconKind, label: impl Into<SharedString>) -> Self {
        Self { test_id: test_id.into(), tab_index, icon, label: label.into(), size: CHIP_H, icon_size: tokens::ICON, expanded: false, on_click: None }
    }
    /// Its side (2 rem by default, as in the selection bar).
    pub fn size(mut self, px: f32) -> Self {
        self.size = px.max(tokens::HIT_MIN);
        self
    }
    /// The icon's side (16 px; glass-midas' plain chip draws it at 1.25 em).
    pub fn icon_size(mut self, px: f32) -> Self {
        self.icon_size = px;
        self
    }
    pub fn on_click(mut self, f: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(f));
        self
    }
    /// It opens a menu and the menu is open (`aria-expanded`; the tooltip stays away).
    pub fn expanded(mut self, on: bool) -> Self {
        self.expanded = on;
        self
    }
}

impl RenderOnce for IconButton {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let focus = focus_handle(&self.test_id, self.tab_index, window, cx);
        let ring = kit::focus_visible(&focus, window);
        let mut el = div()
            .id(self.test_id.clone())
            .accessibility_id(self.test_id.clone())
            .role(gpui::Role::Button)
            .aria_label(self.label.clone())
            .track_focus(&focus)
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(self.size))
            .rounded(px(tokens::R_PILL))
            .text_color(color(tokens::GM_INK))
            .cursor_pointer()
            .hover(|s| s.bg(color(tokens::GM_CHIP_FILL_HOVER)))
            .when(!self.expanded, |d| d.tooltip(hint(self.label.clone())))
            .when(self.expanded, |d| d.aria_expanded(true))
            .child(Icon::new(self.icon).size(self.icon_size))
            .when(ring, |d| d.child(kit::focus_ring_el(self.size / 2.0)));
        if let Some(f) = self.on_click {
            el = el.on_click(move |e, w, cx| f(e, w, cx));
        }
        el.child(registry::overlay(Meta::new(self.test_id, Role::Button).tab(self.tab_index, &focus).label(self.label)))
    }
}

#[derive(IntoElement)]
pub struct ActionBar {
    test_id: SharedString,
    count: SharedString,
    actions: Vec<AnyElement>,
}

impl ActionBar {
    /// `count` is the text at the start ("3 seleccionadas").
    pub fn new(test_id: impl Into<SharedString>, count: impl Into<SharedString>) -> Self {
        Self { test_id: test_id.into(), count: count.into(), actions: Vec::new() }
    }
    pub fn action(mut self, a: Action) -> Self {
        self.actions.push(a.into_any_element());
        self
    }
    /// Any element among the actions (an [`IconButton`] with its menu under it).
    pub fn element(mut self, el: impl IntoElement) -> Self {
        self.actions.push(el.into_any_element());
        self
    }
    pub fn icon(mut self, b: IconButton) -> Self {
        self.actions.push(b.into_any_element());
        self
    }
}

impl RenderOnce for ActionBar {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        div()
            .id(self.test_id.clone())
            .accessibility_id(self.test_id.clone())
            .role(gpui::Role::Toolbar)
            .aria_label(self.count.clone())
            .relative()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap_x(px(tokens::GM_SPACE_MD))
            .gap_y(px(tokens::GM_SPACE_XS))
            .min_h(px(41.6))
            .pl(px(tokens::GM_SPACE_LG))
            .pr(px(4.8))
            .py(px(tokens::SP_4))
            .rounded(px(tokens::R_PILL))
            .bg(color(FILL))
            .font(ui_font())
            .text_color(color(tokens::GM_INK))
            .child(div().absolute().top_0().left_0().size_full().rounded(px(tokens::R_PILL)).border_1().border_color(color(RIM)))
            // «3 seleccionadas» is said as it changes (B6, QA C597)
            .child(super::live_region(
                format!("{}-count", self.test_id),
                gpui::accesskit::Role::Status,
                self.count.clone(),
                div()
                    .relative()
                    .font(ui_font_weight(FontWeight::SEMIBOLD))
                    .text_size(px(tokens::GM_TEXT_SM))
                    .line_height(lh(tokens::GM_TEXT_SM))
                    .child(self.count.clone()),
            ))
            // its max-content width, grown to the line: on a line of its own (narrow) it wraps at
            // the bar's width with the last ones right-aligned, like the web's (B13: taffy wrapped
            // it at what was left beside the count)
            .child(div().relative().flex().flex_wrap().flex_grow(1.0).items_center().justify_end().gap(px(2.)).ml_auto().children(self.actions))
            .child(registry::overlay(Meta::new(self.test_id, Role::ActionBar).label(self.count)))
    }
}
