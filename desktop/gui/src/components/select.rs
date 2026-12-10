//! Select (glass-midas `gm-select`): a field-like button (`.gm-input .gm-select-trigger`) and its
//! list on frosted glass under it, a droplet under the option in focus, a tick on the chosen one.
//!
//! Keyboard, like gm-select: on the button Enter, Space, ↓ or ↑ open the list; with it open the
//! arrows, Home, End, PageUp/PageDown and typing the first letters move through the options,
//! Enter or Space picks, Escape closes (and doesn't reach a dialog around it), Tab closes and
//! moves on. A click outside closes it. Focus stays on the button the whole time (the options
//! aren't tab stops: they're `Role::Option` in the registry, each ≥ 24 px).
//!
//! The owner keeps the value and gets [`Select::on_change`]; whether the list is open lives here.

use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{
    anchored, deferred, div, prelude::*, px, relative, App, FontWeight, IntoElement, KeyDownEvent, MouseButton,
    RenderOnce, SharedString, Window,
};

use super::icon::{Icon, IconKind};
use super::kit::{self, frost_layers, lh};
use super::{focus_handle, lift, ui_font, ui_font_weight};
use crate::registry::{self, Meta, Role};
use crate::{color, tokens};

type OnChange = Rc<dyn Fn(&SharedString, &mut Window, &mut App)>;
type Pick = Rc<dyn Fn(usize, &mut Window, &mut App)>;

/// The trigger's text (glass-midas inherits the page's 16 px).
pub const TEXT: f32 = 16.0;
/// An option's text: 0.9rem.
pub const OPTION_TEXT: f32 = 14.4;
/// The list's tallest: min(20rem, 50vh).
pub const LIST_MAX_H: f32 = 320.0;

#[derive(Clone)]
enum Item {
    Option { value: SharedString, text: SharedString, disabled: bool },
    Group(SharedString),
}

#[derive(Clone, Default)]
struct OpenState {
    open: bool,
    /// Index into the items of the option in focus (the droplet).
    active: usize,
    typed: String,
    typed_at: Option<Instant>,
    /// Set once the first frame decided whether to start open.
    started: bool,
}

#[derive(IntoElement)]
pub struct Select {
    test_id: SharedString,
    tab_index: isize,
    label: SharedString,
    items: Vec<Item>,
    value: Option<SharedString>,
    placeholder: SharedString,
    disabled: bool,
    initially_open: bool,
    on_change: Option<OnChange>,
    style: gpui::StyleRefinement,
}

impl Select {
    /// `label` names it for screen readers ("Idioma").
    pub fn new(test_id: impl Into<SharedString>, tab_index: isize, label: impl Into<SharedString>) -> Self {
        Self {
            test_id: test_id.into(),
            tab_index,
            label: label.into(),
            items: Vec::new(),
            value: None,
            placeholder: "Elige una opción".into(),
            disabled: false,
            initially_open: false,
            on_change: None,
            style: Default::default(),
        }
    }
    pub fn option(mut self, value: impl Into<SharedString>, text: impl Into<SharedString>) -> Self {
        self.items.push(Item::Option { value: value.into(), text: text.into(), disabled: false });
        self
    }
    pub fn disabled_option(mut self, value: impl Into<SharedString>, text: impl Into<SharedString>) -> Self {
        self.items.push(Item::Option { value: value.into(), text: text.into(), disabled: true });
        self
    }
    /// A group name over the options that follow (small, upper case).
    pub fn group(mut self, name: impl Into<SharedString>) -> Self {
        self.items.push(Item::Group(name.into()));
        self
    }
    pub fn value(mut self, v: impl Into<SharedString>) -> Self {
        self.value = Some(v.into());
        self
    }
    /// What the button says while nothing is chosen.
    pub fn placeholder(mut self, text: impl Into<SharedString>) -> Self {
        self.placeholder = text.into();
        self
    }
    pub fn disabled(mut self, on: bool) -> Self {
        self.disabled = on;
        self
    }
    /// Opens the list the first time it's drawn (the gallery's sample of an open select).
    pub fn initially_open(mut self, on: bool) -> Self {
        self.initially_open = on;
        self
    }
    pub fn on_change(mut self, f: impl Fn(&SharedString, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(f));
        self
    }
    /// The test id of one option.
    pub fn option_id(test_id: &str, value: &str) -> SharedString {
        format!("{test_id}-opt-{value}").into()
    }
    /// The test id of the open list.
    pub fn list_id(test_id: &str) -> SharedString {
        format!("{test_id}-list").into()
    }
}

