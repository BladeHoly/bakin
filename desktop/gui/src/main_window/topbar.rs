//! Row 1 (PAR §2, `app.css` «row 1»): `[brand][toolbar]`, 52 px.
//!
//! * Brand: ☰ (`#btn-side`, «Barra lateral (Ctrl B)»), the user's «B» (images::brand_mark), «Bakin» and the version
//!   («Novedades de esta versión»). Over the sidebar's column; folded, only ☰, centred on it; at
//!   900 px and under, only ☰.
//! * Toolbar: `[tabs + «+»] [search · ring · Descargar] [⚙ · update · window buttons]`, the
//!   centre centred in the window while the sides fit (`minmax(max-content, 1fr) minmax(0, 40rem)
//!   minmax(max-content, 1fr)`); one height for the whole bar (`--tb-h`, 2.5rem).
//! * Everything that isn't a control drags the window (`data-tauri-drag-region`).

use gpui::{div, prelude::*, px, AnyElement, Context, Focusable, IntoElement, SharedString, Window};
use gpui_kit::component::input::Input;

use super::{chrome, Layout, MainWindow, Pending, View, GAP};
use crate::bakin::progress_ring::ProgressRing;
use crate::bakin::sidebar::{WIDTH, WIDTH_FOLDED};
use crate::bakin::{chip_hover, icon, icons, round_button, tabular, TopTabs, REM};
use crate::components::{focus_handle, focus_ring, hint, kit, lift, ui_font_weight, RIM};
use crate::registry::{self, Meta, Role};
use crate::{color, tokens};

/// `--tb-h`.
pub const TB_H: f32 = 2.5 * REM;
/// `.side-toggle`: 2.1rem.
pub const SIDE_TOGGLE: f32 = 2.1 * REM;
/// `.toolbar` centre: `minmax(0, 40rem)`.
pub const CENTER_MAX: f32 = 40.0 * REM;

// When the room is under the long placeholder's own width («Buscar en Música» / «Buscar en
// Imágenes», measured: `search_natural_w`) the box says «Buscar» (C813; by the room, not the
// window's width: at 720 the long one still fits, unless Descargas or Convertir took the room,
// B13 final C841). It was a fixed 12rem until the box took its text's width (C1038).
/// Under this much room (the tabs and «Descargar» took the rest) even «Buscar» doesn't fit: the
/// box folds to a round magnifier that opens it; while it's open the tabs make way (B13 final,
/// C841: with Descargas as a tab, 720 px left «B…»).
pub const SEARCH_MIN_W: f32 = 7.5 * REM;

/// Tab stops of the top row, in the web's order.
pub mod tab {
    pub const SIDE: isize = 1;
    pub const VERSION: isize = 2;
    pub const TABS: isize = 10;
    pub const SEARCH: isize = 20;
    pub const RING: isize = 21;
    pub const DOWNLOAD: isize = 22;
    pub const SETTINGS: isize = 23;
    pub const UPDATE: isize = 24;
}

/// A frosted pill (`gm-surface material=frost radius=999`): frost, tint, rim, lift.
fn pill(id: &'static str) -> gpui::Stateful<gpui::Div> {
    let [frost, tint] = kit::frost_layers(tokens::R_PILL);
    div().id(id).relative().flex().items_center().h(px(TB_H)).rounded(px(tokens::R_PILL)).shadow(lift()).child(frost).child(tint)
}

impl MainWindow {
    /// The sidebar column's width the brand sits over (`--side-w`).
    pub fn side_w(&self) -> f32 {
        if self.side_collapsed && self.view.is_library() {
            WIDTH_FOLDED
        } else {
            WIDTH
        }
    }

    /// The top search's placeholder: the space it searches, or only «Buscar» in a narrow window.
    pub fn search_placeholder(&self) -> SharedString {
        self.search_placeholder_for(self.search_short)
    }

    /// The placeholder long (`false`) or short («Buscar»), whatever the room is now.
    pub fn search_placeholder_for(&self, short: bool) -> SharedString {
        let es = if short {
            "Buscar"
        } else if self.view == View::Photos {
            "Buscar en Imágenes"
        } else if !self.view.is_library() {
            // from Descargas or Convertir a search goes back to the library (C33), whichever space
            // it was: «Buscar en Música» there read like a search of the downloads (C930)
            "Buscar en la biblioteca"
        } else {
            "Buscar en Música"
        };
        crate::main_window::t(es).into()
    }

