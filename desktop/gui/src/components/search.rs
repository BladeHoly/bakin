//! Search (glass-midas `gm-search`, `material="frost"` as Bakin's «Ir a» uses it): a glass pill
//! with the loupe, the field (gpui-kit's `Input`) and an optional shortcut (`<kbd>Ctrl K</kbd>`);
//! under it, 8 px down, the results on frosted glass (radius 24): a title and up to two muted lines
//! each, the selected one on a droplet; «Sin resultados» when nothing matched.
//!
//! Keyboard, like gm-search (on the field): ↓/↑ move the selection, Enter picks it, Escape
//! closes the results ([`Search::on_dismiss`]) and doesn't reach a dialog around. The owner keeps
//! the query (the `InputState`), the results, the selection and whether they're open.

use std::rc::Rc;

use gpui::{
    anchored, deferred, div, prelude::*, px, App, Entity, Focusable, IntoElement, KeyDownEvent, MouseButton,
    RenderOnce, SharedString, Window,
};
use gpui_kit::component::input::{Input, InputState};

use super::icon::{Icon, IconKind};
use super::kit::{self, frost_layers, lh};
use super::{lift, ui_font, RIM};
use crate::registry::{self, Meta, Role};
use crate::{color, tokens};

type OnPick = Rc<dyn Fn(usize, &mut Window, &mut App)>;
type Action = Rc<dyn Fn(&mut Window, &mut App)>;

pub const TEXT: f32 = 16.0;
/// `small` in the results: the browser's «smaller» of 16 px.
pub const SMALL: f32 = 13.333;

#[derive(Clone)]
pub struct SearchResult {
    pub title: SharedString,
    pub text: Option<SharedString>,
}

impl SearchResult {
    pub fn new(title: impl Into<SharedString>) -> Self {
        Self { title: title.into(), text: None }
    }
    pub fn text(mut self, t: impl Into<SharedString>) -> Self {
        self.text = Some(t.into());
        self
    }
}

#[derive(IntoElement)]
pub struct Search {
    test_id: SharedString,
    tab_index: isize,
    label: SharedString,
    state: Entity<InputState>,
    shortcut: Option<SharedString>,
    results: Option<Vec<SearchResult>>,
    selected: usize,
    empty_text: SharedString,
    on_select: Option<OnPick>,
    on_pick: Option<OnPick>,
    on_dismiss: Option<Action>,
    /// The results in the layout, under the field, not floating (`#download-hub
    /// .gm-search-results { position: static }`).
    inline: bool,
}