impl Styled for Select {
    fn style(&mut self) -> &mut gpui::StyleRefinement {
        &mut self.style
    }
}

/// Where the arrows go from `from` (an item index): the next option that can be picked.
fn step(items: &[Item], from: usize, key: &str) -> Option<usize> {
    let pickable: Vec<usize> = items
        .iter()
        .enumerate()
        .filter(|(_, it)| matches!(it, Item::Option { disabled: false, .. }))
        .map(|(i, _)| i)
        .collect();
    let first = *pickable.first()?;
    let last = *pickable.last()?;
    let at = pickable.iter().position(|&i| i == from);
    let n = pickable.len();
    let pos = |p: usize| Some(pickable[p.min(n - 1)]);
    match (key, at) {
        ("home", _) => Some(first),
        ("end", _) => Some(last),
        ("down", Some(p)) => pos(p + 1),
        ("up", Some(p)) => pos(p.saturating_sub(1)),
        ("pagedown", Some(p)) => pos(p + 10),
        ("pageup", Some(p)) => pos(p.saturating_sub(10)),
        (_, None) => Some(first),
        _ => None,
    }
}

/// Typeahead: the first option after `from` whose text starts with `typed`.
fn find_typed(items: &[Item], from: usize, typed: &str) -> Option<usize> {
    let n = items.len();
    (0..n).map(|k| (from + k) % n).find(|&i| match &items[i] {
        Item::Option { text, disabled: false, .. } => text.to_lowercase().starts_with(typed),
        _ => false,
    })
}

impl RenderOnce for Select {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let focus = focus_handle(&self.test_id, self.tab_index, window, cx);
        let state = kit::keyed(&self.test_id, "open", window, cx, OpenState::default);
        let items: Rc<Vec<Item>> = Rc::new(self.items);
        let chosen = items.iter().position(|it| matches!(it, Item::Option { value, .. } if Some(value) == self.value.as_ref()));
        if !state.read(cx).started {
            let open = self.initially_open && !self.disabled;
            state.update(cx, |s, _| {
                s.started = true;
                s.open = open;
                s.active = chosen.unwrap_or(0);
            });
        }
        let s = state.read(cx).clone();
        let open = s.open && !self.disabled;
        let chosen_text: Option<SharedString> = chosen.and_then(|i| match &items[i] {
            Item::Option { text, .. } => Some(text.clone()),
            _ => None,
        });
        let shown = chosen_text.clone().unwrap_or(self.placeholder.clone());
        // gm-select greys the chosen option too when its value is "" («Cualquier forma»: B13)
        let placeholder = chosen_text.is_none() || chosen.is_some_and(|i| matches!(&items[i], Item::Option { value, .. } if value.is_empty()));
        let trigger_bounds = registry::find(window, &self.test_id).map(|n| n.bounds);
        let ring = !self.disabled && kit::focus_visible(&focus, window);

        let pick: Pick = {
            let state = state.clone();
            let items = items.clone();
            let on_change = self.on_change.clone();
            Rc::new(move |i, w, cx| {
                state.update(cx, |s, cx| {
                    s.open = false;
                    cx.notify();
                });
                if let (Some(Item::Option { value, disabled: false, .. }), Some(f)) = (items.get(i), &on_change) {
                    f(value, w, cx);
                }
                w.refresh();
            })
        };

