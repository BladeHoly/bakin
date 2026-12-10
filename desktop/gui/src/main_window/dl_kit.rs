//! The small pieces Descargas, Convertir and the «Descargar» hub draw the way app.css does (B13,
//! docs/research/2026-11-13-b13-descargas.md): the `.scope` rows of `#hub-nav` (an icon, the name,
//! the current one on `--c-fill-3`), `.chips.group` (a pill track with equal chips), the hub's
//! `.gm-input` (16 px, 2.75rem), `.hint`, `.card h3` and the nav's icons, verbatim from
//! index.html.

use std::rc::Rc;

use gpui::{div, prelude::*, px, AnyElement, App, Entity, Focusable, FontWeight, IntoElement, SharedString, Window};
use gpui_kit::component::input::{Input, InputState};

use crate::bakin::{icon, pressed};
use crate::components::{focus_handle, ui_font, ui_font_weight};
use crate::registry::{self, Meta, Role};
use crate::{color, tokens};

// ---- #hub-nav's icons (index.html), and «Desde Spotify»'s (the native app's own section)
pub const ICON_CATALOG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="10.5" cy="10.5" r="6.5"/><path d="m20 20-4.8-4.8M8.5 13V8l4-1v4.5"/><circle cx="7.6" cy="13" r="1"/><circle cx="11.6" cy="11.5" r="1"/></svg>"##;
pub const ICON_WALLHAVEN: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="4" width="18" height="14" rx="3"/><path d="m3 15 5-5 5 5 3-3 5 5M8 21h8"/></svg>"##;
pub const ICON_LINK: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M9 18V5l12-2v13"/><circle cx="6" cy="18" r="3"/><circle cx="18" cy="16" r="3"/></svg>"##;
/// A list going into a note: songs taken from somewhere else (not Spotify's logo).
pub const ICON_SPOTIFY: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M3 6h10M3 11h10M3 16h6"/><path d="M17 18V8l4-1"/><circle cx="15" cy="18" r="2"/></svg>"##;
/// The folder of «Dónde guardar» › «Otra carpeta» (`#cv-outdir-pick`).
pub const ICON_FOLDER: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="2" stroke-linejoin="round"><path d="M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z"/></svg>"##;
type OnClick = Rc<dyn Fn(&mut Window, &mut App)>;
type OnValue = Rc<dyn Fn(&SharedString, &mut Window, &mut App)>;

/// `.scope`: an entry of `#hub-nav` (and of any `.scopes` list): 22 px for the icon, the name at
/// 13 px, 6×8 px of padding, radius 12; hover `--c-fill-2`, the current one `--c-fill-3` with its
/// icon in full ink.
pub fn scope_row(id: impl Into<SharedString>, tab: isize, svg: &'static str, name: impl Into<SharedString>, current: bool, window: &mut Window, cx: &mut App, on_click: impl Fn(&mut Window, &mut App) + 'static) -> AnyElement {
    let id: SharedString = id.into();
    let name: SharedString = name.into();
    let focus = focus_handle(&id, tab, window, cx);
    let f: OnClick = Rc::new(on_click);
    div()
        .id(id.clone())
        .accessibility_id(id.clone())
        .role(gpui::Role::Tab)
        .aria_label(name.clone())
        .aria_selected(current)
        .track_focus(&focus)
        .relative()
        .flex()
        .items_center()
        .gap(px(tokens::SP_10))
        .w_full()
        .min_h(px(tokens::HIT_MIN))
        .px(px(tokens::SP_8))
        .py(px(tokens::SP_6))
        .rounded(px(tokens::R_12))
        .font(ui_font())
        .text_size(px(tokens::FS_13))
        .line_height(px(17.))
        .text_color(color(tokens::GM_INK))
        .cursor_pointer()
        .when(current, |d| d.bg(color(tokens::C_FILL_3)))
        .when(!current, |d| d.hover(|s| s.bg(color(tokens::C_FILL_2))))
        // the ring as an overlay: a GPUI shadow shows through the see-through row as a white fill
        // (B13 final, QA C800)
        .when(crate::components::kit::focus_visible(&focus, window), |d| d.child(crate::components::kit::focus_ring_el(tokens::R_12)))
        .child(div().flex().flex_none().w(px(22.)).items_center().justify_center().child(icon(svg, 18.0, if current { tokens::GM_INK } else { tokens::GM_INK_MUTED })))
        .child(div().flex_1().min_w(px(0.)).overflow_hidden().whitespace_nowrap().text_ellipsis().child(name.clone()))
        .on_click(move |_, w, cx| f(w, cx))
        .child(registry::overlay(Meta::new(id, Role::Button).tab(tab, &focus).label(name)))
        .into_any_element()
}