impl Search {
    pub fn new(test_id: impl Into<SharedString>, tab_index: isize, label: impl Into<SharedString>, state: &Entity<InputState>) -> Self {
        Self {
            test_id: test_id.into(),
            tab_index,
            label: label.into(),
            state: state.clone(),
            shortcut: None,
            results: None,
            selected: 0,
            empty_text: "Sin resultados".into(),
            on_select: None,
            on_pick: None,
            on_dismiss: None,
            inline: false,
        }
    }
    /// The results take their place under the field (in a dialog) instead of floating over.
    pub fn inline(mut self, on: bool) -> Self {
        self.inline = on;
        self
    }
    /// The shortcut shown at the end ("Ctrl K").
    pub fn shortcut(mut self, keys: impl Into<SharedString>) -> Self {
        self.shortcut = Some(keys.into());
        self
    }
    /// Open with these results (empty: «Sin resultados»).
    pub fn results(mut self, r: Vec<SearchResult>, selected: usize) -> Self {
        self.selected = selected.min(r.len().saturating_sub(1));
        self.results = Some(r);
        self
    }
    pub fn empty_text(mut self, t: impl Into<SharedString>) -> Self {
        self.empty_text = t.into();
        self
    }
    /// The arrows moved the selection (or the pointer went over a result).
    pub fn on_select(mut self, f: impl Fn(usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_select = Some(Rc::new(f));
        self
    }
    /// Enter or a click on a result.
    pub fn on_pick(mut self, f: impl Fn(usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_pick = Some(Rc::new(f));
        self
    }
    /// Escape or a click outside: close the results.
    pub fn on_dismiss(mut self, f: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_dismiss = Some(Rc::new(f));
        self
    }
    pub fn result_id(test_id: &str, i: usize) -> SharedString {
        format!("{test_id}-result-{i}").into()
    }
    pub fn results_id(test_id: &str) -> SharedString {
        format!("{test_id}-results").into()
    }
}

impl RenderOnce for Search {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let focus = self.state.read(cx).focus_handle(cx).tab_index(self.tab_index).tab_stop(true);
        let focused = focus.is_focused(window);
        let n = self.results.as_ref().map(|r| r.len()).unwrap_or(0);
        let open = self.results.is_some();
        let sel = self.selected;
        let (on_select, on_pick, on_dismiss) = (self.on_select.clone(), self.on_pick.clone(), self.on_dismiss.clone());
        let mut field = div()
            .id(self.test_id.clone())
            .accessibility_id(self.test_id.clone())
            .role(gpui::Role::SearchInput)
            .aria_label(self.label.clone())
            .aria_expanded(open)
            .relative()
            .flex()
            .items_center()
            .gap(px(9.6))
            .px(px(TEXT))
            .py(px(9.6))
            .rounded(px(tokens::R_PILL))
            .shadow(lift())
            .font(ui_font())
            .text_size(px(TEXT))
            .line_height(lh(TEXT))
            .text_color(color(tokens::GM_INK))
            // the keys reach this box before the field's own bindings
            .capture_key_down(move |e: &KeyDownEvent, w, cx| {
                if kit::modified(e) {
                    return;
                }
                match kit::key(e) {
                    "down" if open && n > 0 => {
                        cx.stop_propagation();
                        if let Some(f) = &on_select {
                            f((sel + 1).min(n - 1), w, cx);
                        }
                    }
                    "up" if open && n > 0 => {
                        cx.stop_propagation();
                        if let Some(f) = &on_select {
                            f(sel.saturating_sub(1), w, cx);
                        }
                    }
                    "enter" if open && n > 0 => {
                        cx.stop_propagation();
                        if let Some(f) = &on_pick {
                            f(sel, w, cx);
                        }
                    }
                    "escape" if open => {
                        cx.stop_propagation();
                        if let Some(f) = &on_dismiss {
                            f(w, cx);
                        }
                    }
                    _ => {}
                }
            })
            .children(frost_layers(tokens::R_PILL))
            .child(div().relative().flex().items_center().opacity(0.7).child(Icon::new(IconKind::Search).size(17.6)))
            .child(
                div().relative().flex_1().min_w(px(0.)).h(lh(TEXT)).flex().items_center().child(
                    Input::new(&self.state)
                        .id(SharedString::from(format!("{}-edit", self.test_id)))
                        .appearance(false)
                        .px(px(0.))
                        .py(px(0.))
                        .h(lh(TEXT))
                        .text_size(px(TEXT))
                        .line_height(lh(TEXT))
                        .tab_index(self.tab_index)
                        .w_full(),
                ),
            )
            .when_some(self.shortcut.clone(), |d, k| {
                d.child(
                    div()
                        .relative()
                        .flex_none()
                        .px(px(7.2))
                        .py(px(1.6))
                        .rounded(px(tokens::GM_RADIUS_SM))
                        .child(div().absolute().top_0().left_0().size_full().rounded(px(tokens::GM_RADIUS_SM)).border_1().border_color(color(RIM)))
                        .text_size(px(11.2))
                        .line_height(lh(11.2))
                        .text_color(color(tokens::GM_INK_MUTED))
                        .child(k),
                )
            })
            .when(focused, |d| d.child(kit::focus_ring_el(tokens::R_PILL)));

        let inline = self.inline;
        let mut below: Option<gpui::AnyElement> = None;
        if let Some(results) = self.results {
            let list_id = Search::results_id(&self.test_id);
            let width = registry::find(window, &self.test_id).map(|n| n.bounds.size.width).unwrap_or(px(320.));
            let field_bounds = registry::find(window, &self.test_id).map(|n| n.bounds);
            let dismiss = self.on_dismiss.clone();
            let mut list = div()
                .id(list_id.clone())
                .accessibility_id(list_id.clone())
                .role(gpui::Role::ListBox)
                .relative()
                .mt(px(8.))
                .when(!inline, |d| d.w(width))
                .when(inline, |d| d.w_full())
                .rounded(px(24.))
                .shadow(lift())
                .occlude()
                .font(ui_font())
                .text_size(px(TEXT))
                .text_color(color(tokens::GM_INK))
                .on_mouse_down(MouseButton::Left, kit::stop)
                .on_mouse_down_out(move |e, w, cx| {
                    if field_bounds.is_some_and(|b| b.contains(&e.position)) {
                        return;
                    }
                    if let Some(f) = &dismiss {
                        f(w, cx);
                    }
                })
                .children(frost_layers(24.));
            let mut rows = div()
                .id(SharedString::from(format!("{list_id}-scroll")))
                .relative()
                .flex()
                .flex_col()
                .p(px(6.))
                .max_h(px(416f32.min(f32::from(window.viewport_size().height) * 0.6)))
                .overflow_y_scroll();
            if results.is_empty() {
                rows = rows.child(
                    div().px(px(13.6)).py(px(8.8)).line_height(lh(TEXT)).text_color(color(tokens::GM_INK_MUTED)).child(self.empty_text.clone()),
                );
            }
            for (i, r) in results.into_iter().enumerate() {
                let id = Search::result_id(&self.test_id, i);
                let on = i == sel;
                let mut row = div()
                    .id(id.clone())
                    .accessibility_id(id.clone())
                    .role(gpui::Role::ListBoxOption)
                    .aria_selected(on)
                    .aria_label(r.title.clone())
                    .relative()
                    .flex()
                    .flex_col()
                    .min_h(px(tokens::HIT_MIN))
                    .px(px(13.6))
                    .py(px(8.8))
                    .rounded(px(tokens::GM_RADIUS_MD))
                    .cursor_pointer()
                    .when(on, |d| d.child(kit::droplet(tokens::GM_RADIUS_MD, Some(tokens::GM_HIGHLIGHT_GLOW))))
                    .child(div().relative().line_height(lh(TEXT)).child(r.title.clone()))
                    .when_some(r.text.clone(), |d, t| {
                        d.child(
                            div()
                                .relative()
                                .text_size(px(SMALL))
                                .line_height(lh(SMALL))
                                .max_h(lh(SMALL) * 2.0)
                                .overflow_hidden()
                                .text_color(color(tokens::GM_INK_MUTED))
                                .child(t),
                        )
                    });
                if let Some(f) = self.on_select.clone() {
                    row = row.on_mouse_move(move |_, w, cx| {
                        if !on {
                            f(i, w, cx);
                        }
                    });
                }
                if let Some(f) = self.on_pick.clone() {
                    row = row.on_click(move |_, w, cx| f(i, w, cx));
                }
                rows = rows.child(row.child(registry::overlay(Meta::new(id, Role::Option).label(r.title))));
            }
            list = list.child(rows).child(registry::overlay(Meta::new(list_id, Role::Popover)));
            if inline {
                below = Some(list.into_any_element());
            } else {
                field = field.child(div().absolute().left_0().top(gpui::relative(1.)).child(deferred(anchored().snap_to_window().child(list)).with_priority(1)));
            }
        }
        let field = field.child(registry::overlay(Meta::new(self.test_id, Role::Input).tab(self.tab_index, &focus).label(self.label)));
        if inline {
            div().flex().flex_col().w_full().min_w(px(0.)).child(field).children(below).into_any_element()
        } else {
            field.into_any_element()
        }
    }
}