    /// The ring: the native queue's when this binary runs one, else what [`Status`] says.
    pub fn ring(&self) -> Option<super::data::Downloads> {
        if !self.dl.live() {
            return self.status.downloads();
        }
        let s = self.dl.snapshot();
        let left = s.total_waiting + usize::from(s.running.is_some());
        if left == 0 && s.pause.is_none() {
            return None;
        }
        Some(super::data::Downloads { done: s.running.as_ref().and_then(|r| r.progress), left, paused: s.pause.map(|p| p.why.into()) })
    }

    /// The search box's own width while it waits (QA C1038, the user's 2026-12-09 request: «tan
    /// chica como el texto de adentro»): the magnifier, the placeholder, «Ctrl K» and the padding,
    /// measured with the font they're drawn in (Spanish and English differ).
    fn search_natural_w(placeholder: &SharedString, layout: Layout, window: &Window) -> f32 {
        let width = |text: &SharedString, size: f32| {
            let run = gpui::TextRun { len: text.len(), font: crate::components::ui_font(), color: gpui::black(), background_color: None, underline: None, strikethrough: None };
            f32::from(window.text_system().shape_line(text.clone(), px(size), &[run], None).width)
        };
        let (pad, gap) = if layout.tiny { (tokens::SP_12, tokens::SP_6) } else { (tokens::SP_16, tokens::SP_8) };
        let kbd = if layout.kbd { gap + width(&"Ctrl K".into(), tokens::FS_11) + 2.0 * tokens::SP_8 } else { 0.0 };
        // + 4: the caret and the layout's rounding never cut the last letter
        (2.0 * pad + REM + gap + width(placeholder, tokens::FS_14) + kbd + 4.0).ceil()
    }