/// `.chips.group`: one choice among a few, a pill track (`--c-fill-2`, a faint inset line) with
/// the chips side by side at equal widths (13 px, 2rem); the chosen one pressed (`--gm-chip-fill-on`
/// and the rim). `wrap`: `.chips.group.wrap` (radius 16, the chips wrap at their own width). Ids
/// like the kit's [`Segmented`](crate::components::Segmented): `<id>-<value>`.
pub fn chip_group(
    id: impl Into<SharedString>,
    tab: isize,
    label: impl Into<SharedString>,
    options: impl IntoIterator<Item = (SharedString, SharedString)>,
    value: &str,
    wrap: bool,
    window: &mut Window,
    cx: &mut App,
    on_change: impl Fn(&SharedString, &mut Window, &mut App) + 'static,
) -> AnyElement {
    let id: SharedString = id.into();
    let label: SharedString = label.into();
    let f: OnValue = Rc::new(on_change);
    let mut row = div()
        .id(id.clone())
        .accessibility_id(id.clone())
        .role(gpui::Role::RadioGroup)
        .aria_label(label.clone())
        .relative()
        .flex()
        .when(wrap, |d| d.flex_wrap())
        .gap(px(tokens::SP_2))
        .p(px(tokens::SP_2))
        .rounded(px(if wrap { tokens::R_16 } else { tokens::R_PILL }))
        .bg(color(tokens::C_FILL_2))
        .border_1()
        .border_color(color(0xffffff0d));
    for (i, (v, text)) in options.into_iter().enumerate() {
        let sid: SharedString = format!("{id}-{v}").into();
        let t = tab + i as isize;
        let focus = focus_handle(&sid, t, window, cx);
        let on = v.as_ref() == value;
        let mut chip = div()
            .id(sid.clone())
            .accessibility_id(sid.clone())
            .role(gpui::Role::RadioButton)
            .aria_label(text.clone())
            .aria_selected(on)
            .track_focus(&focus)
            .relative()
            .flex()
            .when(!wrap, |d| d.flex_basis(px(0.)).flex_grow(1.0).min_w(px(0.)))
            .when(wrap, |d| d.flex_grow(1.0).flex_shrink_0())
            .items_center()
            .justify_center()
            .min_h(px(32.))
            .px(px(tokens::SP_6))
            .rounded(px(tokens::R_PILL))
            .font(ui_font())
            .text_size(px(tokens::FS_13))
            .line_height(px(17.))
            .whitespace_nowrap()
            .overflow_hidden()
            .text_ellipsis()
            .text_color(color(tokens::GM_INK))
            .cursor_pointer()
            .when(!on, |d| d.hover(|s| s.bg(color(tokens::GM_CHIP_FILL_HOVER))))
            .when(crate::components::kit::focus_visible(&focus, window), |d| d.child(crate::components::kit::focus_ring_el(tokens::R_PILL)))
            .child(text.clone());
        chip = pressed(chip, on);
        let g = f.clone();
        let val = v.clone();
        chip = chip.on_click(move |_, w, cx| g(&val, w, cx));
        row = row.child(chip.child(registry::overlay(Meta::new(sid, Role::Segment).tab(t, &focus).label(text))));
    }
    row.child(registry::overlay(Meta::new(id, Role::Segmented).label(label))).into_any_element()
}