        let on_key = {
            let state = state.clone();
            let items = items.clone();
            let pick = pick.clone();
            let disabled = self.disabled;
            move |e: &KeyDownEvent, w: &mut Window, cx: &mut App| {
                if disabled || kit::modified(e) {
                    return;
                }
                let k = kit::key(e).to_string();
                let s = state.read(cx).clone();
                if !s.open {
                    if matches!(k.as_str(), "enter" | "space" | "down" | "up") {
                        w.prevent_default();
                        cx.stop_propagation();
                        state.update(cx, |s, cx| {
                            s.open = true;
                            s.active = chosen.unwrap_or_else(|| step(&items, usize::MAX, "home").unwrap_or(0));
                            cx.notify();
                        });
                        w.refresh();
                    }
                    return;
                }
                match k.as_str() {
                    "escape" => {
                        cx.stop_propagation();
                        state.update(cx, |s, cx| {
                            s.open = false;
                            cx.notify();
                        });
                        w.refresh();
                    }
                    "tab" => {
                        state.update(cx, |s, cx| {
                            s.open = false;
                            cx.notify();
                        });
                    }
                    "enter" | "space" => {
                        w.prevent_default();
                        cx.stop_propagation();
                        pick(s.active, w, cx);
                    }
                    "down" | "up" | "home" | "end" | "pageup" | "pagedown" => {
                        w.prevent_default();
                        cx.stop_propagation();
                        if let Some(next) = step(&items, s.active, &k) {
                            state.update(cx, |s, cx| {
                                s.active = next;
                                cx.notify();
                            });
                            w.refresh();
                        }
                    }
                    _ if k.chars().count() == 1 => {
                        cx.stop_propagation();
                        let now = Instant::now();
                        let fresh = s.typed_at.is_some_and(|t| now.duration_since(t) < Duration::from_secs(1));
                        let typed = if fresh { format!("{}{}", s.typed, k) } else { k.clone() };
                        // a new word starts searching after the active one; more letters refine it
                        let from = if typed.chars().count() == 1 { s.active + 1 } else { s.active };
                        let found = find_typed(&items, from, &typed);
                        state.update(cx, |s, cx| {
                            s.typed = typed;
                            s.typed_at = Some(now);
                            if let Some(i) = found {
                                s.active = i;
                            }
                            cx.notify();
                        });
                        w.refresh();
                    }
                    _ => {}
                }
            }
        };