    /// An invisible layer over the search's holder that keeps its width in `search_room`; the
    /// window redraws only when the box folds or unfolds (C841).
    fn search_room_probe(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let this = cx.entity().downgrade();
        let last = self.search_room;
        gpui::canvas(
            move |b, window, cx| {
                let w = f32::from(b.size.width);
                if (w - last).abs() < 0.5 {
                    return;
                }
                let this = this.clone();
                window.defer(cx, move |_, cx| {
                    let _ = this.update(cx, |m, cx| {
                        // the box's three looks: folded, «Buscar», the long placeholder
                        let long = m.search_long_w;
                        let class = |r: f32| (r > 0.0 && r < SEARCH_MIN_W) as u8 + (r > 0.0 && r + 0.5 < long) as u8;
                        let was = class(m.search_room);
                        m.search_room = w;
                        if was != class(w) {
                            cx.notify();
                        }
                    });
                });
            },
            |_, _, _, _| {},
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full()
    }

    pub(super) fn render_topbar(&mut self, layout: Layout, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let folded = self.side_collapsed && self.view.is_library() && !layout.narrow;
        let gap = if layout.tiny { tokens::SP_6 } else { GAP };

        // ---- brand
        let side_focus = focus_handle(&"btn-side".into(), tab::SIDE, window, cx);
        let expanded = if layout.narrow { self.drawer_open } else { !folded };
        let toggle = chip_hover(round_button("btn-side", SIDE_TOGGLE))
            .aria_label(crate::main_window::t("Barra lateral"))
            .aria_expanded(expanded)
            .track_focus(&side_focus)
            .when(!folded, |d| d.ml(px(-4.)))
            .tooltip(hint(crate::main_window::t("Barra lateral (Ctrl B)")))
            .on_click(cx.listener(|this, _, window, cx| this.toggle_side(window, cx)))
            .child(icon(icons::MENU, 17.0, tokens::GM_INK))
            .child(registry::overlay(Meta::new("btn-side", Role::Button).tab(tab::SIDE, &side_focus).label(crate::main_window::t("Barra lateral"))));
        let mut brand = div().id("brand").relative().flex().flex_none().items_center().gap(px(tokens::SP_10)).h(px(super::TOP_H));
        brand = if folded { brand.w_full().justify_center() } else { brand.pl(px(tokens::SP_6)) };
        brand = brand.child(div().occlude().child(toggle));
        if !layout.narrow && !folded {
            let v_focus = focus_handle(&"btn-version".into(), tab::VERSION, window, cx);
            let version = div()
                .id("btn-version")
                .accessibility_id("btn-version")
                .role(gpui::Role::Link)
                .aria_label(crate::main_window::t("Novedades de esta versión"))
                .relative()
                .occlude()
                .cursor_pointer()
                .track_focus(&v_focus)
                .py(px(tokens::SP_6))
                .my(px(-6.))
                .text_size(px(tokens::FS_12))
                .line_height(px(14.))
                .font_features(tabular())
                .text_color(color(tokens::GM_INK_MUTED))
                .hover(|s| s.text_color(color(tokens::GM_INK)).underline())
                .focus_visible(|s| s.text_color(color(tokens::GM_INK)).underline())
                // the ring around it, not a GPUI shadow: under this see-through link the shadow
                // filled it white and hid the version (B13 final d, QA C862)
                .when(kit::focus_visible(&v_focus, window), |d| d.child(kit::focus_ring_el(tokens::R_4)))
                .tooltip(hint(crate::main_window::t("Novedades de esta versión")))
                .on_click(cx.listener(|this, _, _, cx| this.open_pending(Pending::News, cx)))
                .child(self.status.version())
                .child(registry::overlay(Meta::new("btn-version", Role::Link).tab(tab::VERSION, &v_focus).label(crate::main_window::t("Novedades de esta versión"))));
            // the user's «B» (their icon's small rendition), 1:1 at the window's scaling (C965)
            let mark = div()
                .id("brand-mark")
                .relative()
                .flex_none()
                .size(px(crate::images::MARK))
                .when_some(crate::images::brand_mark(window), |d, m| d.child(m))
                .child(registry::overlay(Meta::new("brand-mark", Role::Region).label("Bakin")));
            brand = brand
                .child(mark)
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .items_start()
                        .child(div().text_size(px(tokens::FS_16)).line_height(px(18.4)).font(ui_font_weight(gpui::FontWeight::BOLD)).child("Bakin"))
                        .child(version),
                );
        }

        // the search's state first: folded, it opens over the tabs' room (C841)
        let search_focus = self.search.read(cx).focus_handle(cx).tab_index(tab::SEARCH).tab_stop(true);
        let searching = search_focus.is_focused(window);
        let fold = self.search_room > 0.0 && self.search_room < SEARCH_MIN_W;
        let opened = fold && searching;
        let folded_search = fold && !searching;

        // ---- left: the tabs and their «+»
        let shown = self.shown_tabs();
        let mut tabs = TopTabs::new("view", tab::TABS, self.view.value())
            .seg_pad(layout.seg_pad)
            .plus(!layout.tiny)
            .menu_open(self.tabs_menu)
            .busy(self.ring().is_some())
            .on_change({
                let this = cx.entity();
                move |v, w, cx| {
                    if let Some(v) = View::parse(v) {
                        this.update(cx, |m, cx| m.set_view(v, w, cx));
                    }
                }
            })
            .on_plus({
                let this = cx.entity();
                move |_, cx| this.update(cx, |m, cx| {
                    m.tabs_menu = !m.tabs_menu;
                    cx.notify();
                })
            })
            .on_toggle_tab({
                let this = cx.entity();
                move |v, _, cx| this.update(cx, |m, cx| m.toggle_tab(v, cx))
            })
            .on_dismiss({
                let this = cx.entity();
                move |_, cx| this.update(cx, |m, cx| {
                    m.tabs_menu = false;
                    cx.notify();
                })
            });
        for v in &shown {
            tabs = tabs.tab(v.value(), super::t(v.text()));
        }
        for v in [View::Downloads, View::Convert] {
            tabs = tabs.optional(v.value(), super::t(v.text()), self.extra_tabs.contains(&v.value()));
        }
        // the margin sits inside the left track (`.tb-left { margin-left }` in a 1fr column): the
        // two sides share the room equally, so the centre stays centred
        let left = div()
            .flex()
            .items_center()
            .when(!layout.narrow, |d| d.flex_1().flex_basis(px(0.)))
            .when(layout.narrow, |d| d.flex_none())
            .when(opened, |d| d.hidden())
            .child(div().flex().items_center().when(!layout.narrow, |d| d.ml(px(self.side_w() + GAP))).child(div().occlude().child(tabs)));

        // ---- centre: the search, the ring, «Descargar»
        // B13 final (C813): «Buscar en Música» doesn't fit the box at 720 and was cut mid-letter;
        // a narrow window says «Buscar»
        // C1038 (the user's 2026-12-09 request): waiting (no focus, nothing typed) the box is as
        // wide as what it says; focused or with a search it grows into the centre's room (up to
        // CENTER_MAX less «Descargar»). Its holder is the long placeholder's width, so the room the
        // probe measures says exactly when the long one doesn't fit («Buscar», C813) or even that
        // doesn't (the magnifier, C841).
        let long_w = Self::search_natural_w(&self.search_placeholder_for(false), layout, window);
        self.search_long_w = long_w;
        let short = self.search_room > 0.0 && self.search_room + 0.5 < long_w;
        if short != self.search_short {
            self.search_short = short;
            let p = self.search_placeholder();
            self.search.update(cx, |s, cx| s.set_placeholder(p, window, cx));
        }
        let idle = !searching && self.typed.is_empty() && !folded_search;
        let natural = Self::search_natural_w(&self.search_placeholder(), layout, window).min(long_w);
        let holder_w = long_w;
        // what the smoke compares the box with (C1038)
        #[cfg(feature = "probe")]
        crate::probe::publish("search", serde_json::json!({ "natural": natural, "long": long_w, "idle": idle, "short": self.search_short, "room": self.search_room }));
        let search = pill("top-search")
            .when(!folded_search && !idle, |d| d.flex_1())
            .when(idle, |d| d.flex_grow_0().flex_shrink_1().flex_basis(px(natural)))
            .when(folded_search, |d| {
                // folded (C841): a round magnifier; the box stays in the tree, 0 px wide, so the
                // focus has somewhere to go and the click opens it
                d.flex_none()
                    .w(px(TB_H))
                    .occlude()
                    .cursor_pointer()
                    .tooltip(hint(crate::main_window::t("Buscar")))
                    .on_click(cx.listener(|this, _, window, cx| this.focus_search(window, cx)))
            })
            .min_w(px(TB_H))
            .overflow_hidden()
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_1()
                    .min_w(px(0.))
                    .items_center()
                    .when(folded_search, |d| d.justify_center())
                    .when(!folded_search, |d| {
                        d.gap(px(if layout.tiny { tokens::SP_6 } else { tokens::SP_8 })).px(px(if layout.tiny { tokens::SP_12 } else { tokens::SP_16 }))
                    })
                    // folded with something typed: the magnifier at full ink says a search is on
                    .child(div().flex_none().opacity(if folded_search && !self.typed.is_empty() { 1.0 } else { 0.7 }).child(icon(icons::SEARCH, REM, tokens::GM_INK)))
                    .child(
                        div().when(!folded_search, |d| d.flex_1()).when(folded_search, |d| d.absolute().w(px(0.)).overflow_hidden()).min_w(px(0.)).text_size(px(tokens::FS_14)).child(
                            Input::new(&self.search).id("lib-q-edit").appearance(false).tab_index(tab::SEARCH).w_full().px(px(0.)).on_paste({
                                // pasting a link offers to download it (`#lib-q` paste)
                                let this = cx.entity().downgrade();
                                move |item, _, cx| {
                                    let Some(text) = item.text() else { return false };
                                    if !super::is_link(&text) {
                                        return false;
                                    }
                                    let _ = this.update(cx, |m, cx| {
                                        m.open_pending(Pending::Hub { section: "link".into(), text: Some(text.trim().to_string().into()) }, cx)
                                    });
                                    true
                                }
                            }),
                        ),
                    )
                    .when(searching && !self.typed.is_empty(), |d| {
                        let me = cx.entity();
                        d.child(
                            div()
                                .id("lib-q-clear")
                                .flex_none()
                                .flex()
                                .items_center()
                                .justify_center()
                                .size(px(tokens::HIT_MIN))
                                .rounded(px(tokens::R_PILL))
                                .cursor_pointer()
                                .hover(|s| s.bg(color(tokens::GM_CHIP_FILL_HOVER)))
                                // Chromium's search ✕ is ~14 px and reads bold; at 12 the thin one
                                // looked greyed out next to it (B13 final, C773)
                                .child(icon(icons::DL_X, 14.0, tokens::GM_INK))
                                // the mouse-down keeps the focus in the field; the click empties it
                                .on_mouse_down(gpui::MouseButton::Left, |_, window, cx| {
                                    cx.stop_propagation();
                                    window.prevent_default();
                                })
                                .on_click(move |_, window, cx| {
                                    cx.stop_propagation();
                                    me.update(cx, |m, cx| {
                                        m.search.update(cx, |s, cx| s.set_value("", window, cx));
                                        m.search_changed(window, cx);
                                    });
                                })
                                .child(registry::overlay(Meta::new("lib-q-clear", Role::Button).label(crate::main_window::t("Borrar la búsqueda")))),
                        )
                    })
                    .when(layout.kbd && !folded_search, |d| {
                        d.child(
                            div()
                                .relative()
                                .flex_none()
                                .px(px(tokens::SP_8))
                                .py(px(tokens::SP_2))
                                .rounded(px(tokens::R_12))
                                .text_size(px(tokens::FS_11))
                                .text_color(color(tokens::GM_INK_MUTED))
                                .child(kit::droplet(tokens::R_12, None))
                                .child("Ctrl K"),
                        )
                    }),
            )
            .child(registry::overlay(Meta::new("lib-q", Role::Input).tab(tab::SEARCH, &search_focus).label(crate::main_window::t("Buscar en la biblioteca"))));
        let mut center = div()
            .flex()
            .items_center()
            // a box narrower than the room (C1038) keeps the group centred
            .justify_center()
            .gap(px(tokens::SP_8))
            .min_w(px(0.))
            .when(!layout.narrow, |d| d.flex_shrink(1.).flex_basis(px(CENTER_MAX)).max_w(px(CENTER_MAX)))
            .when(layout.narrow, |d| d.flex_1())
            // the ring on the pill's holder: the pill clips what it holds (B13: only its round
            // ends showed)
            .child(
                div()
                    .when(!folded_search, |d| d.occlude())
                    .relative()
                    .flex()
                    .when(!idle, |d| d.flex_1())
                    .when(idle, |d| d.flex_grow_0().flex_shrink_1().flex_basis(px(holder_w)).justify_center())
                    .min_w(px(TB_H))
                    .child(search)
                    .when(searching && !folded_search, |d| d.child(kit::focus_ring_el(tokens::R_PILL)))
                    // the room the search has (C841), measured while the tabs show
                    .when(!opened, |d| d.child(self.search_room_probe(cx))),
            );
        if let Some(dl) = self.ring() {
            center = center.child(
                div().occlude().flex_none().child(
                    ProgressRing::new("tb-progress", tab::RING, dl.done, dl.left)
                        .paused(dl.paused.clone())
                        .on_click({
                            let this = cx.entity();
                            move |w, cx| this.update(cx, |m, cx| m.set_view(View::Downloads, w, cx))
                        }),
                ),
            );
        }
        let dl_focus = focus_handle(&"btn-download".into(), tab::DOWNLOAD, window, cx);
        let dl_button = div()
            .id("btn-download")
            .accessibility_id("btn-download")
            .role(gpui::Role::Button)
            .aria_label(crate::main_window::t("Descargar"))
            .relative()
            .flex()
            .items_center()
            .justify_center()
            .gap(px(tokens::SP_8))
            .h_full()
            .min_w(px(TB_H))
            .when(layout.dl_text, |d| d.px(px(tokens::SP_16)))
            .rounded(px(tokens::R_PILL))
            .cursor_pointer()
            .track_focus(&dl_focus)
            .text_size(px(tokens::FS_14))
            .font(ui_font_weight(gpui::FontWeight::SEMIBOLD))
            .hover(|s| s.bg(color(tokens::C_FILL_2)))
            // a ring, not a GPUI shadow: the shadow filled the see-through button white (C862)
            .when(kit::focus_visible(&dl_focus, window), |d| d.child(kit::focus_ring_el(tokens::R_PILL)))
            .tooltip(hint(crate::main_window::t("Descargar (Ctrl D)")))
            .on_click(cx.listener(|this, _, _, cx| this.open_download(cx)))
            .child(icon(icons::DOWNLOAD, REM, tokens::GM_INK))
            .when(layout.dl_text, |d| d.child(crate::main_window::t("Descargar")))
            .child(registry::overlay(Meta::new("btn-download", Role::Button).tab(tab::DOWNLOAD, &dl_focus).label(crate::main_window::t("Descargar"))));
        center = center.child(div().occlude().flex_none().child(pill("top-dl").flex_none().child(dl_button)));