/// The hub's and Convertir's `.gm-input`: a light fill, radius 10, 2.75rem high, 16 px text; the
/// focus ring on the one being typed in.
pub fn field(id: impl Into<SharedString>, tab: isize, label: impl Into<SharedString>, state: &Entity<InputState>, window: &mut Window, cx: &mut App) -> AnyElement {
    field_box(id, tab, label, state, 0.0, window, cx).into_any_element()
}

/// [`field`]'s box, with `room` px kept free at its right (for a button inside it).
fn field_box(id: impl Into<SharedString>, tab: isize, label: impl Into<SharedString>, state: &Entity<InputState>, room: f32, window: &mut Window, cx: &mut App) -> gpui::Stateful<gpui::Div> {
    let id: SharedString = id.into();
    let label: SharedString = label.into();
    let focus = state.read(cx).focus_handle(cx).tab_index(tab).tab_stop(true);
    let focused = focus.is_focused(window);
    div()
        .id(id.clone())
        .accessibility_id(id.clone())
        .relative()
        .flex()
        .items_center()
        .w_full()
        .min_w(px(0.))
        .min_h(px(44.))
        // `.gm-input`: 0.9 em (14.4 px) to the text; gpui-kit's Input already pads 10 (B13 final, C799)
        .px(px(14.4 - 10.0))
        .when(room > 0.0, |d| d.pr(px(room)))
        .rounded(px(tokens::GM_RADIUS_SM))
        .bg(color(if focused { tokens::GM_CHIP_FILL_HOVER } else { tokens::GM_CHIP_FILL }))
        .hover(|s| s.bg(color(tokens::GM_CHIP_FILL_HOVER)))
        // the ring as an overlay: a GPUI shadow shows through the see-through fill as white (kit.rs)
        .when(focused, |d| d.child(crate::components::kit::focus_ring_el(tokens::GM_RADIUS_SM)))
        .font(ui_font())
        .text_size(px(tokens::FS_16))
        .text_color(color(tokens::GM_INK))
        .child(
            Input::new(state)
                .id(SharedString::from(format!("{id}-edit")))
                .aria_label(label.clone())
                .appearance(false)
                .text_size(px(tokens::FS_16))
                .tab_index(tab)
                .w_full(),
        )
        .child(registry::overlay(Meta::new(id, Role::Input).tab(tab, &focus).label(label)))
}

/// `.gm-input-group`: [`field`] with a round, plain button inside it at its right end (Presets'
/// «Carpeta», Convertir's «Carpeta de salida»): the folder icon and its name.
pub fn field_with_button(
    id: impl Into<SharedString>,
    tab: isize,
    label: impl Into<SharedString>,
    state: &Entity<InputState>,
    button: (&'static str, &'static str, SharedString),
    window: &mut Window,
    cx: &mut App,
    on_click: impl Fn(&mut Window, &mut App) + 'static,
) -> AnyElement {
    let (bid, svg, name) = button;
    let bid: SharedString = bid.into();
    let focus = focus_handle(&bid, tab + 1, window, cx);
    let ring = crate::components::kit::focus_visible(&focus, window);
    let b = div()
        .id(bid.clone())
        .accessibility_id(bid.clone())
        .role(gpui::Role::Button)
        .aria_label(name.clone())
        .track_focus(&focus)
        .absolute()
        .top(px(4.))
        .right(px(4.))
        .flex()
        .items_center()
        .justify_center()
        .size(px(36.))
        .rounded(px(tokens::R_PILL))
        .cursor_pointer()
        .hover(|s| s.bg(color(tokens::GM_CHIP_FILL_HOVER)))
        .when(ring, |d| d.child(crate::components::kit::focus_ring_el(tokens::R_PILL)))
        .child(icon(svg, 16.0, tokens::GM_INK))
        .on_click(move |_, w, cx| on_click(w, cx))
        .child(registry::overlay(Meta::new(bid, Role::Button).tab(tab + 1, &focus).label(name)));
    field_box(id, tab, label, state, 44.0, window, cx).child(b).into_any_element()
}