        let mut trigger = div()
            .id(self.test_id.clone())
            .accessibility_id(self.test_id.clone())
            .role(gpui::Role::ComboBox)
            .aria_label(self.label.clone())
            .aria_expanded(open)
            .aria_value(shown.clone())
            .track_focus(&focus)
            .relative()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(tokens::GM_SPACE_SM))
            .min_h(px(44.))
            .px(px(TEXT * 0.9))
            .py(px(TEXT * 0.6))
            .rounded(px(tokens::GM_RADIUS_SM))
            .bg(color(if open { tokens::GM_CHIP_FILL_HOVER } else { tokens::GM_CHIP_FILL }))
            .font(ui_font())
            .text_size(px(TEXT))
            .line_height(lh(TEXT))
            .text_color(color(tokens::GM_INK))
            .when(ring, |d| d.bg(color(tokens::GM_CHIP_FILL_HOVER)).child(kit::focus_ring_el(tokens::GM_RADIUS_SM)))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .when(placeholder, |d| d.text_color(color(tokens::GM_INK_MUTED)))
                    .child(shown.clone()),
            )
            .child(
                Icon::new(if open { IconKind::ChevronUp } else { IconKind::ChevronDown })
                    .size(TEXT * 1.1)
                    .color(tokens::GM_INK_MUTED),
            );
        trigger.style().refine(&self.style);
        if self.disabled {
            trigger = trigger.opacity(0.5);
        } else {
            let state_click = state.clone();
            let focus_click = focus.clone();
            trigger = trigger
                .cursor_pointer()
                .hover(|s| s.bg(color(tokens::GM_CHIP_FILL_HOVER)))
                .on_key_down(on_key)
                .on_mouse_down(MouseButton::Left, move |_, w, cx| {
                    cx.stop_propagation();
                    focus_click.focus(w, cx);
                    state_click.update(cx, |s, cx| {
                        s.open = !s.open;
                        s.active = chosen.unwrap_or(0);
                        cx.notify();
                    });
                    w.refresh();
                });
        }

        if open {
            let list_id = Select::list_id(&self.test_id);
            let width = trigger_bounds.map(|b| b.size.width).unwrap_or(px(160.));
            let close_out = state.clone();
            let mut list = div()
                .id(list_id.clone())
                .accessibility_id(list_id.clone())
                .role(gpui::Role::ListBox)
                .aria_label(self.label.clone())
                .relative()
                .mt(px(8.))
                .min_w(width)
                .rounded(px(16.))
                .shadow(lift())
                .occlude()
                .font(ui_font())
                .text_color(color(tokens::GM_INK))
                .on_mouse_down(MouseButton::Left, kit::stop)
                .on_mouse_down_out(move |e, w, cx| {
                    // the button toggles it itself
                    if trigger_bounds.is_some_and(|b| b.contains(&e.position)) {
                        return;
                    }
                    close_out.update(cx, |s, cx| {
                        s.open = false;
                        cx.notify();
                    });
                    w.refresh();
                })
                .children(frost_layers(16.));
            let mut rows = div()
                .id(SharedString::from(format!("{list_id}-scroll")))
                .relative()
                .flex()
                .flex_col()
                .p(px(4.8))
                .max_h(px(LIST_MAX_H.min(f32::from(window.viewport_size().height) * 0.5)))
                .overflow_y_scroll();
            for (i, item) in items.iter().enumerate() {
                rows = match item {
                    Item::Group(name) => rows.child(
                        div()
                            .flex_none()
                            .px(px(12.))
                            .pt(px(9.6))
                            .pb(px(4.))
                            .text_size(px(tokens::GM_TEXT_XS))
                            .line_height(lh(tokens::GM_TEXT_XS))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(color(tokens::GM_INK_MUTED))
                            .child(SharedString::from(name.to_uppercase())),
                    ),
                    Item::Option { value, text, disabled } => {
                        let id = Select::option_id(&self.test_id, value);
                        let selected = Some(i) == chosen;
                        let active = i == s.active;
                        let mut row = div()
                            .id(id.clone())
                            .accessibility_id(id.clone())
                            .role(gpui::Role::ListBoxOption)
                            .aria_label(text.clone())
                            .aria_selected(selected)
                            .relative()
                            .flex_none()
                            .flex()
                            .items_center()
                            .min_h(px(tokens::HIT_MIN))
                            .px(px(12.))
                            .py(px(8.))
                            .rounded(px(tokens::GM_RADIUS_SM))
                            .text_size(px(OPTION_TEXT))
                            .line_height(lh(OPTION_TEXT))
                            .whitespace_nowrap()
                            .when(active, |d| d.child(kit::droplet(tokens::GM_RADIUS_SM, Some(tokens::GM_HIGHLIGHT_GLOW))))
                            .when(selected, |d| d.font(ui_font_weight(FontWeight::SEMIBOLD)).pr(px(35.2)))
                            .child(text.clone());
                        if selected {
                            row = row.child(
                                div()
                                    .absolute()
                                    .top_0()
                                    .bottom_0()
                                    .right(px(11.2))
                                    .flex()
                                    .items_center()
                                    .child(Icon::new(IconKind::Check).size(14.4)),
                            );
                        }
                        if *disabled {
                            row = row.opacity(0.45);
                        } else {
                            let st = state.clone();
                            let pick = pick.clone();
                            row = row
                                .cursor_pointer()
                                .on_mouse_move(move |_, w, cx| {
                                    if st.read(cx).active != i {
                                        st.update(cx, |s, cx| {
                                            s.active = i;
                                            cx.notify();
                                        });
                                        w.refresh();
                                    }
                                })
                                .on_click(move |_, w, cx| pick(i, w, cx));
                        }
                        rows.child(row.child(registry::overlay(Meta::new(id, Role::Option).label(text.clone()))))
                    }
                };
            }
            list = list.child(rows).child(registry::overlay(Meta::new(list_id, Role::Popover).label(self.label.clone())));
            trigger = trigger.child(
                div()
                    .absolute()
                    .left_0()
                    .top(relative(1.))
                    .child(deferred(anchored().snap_to_window().child(list)).with_priority(1)),
            );
        }

        trigger.child(registry::overlay(
            Meta::new(self.test_id, Role::Select).tab(self.tab_index, &focus).label(self.label).enabled(!self.disabled),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn items() -> Vec<Item> {
        let o = |v: &'static str, d: bool| Item::Option { value: v.into(), text: v.into(), disabled: d };
        vec![Item::Group("g".into()), o("alfa", false), o("beta", true), o("gama", false), o("delta", false)]
    }

    #[test]
    fn the_arrows_skip_groups_and_disabled_options() {
        let it = items();
        assert_eq!(step(&it, 1, "down"), Some(3));
        assert_eq!(step(&it, 3, "up"), Some(1));
        assert_eq!(step(&it, 1, "up"), Some(1));
        assert_eq!(step(&it, 4, "down"), Some(4));
        assert_eq!(step(&it, 3, "home"), Some(1));
        assert_eq!(step(&it, 1, "end"), Some(4));
        assert_eq!(step(&it, 1, "pagedown"), Some(4));
        assert_eq!(step(&it, usize::MAX, "home"), Some(1));
    }

    #[test]
    fn typing_finds_the_next_match() {
        let it = items();
        assert_eq!(find_typed(&it, 0, "g"), Some(3));
        assert_eq!(find_typed(&it, 4, "a"), Some(1));
        assert_eq!(find_typed(&it, 0, "b"), None); // beta is disabled
        assert_eq!(find_typed(&it, 0, "del"), Some(4));
    }
}