        // ---- right: ⚙, the update, the window's buttons
        let set_focus = focus_handle(&"btn-settings".into(), tab::SETTINGS, window, cx);
        let settings = chip_hover(round_button("btn-settings", TB_H))
            .aria_label(crate::main_window::t("Configuración"))
            .track_focus(&set_focus)
            .tooltip(hint(crate::main_window::t("Configuración")))
            .on_click(cx.listener(|this, _, _, cx| this.open_pending(Pending::Settings, cx)))
            .child(icon(icons::SETTINGS, 17.5, tokens::GM_INK))
            .child(registry::overlay(Meta::new("btn-settings", Role::Button).tab(tab::SETTINGS, &set_focus).label(crate::main_window::t("Configuración"))));
        let mut right = div()
            .flex()
            .items_center()
            .justify_end()
            .gap(px(tokens::SP_6))
            .when(!layout.narrow, |d| d.flex_1().flex_basis(px(0.)))
            .when(layout.narrow, |d| d.flex_none())
            .child(div().occlude().child(settings));
        // the updater's (β part 2: `update` info from the app) when there's one ready
        let offer = crate::system::info("update", cx).filter(|u| matches!(u.get("state").and_then(|s| s.as_str()), Some("ready" | "installer_only"))).and_then(|u| u.get("version").and_then(|v| v.as_str()).map(|v| SharedString::from(v.to_string())));
        if let Some(v) = self.status.update().or(offer) {
            let up_focus = focus_handle(&"btn-update".into(), tab::UPDATE, window, cx);
            let text: SharedString = bakin_core::i18n::tr_vars("Actualizar a {version}", &[("version", &v)]).into();
            let up = div()
                .id("btn-update")
                .relative()
                .flex()
                .items_center()
                .min_h(px(2.1 * REM))
                .px(px(tokens::SP_16))
                .rounded(px(tokens::R_PILL))
                .bg(color(tokens::C_INK_STRONG))
                .text_color(color(tokens::GM_INK_INVERSE))
                .text_size(px(tokens::FS_14))
                .font(ui_font_weight(gpui::FontWeight::SEMIBOLD))
                .whitespace_nowrap()
                .cursor_pointer()
                .track_focus(&up_focus)
                .accessibility_id("btn-update")
                .role(gpui::Role::Button)
                .aria_label(text.clone())
                .focus_visible(|s| s.shadow(focus_ring()))
                .on_click({
                    let v = v.clone();
                    cx.listener(move |this, _, _, cx| this.open_pending(Pending::Update(v.clone()), cx))
                })
                .child(text.clone())
                .child(registry::overlay(Meta::new("btn-update", Role::Button).tab(tab::UPDATE, &up_focus).label(text)));
            right = right.child(div().occlude().child(pill("update-pill").p(px(tokens::SP_4)).child(up)));
        }
        right = right.child(chrome::controls(window.is_maximized(), layout.tiny));

        let toolbar = div().flex().flex_row().items_center().gap(px(gap)).h(px(super::TOP_H)).min_w(px(0.)).child(left).child(center).child(right);

        let row = div().id("top-row").relative().flex().flex_none().h(px(super::TOP_H)).w_full().child(chrome::drag_layer());
        let _ = RIM;
        if layout.narrow {
            // `.app { grid-template-columns: auto minmax(0, 1fr) }`: ☰, then the bar
            row.gap(px(GAP)).child(brand).child(toolbar.flex_1()).into_any_element()
        } else {
            // the bar spans the row (the search centred in the window); the brand over column 1
            row.child(toolbar.flex_1()).child(div().absolute().top_0().left_0().w(px(self.side_w())).child(brand)).into_any_element()
        }
    }
}