/// [`field`] of a `type="search"` box: with text, a ✕ at its right end empties it (Chromium draws
/// that ✕ in the web's `#cat-q`); the focus stays in the box.
pub fn search_field(id: impl Into<SharedString>, tab: isize, label: impl Into<SharedString>, state: &Entity<InputState>, window: &mut Window, cx: &mut App) -> AnyElement {
    let id: SharedString = id.into();
    let has_text = !state.read(cx).value().is_empty();
    let clear_id = SharedString::from(format!("{id}-clear"));
    let st = state.clone();
    div()
        .relative()
        .w_full()
        .min_w(px(0.))
        .child(field(id, tab, label, state, window, cx))
        .when(has_text, |d| {
            d.child(
                div()
                    .id(clear_id.clone())
                    .absolute()
                    .top(px(6.))
                    .right(px(6.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(px(32.))
                    .rounded(px(tokens::R_PILL))
                    .cursor_pointer()
                    .hover(|s| s.bg(color(tokens::GM_CHIP_FILL_HOVER)))
                    .child(icon(crate::bakin::icons::DL_X, 12.0, tokens::GM_INK))
                    .on_mouse_down(gpui::MouseButton::Left, |_, window, cx| {
                        cx.stop_propagation();
                        window.prevent_default();
                    })
                    .on_click(move |_, window, cx| {
                        cx.stop_propagation();
                        st.update(cx, |s, cx| s.set_value("", window, cx));
                    })
                    .child(registry::overlay(Meta::new(clear_id, Role::Button).label(crate::main_window::t("Borrar la búsqueda")))),
            )
        })
        .into_any_element()
}

/// `.hint`: 12 px, muted, wrapping.
pub fn hint(id: impl Into<SharedString>, text: impl Into<SharedString>) -> AnyElement {
    let id: SharedString = id.into();
    let text: SharedString = text.into();
    div()
        .id(id.clone())
        .relative()
        .min_w(px(0.))
        .text_size(px(tokens::FS_12))
        .line_height(px(16.))
        .text_color(color(tokens::GM_INK_MUTED))
        .child(text.clone())
        .child(registry::overlay(Meta::new(id, Role::Label).label(text)))
        .into_any_element()
}

/// A paragraph that wraps (a `p` of the web: `.lead`, a section's guide): `size` px, muted or the
/// ink; its words for the probe and screen readers, never a «clipped» one-liner (B13 final, C799).
pub fn para(id: impl Into<SharedString>, text: impl Into<SharedString>, size: f32, muted: bool) -> AnyElement {
    let id: SharedString = id.into();
    let text: SharedString = text.into();
    div()
        .id(id.clone())
        .relative()
        .min_w(px(0.))
        .text_size(px(size))
        .line_height(px((size * 1.35).round()))
        .text_color(color(if muted { tokens::GM_INK_MUTED } else { tokens::GM_INK }))
        .child(text.clone())
        .child(registry::overlay(Meta::new(id, Role::Label).label(text)))
        .into_any_element()
}

/// `.card h3`: 12 px, 600, muted, in capitals (with `(n)` after it, as `.dl-n`).
pub fn h3(id: impl Into<SharedString>, text: &str) -> AnyElement {
    let id: SharedString = id.into();
    let up: SharedString = text.to_uppercase().into();
    div()
        .id(id.clone())
        .relative()
        .text_size(px(tokens::FS_12))
        .line_height(px(16.))
        .font(ui_font_weight(FontWeight::SEMIBOLD))
        .text_color(color(tokens::GM_INK_MUTED))
        .child(up.clone())
        .child(registry::overlay(Meta::new(id, Role::Label).label(up)))
        .into_any_element()
}

/// A frosted sidebar card (`.sidebar .card`): radius 24, 12 px of padding (16 at the bottom), 8
/// between its parts.
pub fn side_card(id: impl Into<SharedString>, children: Vec<AnyElement>) -> AnyElement {
    crate::components::Surface::new(id)
        .radius(tokens::R_24)
        .padding(0.0)
        .child(div().flex().flex_col().gap(px(tokens::SP_8)).px(px(tokens::SP_12)).pt(px(tokens::SP_12)).pb(px(tokens::SP_16)).children(children))
        .into_any_element()
}
