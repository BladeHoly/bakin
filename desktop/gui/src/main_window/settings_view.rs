//! Configuración, drawn (PLAN-1.0 α7 P7–P9; `#settings-dialog`): the sections on the left (a
//! column of icon rows like the sidebar's, `.scopes.settings-nav`; a row of chips over the
//! content only in a window too narrow for the column), the section's settings on the right,
//! scrolling inside a body of fixed height (`.settings { height: min(46rem, …) }`, C111). No
//! «Cerrar» button: like the web, Esc or a click outside closes it. State and actions:
//! `settings.rs`.

use std::path::PathBuf;

use gpui::{div, prelude::*, px, AnyElement, Context, Focusable, FontWeight, IntoElement, SharedString, Window};
use gpui_kit::component::input::InputState;
use serde_json::{json, Value};

use super::settings::{ PREF_CLIPBOARD, PREF_MINI_DIM, PREF_NOTIFY, SECTIONS};
use super::{prefs, t, Layout, MainWindow};
use crate::bakin::eq::Equalizer;
use crate::bakin::hotkey::{HotkeyRecorder, Recorded};
use crate::bakin::{chip_hover, icon, icons, round_button};

use crate::components::{focus_handle, kit, Button, Check, CheckState, Chip, Dialog, InputGroup, Label, Note, PasswordField, Quantity, ScrollArea, Segmented, Select, Slider, TextField, Tone, ToggleRow, RIM};
use crate::look::{self, Glass, Level, Look, Preset, WindowFill};
use crate::registry::{self, Meta, Role};
use crate::{color, tokens};

/// The dialog's width (the web's `#settings-dialog { --gm-dialog-width: 50rem }`).
pub const WIDTH: f32 = 800.0;
/// Under this window width the sections are a row of chips over the content. The web keeps its
/// column at every width (B13: at 720 too); under 600 px the settings beside it would be too
/// narrow to read.
pub const NARROW: f32 = 600.0;
/// `.settings { grid-template-columns: 11rem … }`.
const NAV_W: f32 = 176.0;

/// The sections' icons (`#settings-nav` in index.html), in [`SECTIONS`]' order.
const NAV_ICONS: [&str; 9] = [
    r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="3"/><path d="M12 2v3M12 19v3M4.2 4.2l2.1 2.1M17.7 17.7l2.1 2.1M2 12h3M19 12h3M4.2 19.8l2.1-2.1M17.7 6.3l2.1-2.1"/></svg>"##,
    r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="9"/><path d="M12 3a9 9 0 0 0 0 18z" fill="#000"/></svg>"##,
    r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect x="2" y="4" width="13" height="9" rx="2"/><rect x="17" y="3" width="5" height="11" rx="1.5"/><path d="M6 17h5M8.5 13v4M19.5 14v3"/></svg>"##,
    r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M9 18V5l12-2v13"/><circle cx="6" cy="18" r="3"/><circle cx="18" cy="16" r="3"/></svg>"##,
    r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect x="2" y="6" width="20" height="12" rx="2"/><path d="M6 10h.01M10 10h.01M14 10h.01M18 10h.01M7 14h10"/></svg>"##,
    r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 3v12M7 10l5 5 5-5M5 21h14"/></svg>"##,
    r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="8" cy="15" r="4"/><path d="m11 12 9-9M17 6l3 3M14 9l2 2"/></svg>"##,
    r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M3 11l9-7 9 7"/><path d="M5 10v10h14V10"/><path d="M9.5 15.5a3.5 3.5 0 0 1 5 0M11.2 17.6a1 1 0 0 1 1.6 0"/></svg>"##,
    r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M3 20h18M7 16V9M12 16V4M17 16v-5"/></svg>"##,
];

/// `.settings-body h3`: 12 px, semibold, in capitals, muted, 8 px over it (GPUI has no
/// letter-spacing: the web's 0.08em is left out).
pub(super) fn h3(id: impl Into<SharedString>, text: impl Into<SharedString>) -> AnyElement {
    heading(id, text, true)
}

/// The same as a section's first child (`h3:first-child { margin-top: 0 }`).
pub(super) fn h3_top(id: impl Into<SharedString>, text: impl Into<SharedString>) -> AnyElement {
    heading(id, text, false)
}

fn heading(id: impl Into<SharedString>, text: impl Into<SharedString>, gap: bool) -> AnyElement {
    let text: SharedString = text.into();
    div()
        .when(gap, |d| d.pt(px(tokens::SP_8)))
        .child(Label::new(id, text.to_uppercase()).size(tokens::FS_12).weight(FontWeight::SEMIBOLD).muted())
        .into_any_element()
}

/// A section's `p.lead` (Fondos de pantalla, En tu casa, Consumo): the page's 16 px, muted.
pub(super) fn lead(id: impl Into<SharedString>, text: impl Into<SharedString>) -> AnyElement {
    div()
        .relative()
        .min_w(px(0.))
        .text_size(px(tokens::FS_16))
        .line_height(px(22.))
        .text_color(color(tokens::GM_INK_MUTED))
        .child(text.into())
        .child(registry::overlay(Meta::new(id, Role::Label)))
        .into_any_element()
}

/// `.row` with a `.gm-label` (14 px semibold, its `<span>` a muted 12 px line under it) and the
/// control at the right.
pub(super) fn label_row(id: &str, title: SharedString, sub: Option<SharedString>, control: impl IntoElement) -> AnyElement {
    let mut label = div().flex().flex_col().flex_none().child(Label::new(format!("{id}-label"), title).size(tokens::FS_14).weight(FontWeight::SEMIBOLD));
    if let Some(s) = sub {
        label = label.child(Label::new(format!("{id}-sub"), s).size(tokens::FS_12).muted());
    }
    div().flex().items_center().justify_between().gap(px(tokens::SP_12)).min_w(px(0.)).child(label).child(control).into_any_element()
}

/// `.chips.compact`: a row of small actions.
pub(super) fn compact_row() -> gpui::Div {
    div().flex().flex_wrap().items_center().gap(px(tokens::SP_4)).min_w(px(0.))
}

/// `.chips.group`: one choice among a few as one pill track, the chips side by side and equally
/// wide; the chosen one `aria-pressed` (the «on» fill and the rim). Ids `<id>-<value>`.
fn chip_group<'a>(id: &'a str, tab: isize, label: SharedString, current: &str, options: &[(&'a str, &'a str)], f: impl Fn(&'static str, &mut MainWindow, &mut Context<MainWindow>) + 'static + Clone, window: &mut Window, cx: &mut Context<MainWindow>) -> AnyElement
where
    'a: 'static,
{
    let mut track = div()
        .id(SharedString::from(id.to_string()))
        .role(gpui::Role::Group)
        .aria_label(label)
        .relative()
        .flex()
        .w_full()
        .gap(px(tokens::SP_2))
        .p(px(tokens::SP_2))
        .rounded(px(tokens::R_PILL))
        .bg(color(tokens::C_FILL_2))
        .border_1()
        .border_color(color(0xffffff0d));
    for (i, (v, name)) in options.iter().enumerate() {
        let me = cx.entity();
        let f = f.clone();
        let v: &'static str = v;
        let cid: SharedString = format!("{id}-{v}").into();
        let t_idx = tab + i as isize;
        let focus = focus_handle(&cid, t_idx, window, cx);
        let on = current == v;
        let text = t(name);
        track = track.child(
            div()
                .id(cid.clone())
                .accessibility_id(cid.clone())
                .role(gpui::Role::Button)
                .aria_label(text.clone())
                .aria_toggled(if on { gpui::Toggled::True } else { gpui::Toggled::False })
                .track_focus(&focus)
                .relative()
                .flex()
                .flex_basis(px(0.))
                .flex_grow(1.0)
                .min_w(px(0.))
                .items_center()
                .justify_center()
                .min_h(px(32.))
                .px(px(tokens::SP_6))
                .rounded(px(tokens::R_PILL))
                .bg(color(if on { tokens::GM_CHIP_FILL_ON } else { tokens::GM_CHIP_FILL }))
                .text_size(px(tokens::FS_13))
                .line_height(px(17.))
                .whitespace_nowrap()
                .overflow_hidden()
                .text_ellipsis()
                .text_color(color(tokens::GM_INK))
                .cursor_pointer()
                .when(on, |d| d.child(kit::droplet(tokens::R_PILL, None)))
                .when(!on, |d| d.hover(|s| s.bg(color(tokens::GM_CHIP_FILL_HOVER))))
                .when(kit::focus_visible(&focus, window), |d| d.child(kit::focus_ring_el(tokens::R_PILL)))
                .on_click(move |_, _, cx| me.update(cx, |m, cx| f(v, m, cx)))
                .child(text.clone())
                .child(registry::overlay(Meta::new(cid, Role::Chip).tab(t_idx, &focus).label(text))),
        );
    }
    track.into_any_element()
}

/// A paragraph that wraps (a [`Label`] is one line with an ellipsis), with its id in the registry.
pub(super) fn para(id: impl Into<SharedString>, text: impl Into<SharedString>, muted: bool, size: f32) -> AnyElement {
    let text: SharedString = text.into();
    div()
        .relative()
        .min_w(px(0.))
        .text_size(px(size))
        .line_height(px((size * 1.4).round()))
        .text_color(color(if muted { tokens::GM_INK_MUTED } else { tokens::GM_INK }))
        .child(text.clone())
        // its words for the probe and screen readers (wrapped, so never a «clipped» one-liner)
        .child(registry::overlay(Meta::new(id, Role::Label).label(text)))
        .into_any_element()
}

pub(super) fn hint(id: impl Into<SharedString>, text: impl Into<SharedString>) -> AnyElement {
    para(id, text, true, tokens::FS_12)
}

pub(super) fn row() -> gpui::Div {
    div().flex().flex_wrap().items_center().gap(px(tokens::SP_8)).min_w(px(0.))
}

/// A preset's format, as the web's `formatLabel`: «Video ≤1080p», «audio original», «OPUS».
pub(super) fn format_label(p: &Value) -> String {
    if p.get("mode").and_then(Value::as_str) == Some("video") {
        match p.get("video_max_height").and_then(Value::as_i64).unwrap_or(0) {
            0 => t("Video").to_string(),
            h => format!("{} ≤{h}p", t("Video")),
        }
    } else {
        match p.get("audio_format").and_then(Value::as_str).unwrap_or("") {
            "best" => t("audio original").to_string(),
            f => f.to_uppercase(),
        }
    }
}

/// What «Descargas › Música y video» says about the presets' cookies (`renderCookiesHealth`).
pub(super) struct CookiesHealth {
    /// The presets on a browser Windows locks: (the line, who uses them, whether Bakin has cookies
    /// saved that work, so the button can use them).
    pub locked: Option<(String, String, bool)>,
    /// (amber, text) for every other source.
    pub lines: Vec<(bool, String)>,
}

const LOCKED: [&str; 7] = ["brave", "chrome", "chromium", "edge", "opera", "vivaldi", "whale"];

pub(super) fn cookies_health(status: Option<&Value>, saved: bool) -> Option<CookiesHealth> {
    let list = status?.get("cookies")?.as_array()?;
    let s = |c: &Value, k: &str| c.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    let b = |c: &Value, k: &str| c.get(k).and_then(Value::as_bool).unwrap_or(false);
    let who = |c: &Value| c.get("presets").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).collect::<Vec<_>>().join(", ");
    let name = |f: &str| f.rsplit(['\\', '/']).next().unwrap_or(f).to_string();
    let until = |c: &Value| -> String {
        let Some(secs) = c.get("expires").and_then(Value::as_i64).filter(|x| *x > 0) else { return String::new() };
        let fmt = if bakin_core::i18n::lang() == bakin_core::i18n::Lang::Es { "%-d/%-m/%Y" } else { "%-m/%-d/%Y" };
        chrono::DateTime::from_timestamp(secs, 0).map(|d| bakin_core::i18n::tr_vars(", válidas hasta el {x}", &[("x", &d.with_timezone(&chrono::Local).format(fmt))])).unwrap_or_default()
    };
    let is_locked = |c: &Value| LOCKED.contains(&s(c, "browser").as_str());
    let mut lines = Vec::new();
    for c in list.iter().filter(|c| !is_locked(c)) {
        let w = who(c);
        let file = s(c, "file");
        let browser = s(c, "browser");
        lines.push(if !browser.is_empty() {
            (false, bakin_core::i18n::tr_vars("Cookies de {browser}.", &[("browser", &browser)]))
        } else if b(c, "vault") {
            if !b(c, "exists") {
                (true, bakin_core::i18n::tr_vars("{who}: no hay cookies guardadas en Bakin. Impórtalas en Configuración › Cuentas.", &[("who", &w)]))
            } else if b(c, "bad") || b(c, "expired") {
                (true, t("Las cookies guardadas en Bakin dejaron de servir: exporta un cookies.txt nuevo e impórtalo en Configuración › Cuentas.").to_string())
            } else {
                (false, bakin_core::i18n::tr_vars("Cookies de YouTube: guardadas en Bakin, cifradas{until}.", &[("until", &until(c))]))
            }
        } else if !b(c, "exists") {
            (true, bakin_core::i18n::tr_vars("No se encuentra {file}. Exporta un cookies.txt nuevo o cambia el archivo en el preset.", &[("file", &file)]))
        } else if b(c, "bad") {
            (true, bakin_core::i18n::tr_vars("Las cookies de {file} dejaron de servir (YouTube las renovó). Exporta un cookies.txt nuevo desde una ventana privada y reemplaza el archivo: Bakin lo nota solo.", &[("file", &name(&file))]))
        } else if !b(c, "youtube_session") {
            (true, bakin_core::i18n::tr_vars("{file} no tiene una sesión de YouTube: expórtalo con la sesión iniciada en music.youtube.com.", &[("file", &name(&file))]))
        } else if b(c, "expired") {
            (true, bakin_core::i18n::tr_vars("Las cookies de {file} vencieron: exporta un cookies.txt nuevo.", &[("file", &name(&file))]))
        } else {
            (false, bakin_core::i18n::tr_vars("Cookies de YouTube: {file}{until}.", &[("file", &name(&file)), ("until", &until(c))]))
        });
    }
    let locked: Vec<&Value> = list.iter().filter(|c| is_locked(c)).collect();
    let locked = (!locked.is_empty()).then(|| {
        let who: Vec<String> = locked.iter().flat_map(|c| c.get("presets").and_then(Value::as_array).cloned().unwrap_or_default()).filter_map(|p| p.as_str().map(str::to_string)).collect();
        let mut browsers: Vec<String> = Vec::new();
        for c in &locked {
            let br = s(c, "browser");
            let mut ch = br.chars();
            let cap = ch.next().map(|f| f.to_uppercase().collect::<String>() + ch.as_str()).unwrap_or_default();
            if !browsers.contains(&cap) {
                browsers.push(cap);
            }
        }
        let text = bakin_core::i18n::tn("Un preset usa cookies de {x}, que Windows no deja leer.", "{n} presets usan cookies de {x}, que Windows no deja leer.", who.len() as i64, &[("x", &browsers.join(", "))]);
        (text, who.join(", "), saved)
    });
    (locked.is_some() || !lines.is_empty()).then_some(CookiesHealth { locked, lines })
}

/// `.keylist kbd`: a key in Atajos' lists (the rim, `--c-fill-1`, radius 8, the interface's 12 px).
fn key_cap(id: String, text: SharedString) -> AnyElement {
    div()
        .relative()
        .flex()
        .flex_none()
        .justify_center()
        .min_w(px(1.6 * 16.0))
        .px(px(tokens::SP_8))
        .py(px(tokens::SP_2))
        .rounded(px(tokens::R_8))
        .bg(color(tokens::C_FILL_1))
        .border_1()
        .border_color(color(RIM))
        .text_size(px(tokens::FS_12))
        .line_height(px(16.))
        .whitespace_nowrap()
        .child(text.clone())
        .child(registry::overlay(Meta::new(id, Role::Region).label(text)))
        .into_any_element()
}

/// One section in the column (`.scope`: a 22 px icon column, 13 px text, radius 12; the current
/// one on `--c-fill-3` with its icon in ink), and the warning dot by «Descargas» when a tool is
/// missing (`.settings-nav .gm-badge`).
fn nav_row(key: &'static str, name: SharedString, svg: &'static str, current: bool, dot: bool, tab: isize, window: &mut Window, cx: &mut Context<MainWindow>) -> AnyElement {
    let id: SharedString = format!("set-nav-{key}").into();
    let focus = focus_handle(&id, tab, window, cx);
    let me = cx.entity();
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
        .text_size(px(tokens::FS_13))
        .line_height(px(17.))
        .text_color(color(tokens::GM_INK))
        .cursor_pointer()
        .when(current, |d| d.bg(color(tokens::C_FILL_3)))
        .when(!current, |d| d.hover(|s| s.bg(color(tokens::C_FILL_2))))
        // the ring inside the row, not a GPUI shadow: under this see-through row the shadow
        // filled it white and hid the white text (B13 final d, QA C862)
        .when(kit::focus_visible(&focus, window), |d| d.child(kit::focus_ring_inset(tokens::R_12)))
        .on_click(move |_, _, cx| me.update(cx, |m, cx| m.settings_section(key, cx)))
        .child(div().flex().flex_none().w(px(22.)).items_center().justify_center().child(icon(svg, 18.0, if current { tokens::GM_INK } else { tokens::GM_INK_MUTED })))
        .child(div().flex_1().min_w(px(0.)).overflow_hidden().whitespace_nowrap().text_ellipsis().child(name.clone()))
        .when(dot, |d| d.child(div().flex_none().size(px(8.)).mr(px(tokens::SP_4)).rounded(px(tokens::R_PILL)).bg(color(tokens::C_WARN))))
        .child(registry::overlay(Meta::new(id, Role::Chip).tab(tab, &focus).label(name)))
        .into_any_element()
}

/// One preset in Apariencia (QA C983): a small live preview drawn from the preset's own values
/// (what's behind the window, Bakin's background at its strength, a glass card with its tint, rim,
/// rim light and lift) and its name under it; the chosen one is ringed. Id `look-preset-<key>`.
fn preset_tile(p: Preset, l: Look, on: bool, tab: isize, window: &mut Window, cx: &mut Context<MainWindow>, pick: impl Fn(&mut Window, &mut gpui::App) + 'static) -> AnyElement {
    use gpui::{linear_color_stop, linear_gradient, pattern_slash};
    let id: SharedString = format!("look-preset-{}", p.key()).into();
    let focus = focus_handle(&id, tab, window, cx);
    let name = t(p.name());
    let (w, h) = (112.0, 64.0);
    let fill = l.fill_alpha();
    let alpha = |rgba: u32, a: f32| (rgba & 0xffffff00) | ((((rgba & 0xff) as f32) * a).round() as u32);
    let mut preview = div().relative().w(px(w)).h(px(h)).rounded(px(tokens::R_12)).overflow_hidden().bg(color(0x000000ff));
    // what's behind the window: a desktop, sharp (transparent) or smooth (blurred)
    if l.see_through() {
        preview = preview.child(div().absolute().inset_0().bg(linear_gradient(120., linear_color_stop(color(0xf2b13cff), 0.), linear_color_stop(color(0x2f78e6ff), 1.))));
        if l.window == WindowFill::Transparent {
            preview = preview.child(div().absolute().inset_0().bg(pattern_slash(color(0xe8364a99), 4., 10.)));
        }
    }
    // Bakin's own background at its strength: the base and, with the lights, two of them
    preview = preview.child(div().absolute().inset_0().bg(color(alpha(l.base(), fill))));
    if l.ground == look::Ground::Lights {
        let k = if l.vivid { 0.55 } else { 0.34 } * fill;
        preview = preview.child(div().absolute().inset_0().bg(linear_gradient(150., linear_color_stop(color(alpha(0x7c5cffff, k)), 0.), linear_color_stop(color(alpha(0x28beaaff, k)), 1.))));
    }
    // a card of its glass
    let solid = l.glass == Glass::Solid;
    let lift = match l.thickness {
        Level::Low => 4.0,
        Level::Mid => 8.0,
        Level::High => 14.0,
    };
    let card = div()
        .absolute()
        .left(px(14.))
        .top(px(12.))
        .w(px(62.))
        .h(px(38.))
        .rounded(px(tokens::R_8))
        .bg(color(l.tint()))
        .border_1()
        .border_color(color(RIM))
        .shadow(vec![gpui::BoxShadow { color: color(0x0000004d), offset: gpui::point(px(0.), px(lift / 3.)), blur_radius: px(lift), spread_radius: px(0.), inset: false }])
        // the refraction tier's rim light, brightest along the top
        .when(l.refraction(), |d| d.child(div().absolute().top(px(1.)).left(px(6.)).right(px(6.)).h(px(1.)).bg(color(0xffffff59))))
        .when(!solid, |d| d.child(div().absolute().left(px(8.)).top(px(10.)).w(px(30.)).h(px(4.)).rounded(px(2.)).bg(color(0xffffffb3))).child(div().absolute().left(px(8.)).top(px(20.)).w(px(42.)).h(px(3.)).rounded(px(2.)).bg(color(0xffffff59))))
        .when(solid, |d| d.child(div().absolute().left(px(8.)).top(px(10.)).w(px(30.)).h(px(4.)).rounded(px(2.)).bg(color(0xffffffb3))));
    preview = preview.child(card);
    div()
        .id(id.clone())
        .accessibility_id(id.clone())
        .role(gpui::Role::RadioButton)
        .aria_label(name.clone())
        .aria_selected(on)
        .track_focus(&focus)
        .relative()
        .flex()
        .flex_col()
        .gap(px(tokens::SP_6))
        .p(px(tokens::SP_4))
        .rounded(px(tokens::R_16))
        .cursor_pointer()
        .when(on, |d| d.bg(color(tokens::C_FILL_3)))
        .when(!on, |d| d.hover(|s| s.bg(color(tokens::C_FILL_2))))
        .when(kit::focus_visible(&focus, window), |d| d.child(kit::focus_ring_inset(tokens::R_16)))
        .on_click(move |_, window, cx| pick(window, cx))
        .child(preview.when(on, |d| d.border_2().border_color(color(tokens::GM_INK))))
        .child(
            div()
                .w(px(w))
                .text_size(px(tokens::FS_12))
                .line_height(px(16.))
                .text_color(color(if on { tokens::GM_INK } else { tokens::GM_INK_MUTED }))
                .whitespace_nowrap()
                .overflow_hidden()
                .text_ellipsis()
                .child(name.clone()),
        )
        .child(registry::overlay(Meta::new(id, Role::Segment).tab(tab, &focus).label(name)))
        .into_any_element()
}

impl MainWindow {
    pub(super) fn render_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let s = self.settings.as_mut()?;
        // an Esc that cancelled a recording was the last event's (see on_cancel below)
        s.rec_cancelled = false;
        // the text fields live as long as the dialog
        if s.out_dir.is_none() {
            let dir = s.get("out_dir").as_str().unwrap_or_default().to_string();
            s.out_dir = Some(cx.new(|cx| {
                let mut st = InputState::new(window, cx);
                st.set_value(dir, window, cx);
                st
            }));
            let user = s.get("wallhaven_user").as_str().unwrap_or_default().to_string();
            s.wh_user = Some(cx.new(|cx| {
                let mut st = InputState::new(window, cx).placeholder(t("Tu usuario"));
                st.set_value(user, window, cx);
                st
            }));
            s.wh_key = Some(cx.new(|cx| InputState::new(window, cx).placeholder(t("Clave de API"))));
        }
        // an unfocused folder field follows the setting (a folder picked, a move undone)
        if let Some(i) = s.out_dir.clone() {
            let want = s.get("out_dir").as_str().unwrap_or_default().to_string();
            let focused = i.read(cx).focus_handle(cx).is_focused(window);
            if !focused && i.read(cx).value() != want {
                i.update(cx, |st, cx| st.set_value(want, window, cx));
            }
        }
        let section = s.section;
        let note = s.note.clone();
        let vw = f32::from(window.viewport_size().width);
        let vh = f32::from(window.viewport_size().height);
        let narrow = vw < NARROW;

        // the sections; a dot by «Descargas» while a tool is missing (`renderToolsBadge`)
        let tools_missing = s.media.as_ref().and_then(|m| m.get("tools")).and_then(Value::as_object).is_some_and(|t| t.values().any(|x| x.get("installed").and_then(Value::as_bool) == Some(false)));
        let mut nav = if narrow { row() } else { div().flex().flex_col().gap(px(tokens::SP_2)).w(px(NAV_W)).flex_none() };
        for (i, (key, name)) in SECTIONS.iter().enumerate() {
            let me = cx.entity();
            let key: &'static str = key;
            nav = if narrow {
                nav.child(
                    Chip::new(format!("set-nav-{key}"), 300 + i as isize, t(name))
                        .selected(section == key)
                        .compact(true)
                        .on_click(move |_, _, cx| me.update(cx, |m, cx| m.settings_section(key, cx))),
                )
            } else {
                nav.child(nav_row(key, t(name), NAV_ICONS[i], section == key, key == "downloads" && tools_missing, 300 + i as isize, window, cx))
            };
        }
        let body = match section {
            "appearance" => self.set_appearance(window, cx),
            "wallpapers" => self.set_wallpapers(window, cx),
            "music" => self.set_music(window, cx),
            "keys" => self.set_keys(cx),
            "downloads" => self.set_dl_section(window, cx),
            "accounts" => self.set_accounts(window, cx),
            "home" => self.set_home(cx),
            "usage" => self.set_usage(cx),
            _ => {
                // the version next to the brand is gone in a narrow window and with the sidebar
                // folded: then Novedades and the version are here (B13)
                let brand_hidden = Layout::for_width(vw).narrow || (self.side_collapsed && self.view.is_library());
                self.set_general(brand_hidden, cx)
            }
        };
        // one height for every section (`.settings { height: min(46rem, 100dvh - 2 × top - 5.5rem) }`),
        // the section scrolling inside (C111)
        let top = (vh * 0.08).clamp(tokens::SP_16, 72.0);
        let height = (vh - 2.0 * top - 88.0).clamp(160.0, 736.0);
        // a question about this section goes on top of it, in sight
        let ask = self.render_move_ask(cx);
        let scroll = ScrollArea::new("settings-scroll")
            .flex_1()
            .min_h(px(0.))
            .min_w(px(0.))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(tokens::SP_12))
                    .min_w(px(0.))
                    .pr(px(tokens::SP_4))
                    .pb(px(tokens::SP_4))
                    .text_color(color(tokens::GM_INK))
                    .children(ask)
                    .child(div().id(SharedString::from(format!("set-sec-{section}"))).relative().flex().flex_col().gap(px(tokens::SP_12)).min_w(px(0.)).child(body).child(registry::overlay(Meta::new(format!("set-sec-{section}"), Role::Region))))
                    .children(note.map(|n| para("set-note", n, false, tokens::FS_12))),
            );
        let content = div().relative().flex().flex_col().flex_1().min_w(px(0.)).min_h(px(0.)).child(scroll).child(registry::overlay(Meta::new("settings-body", Role::Region)));
        let layout = if narrow {
            div().flex().flex_col().gap(px(tokens::SP_12)).h(px(height)).child(nav).child(content)
        } else {
            div().flex().flex_row().gap(px(tokens::SP_16)).h(px(height)).child(nav).child(content)
        };
        let cancel = cx.entity();
        let d = Dialog::new("settings", t("Configuración"))
            .width(WIDTH)
            .body(layout)
            .on_cancel(move |_, cx| {
                cancel.update(cx, |m, cx| {
                    // Esc while recording a shortcut is the recorder's (it cancels that)
                    if let Some(s) = m.settings.as_mut() {
                        if s.recording.is_some() || std::mem::take(&mut s.rec_cancelled) {
                            return;
                        }
                    }
                    if m.settings.as_ref().is_some_and(|s| s.move_ask.is_some()) {
                        if let Some(s) = m.settings.as_mut() {
                            s.move_ask = None;
                        }
                        cx.notify();
                        return;
                    }
                    m.close_settings(cx)
                })
            });
        self.settings_publish();
        Some(d.into_any_element())
    }

    fn settings_publish(&self) {
        #[cfg(feature = "probe")]
        if let Some(s) = &self.settings {
            let l = self.look();
            crate::probe::publish(
                "settings",
                json!({
                    "section": s.section,
                    "values": Value::Object(s.values.clone()),
                    "look": { "preset": l.preset.key(), "window": l.window.key(), "amount": l.amount, "glass": l.glass.key(), "fill": l.effective(self.host.game_mode()).fill_alpha() },
                    "refract": self.refract_on(),
                    "recording": s.recording,
                    "hotkeys": s.hotkeys,
                    "move_ask": s.move_ask.as_ref().map(|a| json!({"from": a.from, "to": a.to, "folders": a.folders})),
                    "moving": s.moving.as_ref().map(|m| m.0),
                    "last_move": s.last_move,
                    "note": s.note.as_ref().map(|n| n.to_string()),
                    "audio": s.audio,
                    "backup": self.backup_publish(),
                    "backdrop_builds": self.backdrop.builds,
                    "tint": self.backdrop.tint().map(|t| json!({"main": t.main, "accent": t.accent})),
                    "close": self.close_choice().key(),
                }),
            );
        }
    }

    // ------------------------------------------------------------------ General

    fn set_general(&mut self, brand_hidden: bool, cx: &mut Context<Self>) -> AnyElement {
        let s = self.settings.as_ref().expect("open");
        let lang = s.get("lang").as_str().unwrap_or("es").to_string();
        let me = cx.entity();
        let lang_sel = Select::new("ui-lang", 310, t("Idioma"))
            .option("auto", t("Automático"))
            .option("es", "Español")
            .option("en", "English")
            .value(lang)
            .on_change(move |v, _, cx| {
                let v = v.to_string();
                me.update(cx, |m, cx| m.settings_set(json!({"lang": v}), cx))
            });
        // «Al cerrar la ventana» (QA C1011): what the ✕ does
        let close = self.close_choice();
        let mc = cx.entity();
        let mut close_sel = Select::new("close-action", 312, t("Al cerrar la ventana"));
        for c in super::music_more::CloseChoice::ALL {
            close_sel = close_sel.option(c.key(), t(c.label()));
        }
        let close_sel = close_sel.value(close.key()).on_change(move |v, _, cx| {
            let v = v.to_string();
            mc.update(cx, |m, cx| m.settings_pref(super::music_more::PREF_CLOSE, &v, cx))
        });
        let close_hint = match close {
            super::music_more::CloseChoice::Tray => t("Bakin sigue en la bandeja, junto al reloj: la música, las descargas y los fondos siguen. Para salir, usa «Salir de Bakin» en su menú."),
            super::music_more::CloseChoice::WhileMusic => t("Si suena música (o rotan los fondos), Bakin sigue en la bandeja; si no, se cierra."),
            super::music_more::CloseChoice::Quit => t("Bakin se cierra del todo: la música y las descargas se detienen."),
        };
        let notify = self.prefs.get(PREF_NOTIFY).as_deref() != Some("off");
        let clip = self.prefs.get(PREF_CLIPBOARD).as_deref() == Some("on");
        // the system layer's «Iniciar con Windows» (β B2), else the host's
        let sys_auto = s.autolaunch.clone();
        let auto = sys_auto.as_ref().map(|v| v.get("on").and_then(Value::as_bool).unwrap_or(false)).or_else(|| self.host.autostart());
        let auto_note: Option<SharedString> = sys_auto.as_ref().and_then(|v| v.get("note").and_then(Value::as_str)).map(t);
        // «Mover…» the data folder: the app's `bakin::OpenDataFolder` action when it exists
        let open_data = cx.build_action("bakin::OpenDataFolder", None).is_ok();
        let data = self.host.data_dir();
        let can_move = open_data || self.host.data_move().is_some();
        let (m2, m3, m4, m5, m6) = (cx.entity(), cx.entity(), cx.entity(), cx.entity(), cx.entity());
        let mut out = div().flex().flex_col().gap(px(tokens::SP_12));
        // the version (and Novedades) first when the brand's «v…» isn't in sight (B13, C691)
        if brand_hidden {
            let m7 = cx.entity();
            out = out.child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(tokens::SP_16))
                    .child(Label::new("set-version", format!("Bakin {}", self.status.version().trim_start_matches('v'))).size(tokens::FS_13).weight(FontWeight::MEDIUM))
                    .child(Chip::new("set-news", 320, t("Novedades")).on_click(move |_, _, cx| {
                        m7.update(cx, |m, cx| {
                            // one modal at a time: Novedades takes Configuración's place
                            m.settings = None;
                            m.pending = None;
                            m.open_pending(super::Pending::News, cx);
                        })
                    })),
            );
        }
        out = out
            .child(div().flex().items_center().justify_between().gap(px(tokens::SP_12)).child(Label::new("ui-lang-label", t("Idioma")).size(tokens::FS_14).weight(FontWeight::SEMIBOLD)).child(lang_sel))
            .child(h3("h-bg", t("Segundo plano")))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(tokens::SP_4))
                    .child(div().flex().items_center().justify_between().gap(px(tokens::SP_12)).child(Label::new("close-action-label", t("Al cerrar la ventana")).size(tokens::FS_14).weight(FontWeight::SEMIBOLD)).child(close_sel))
                    .child(hint("close-action-hint", close_hint)),
            )
            .child(ToggleRow::new("bg-notify", 313, t("Avisos de Windows"), notify).hint(t("Cuando termina la cola o se pausa, si Bakin no está a la vista.")).on_toggle(move |on, _, cx| m2.update(cx, |m, cx| m.settings_pref(PREF_NOTIFY, if on { "on" } else { "off" }, cx))))
            .child(
                ToggleRow::new("bg-autostart", 314, t("Iniciar con Windows"), auto.unwrap_or(false))
                    .hint(match (&auto_note, auto.is_some()) {
                        (Some(n), _) => n.clone(),
                        (None, true) => t("Arranca oculto en la bandeja y retoma la cola."),
                        (None, false) => t("Iniciar con Windows llega con la bandeja nativa."),
                    })
                    .disabled(auto.is_none())
                    .on_toggle(move |on, _, cx| {
                        m3.update(cx, |m, cx| {
                            if m.settings.as_ref().is_some_and(|s| s.autolaunch.is_some()) {
                                m.settings_autolaunch(Some(on), cx);
                            } else if let Err(e) = m.host.set_autostart(on) {
                                if let Some(s) = m.settings.as_mut() {
                                    s.note = Some(e.into());
                                }
                            }
                            cx.notify();
                        })
                    }),
            )
            .child(h3("h-browser", t("Navegador")))
            .child(compact_row().child(Chip::new("btn-extension", 315, t("Extensión del navegador…")).compact(true).on_click(move |_, _, cx| m4.update(cx, |m, cx| m.open_extension(cx)))))
            .child(ToggleRow::new("clip-watch", 316, t("Vigilar el portapapeles"), clip).hint(t("Si copias un enlace, Bakin ofrece descargarlo. Solo mira enlaces; no guarda nada.")).on_toggle(move |on, _, cx| m5.update(cx, |m, cx| m.settings_pref(PREF_CLIPBOARD, if on { "on" } else { "off" }, cx))))
            .child(self.backup_block(cx))
            .child(h3("h-data", t("Datos de Bakin")))
            .child(hint("data-hint", t("Playlists, reproducciones, favoritas, ajustes y cookies cifradas. Se pueden llevar a otro disco; tu música y tus fotos no se mueven.")))
            .child(
                // `.settings-row`: the path (13 px, 500, broken anywhere) and «Mover…» at the right
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(tokens::SP_16))
                    .child(div().flex_1().min_w(px(0.)).font_weight(FontWeight::MEDIUM).child(para("data-dir", data.display().to_string(), false, tokens::FS_13)))
                    .child(Chip::new("data-dir-move", 319, t("Mover…")).disabled(!can_move).on_click(move |_, window, cx| {
                        if let Ok(a) = cx.build_action("bakin::OpenDataFolder", None) {
                            window.dispatch_action(a, cx);
                            return;
                        }
                        let f = m6.read(cx).host.data_move();
                        if let Some(f) = f {
                            f(window, cx);
                        }
                    })),
            );
        if !can_move {
            out = out.child(hint("data-dir-note", t("Mover los datos llega con la 1.0; hasta entonces, desde la app instalada.")));
        }
        out = out.child(self.privacy_block());
        // Desarrollo: the Development Performance Telemetry, off unless the user turns it on
        let perf_on = bakin_core::perf::enabled();
        let m8 = cx.entity();
        out = out.child(h3("h-dev", t("Desarrollo"))).child(
            ToggleRow::new("dev-telemetry", 322, t("Telemetría de rendimiento (desarrollo)"), perf_on)
                .hint(t("Solo mide tiempos en esta PC; no guarda tu música ni sale a internet."))
                .on_toggle(move |on, _, cx| m8.update(cx, |m, cx| m.settings_pref(bakin_core::perf::PREF, if on { "on" } else { "off" }, cx))),
        );
        out.into_any_element()
    }

    /// «Qué sale de tu PC» (the welcome's list), with each switch's state as it is now.
    fn privacy_block(&self) -> AnyElement {
        let s = self.settings.as_ref().expect("open");
        let mut out = div()
            .flex()
            .flex_col()
            .gap(px(tokens::SP_4))
            .child(h3("h-privacy", t("Qué sale de tu PC")))
            .child(hint("privacy-lead", t("Bakin no manda nada a nadie por su cuenta: sin cuentas propias ni estadísticas de uso. Esto es lo único que sale, y cuándo:")));
        for (i, (who, what, when)) in super::welcome::PRIVACY.iter().enumerate() {
            let state = super::welcome::privacy_switch(who).map(|k| if s.on(k) { t("Prendido") } else { t("Apagado") });
            let mut head = row().child(Label::new(format!("set-privacy-{i}-who"), t(who)).weight(FontWeight::SEMIBOLD).size(tokens::FS_13));
            if let Some(st) = state {
                head = head.child(Label::new(format!("set-privacy-{i}-state"), st).muted().size(tokens::FS_12));
            }
            out = out.child(div().flex().flex_col().child(head).child(para(format!("set-privacy-{i}-what"), format!("{} · {}", t(what), t(when)), true, tokens::FS_12)));
        }
        out.into_any_element()
    }

    // ------------------------------------------------------------------ Apariencia

    fn set_appearance(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let l = self.look();
        let gaming = self.host.game_mode();
        let me = cx.entity();
        let mut presets = div().id("look-preset").flex().flex_wrap().gap(px(tokens::SP_8));
        for (i, p) in Preset::ALL.into_iter().enumerate() {
            let me = me.clone();
            // «Personalizado»'s tile shows what it would start from: the look drawn now
            let shown = if p == Preset::Custom { Look { preset: Preset::Custom, ..l } } else { Look::preset(p) };
            presets = presets.child(preset_tile(p, shown, l.preset == p, 320 + i as isize, window, cx, move |_, cx| me.update(cx, |m, cx| m.set_preset(p, cx))));
        }
        let presets = presets.child(registry::overlay(Meta::new("look-preset", Role::Segmented).label(t("Estilo"))));
        let mut out = div().flex().flex_col().gap(px(tokens::SP_12)).child(h3_top("h-look", t("Estilo"))).child(presets).child(hint("look-hint", t(l.preset.hint())));
        if gaming {
            out = out.child(Note::new("look-gaming", t("Con un juego adelante, Bakin se ve Sobrio (el más liviano); tu elección vuelve sola después.")).tone(Tone::Info));
        }
        if l.preset == Preset::Custom {
            let set = move |f: fn(&mut Look, &str), v: SharedString, m: &mut MainWindow, cx: &mut Context<MainWindow>| {
                let mut nl = m.look();
                f(&mut nl, &v);
                nl.preset = Preset::Custom;
                m.set_look(nl, cx);
            };
            let seg = |id: &'static str, tab: isize, label: &str, opts: Vec<(&'static str, &'static str)>, cur: &'static str, f: fn(&mut Look, &str), cx: &mut Context<MainWindow>| {
                let me = cx.entity();
                Segmented::new(id, tab, t(label), opts.into_iter().map(|(k, n)| (SharedString::from(k), t(n))), cur).on_change(move |v, _, cx| {
                    let v = v.clone();
                    me.update(cx, |m, cx| set(f, v, m, cx))
                })
            };
            out = out
                .child(h3("h-look-window", t("Ventana")))
                .child(seg("look-window", 321, "Ventana", WindowFill::ALL.iter().map(|w| (w.key(), w.name())).collect(), l.window.key(), |l, v| {
                    if let Some(w) = WindowFill::ALL.into_iter().find(|w| w.key() == v) {
                        l.window = w;
                        if w != WindowFill::Opaque && l.amount == 0 {
                            l.amount = 30;
                        }
                    }
                }, cx));
            let me2 = cx.entity();
            out = out.child(
                row()
                    .child(Label::new("look-amount-label", bakin_core::i18n::tr_vars("Transparencia {n} %", &[("n", &l.amount)])).size(tokens::FS_13))
                    .child(div().w(px(220.)).child(
                        Slider::new("look-amount", 322, t("Transparencia"), l.amount as f32, 0.0, 100.0).step(5.0).track(6.4, 24.0).disabled(l.window == WindowFill::Opaque).on_commit(move |v, _, cx| {
                            me2.update(cx, |m, cx| {
                                let mut nl = m.look();
                                nl.amount = v.round().clamp(0.0, 100.0) as u8;
                                nl.preset = Preset::Custom;
                                m.set_look(nl, cx);
                            })
                        }),
                    )),
            );
            if l.window == WindowFill::Opaque {
                out = out.child(hint("look-amount-off", t("Con la ventana opaca no se ve lo de atrás.")));
            }
            out = out
                .child(h3("h-look-glass", t("Vidrio")))
                .child(seg("look-glass", 323, "Vidrio", Glass::ALL.iter().map(|g| (g.key(), g.name())).collect(), l.glass.key(), |l, v| {
                    if let Some(g) = Glass::ALL.into_iter().find(|g| g.key() == v) {
                        l.glass = g;
                    }
                }, cx))
                .child(row().child(Label::new("look-blur-label", t("Desenfoque")).size(tokens::FS_13)).child(seg("look-blur", 324, "Desenfoque", vec![("low", "Suave"), ("mid", "Medio"), ("high", "Fuerte")], l.blur.key(), |l, v| {
                    if let Some(b) = Level::ALL.into_iter().find(|b| b.key() == v) {
                        l.blur = b;
                    }
                }, cx)))
                .child(row().child(Label::new("look-thickness-label", t("Grosor")).size(tokens::FS_13)).child(seg("look-thickness", 325, "Grosor", vec![("low", "Fino"), ("mid", "Medio"), ("high", "Grueso")], l.thickness.key(), |l, v| {
                    if let Some(b) = Level::ALL.into_iter().find(|b| b.key() == v) {
                        l.thickness = b;
                    }
                }, cx)))
                .child(row().child(Label::new("look-ground-label", t("Fondo")).size(tokens::FS_13)).child(seg("look-ground", 328, "Fondo", look::Ground::ALL.iter().map(|g| (g.key(), g.name())).collect(), l.ground.key(), |l, v| {
                    if let Some(g) = look::Ground::ALL.into_iter().find(|g| g.key() == v) {
                        l.ground = g;
                    }
                }, cx)));
            let (m3, m4) = (cx.entity(), cx.entity());
            out = out
                .child(ToggleRow::new("look-tint", 326, t("Vidrio claro"), l.light).hint(t("Un tinte blanco en vez del oscuro.")).disabled(l.glass == Glass::Solid).on_toggle(move |on, _, cx| {
                    m3.update(cx, |m, cx| {
                        let mut nl = m.look();
                        nl.light = on;
                        nl.preset = Preset::Custom;
                        m.set_look(nl, cx);
                    })
                }))
                .child(ToggleRow::new("look-saturation", 327, t("Colores más vivos"), l.vivid).hint(t("Lo que se ve a través del vidrio, más saturado.")).disabled(l.glass == Glass::Solid).on_toggle(move |on, _, cx| {
                    m4.update(cx, |m, cx| {
                        let mut nl = m.look();
                        nl.vivid = on;
                        nl.preset = Preset::Custom;
                        m.set_look(nl, cx);
                    })
                }));
            if let Some(w) = l.warning() {
                out = out.child(Note::new("look-warning", t(w)).tone(Tone::Warning));
            }
        }
        let tint = self.prefs.get(prefs::BG_TINT).as_deref() == Some("on");
        let refract = self.refract_on();
        let tabs_dl = self.extra_tabs.contains(&"downloads");
        let tabs_cv = self.extra_tabs.contains(&"convert");
        let (m5, m6, m7, m8) = (cx.entity(), cx.entity(), cx.entity(), cx.entity());
        out = out
            .child(h3("h-look-bg", t("Fondo")))
            .child(ToggleRow::new("bg-tint", 330, t("Con el color de la portada"), tint).hint(t("El fondo toma el tono del tema que suena. Se dibuja una vez por tema, no cuesta mientras suena.")).on_toggle(move |on, _, cx| m5.update(cx, |m, cx| m.settings_pref(prefs::BG_TINT, if on { "on" } else { "off" }, cx))))
            .child(ToggleRow::new("look-refract", 331, t("Refractar el escritorio"), refract).hint(format!("{}. {}", t(crate::refract::SWITCH_TEXT), t("Apagado, no mira nada."))).on_toggle(move |on, _, cx| m6.update(cx, |m, cx| m.settings_pref(look::PREF_REFRACT, if on { "on" } else { "off" }, cx))))
            .child(hint("look-refract-note", if crate::refract::Backend::available(&crate::refract::NoCapture) { t("Solo mira mientras Bakin está a la vista: nunca con un juego o una app a pantalla completa adelante, ni en la pantalla de bloqueo.") } else { t("Esta versión todavía no captura el escritorio: el interruptor queda guardado para cuando llegue.") }))
            .child(h3("h-look-tabs", t("Pestañas arriba")))
            .child(ToggleRow::new("tab-downloads", 332, t("Descargas"), tabs_dl).hint(t("Lo mismo que el «+» de arriba.")).on_toggle(move |_, _, cx| m7.update(cx, |m, cx| m.toggle_tab("downloads", cx))))
            .child(ToggleRow::new("tab-convert", 333, t("Convertir"), tabs_cv).on_toggle(move |_, _, cx| m8.update(cx, |m, cx| m.toggle_tab("convert", cx))));
        out.into_any_element()
    }

    // ------------------------------------------------------------------ Fondos de pantalla

    /// A monitor's rotation as the app has it now (β part 2's `rotation` info).
    fn wallpaper_state(&self, key: &str, cx: &mut Context<Self>) -> Option<Value> {
        crate::system::info("rotation", cx).and_then(|r| r.get("monitors").and_then(Value::as_array).and_then(|m| m.iter().find(|x| x.get("key").and_then(Value::as_str) == Some(key)).cloned()))
    }

    /// Why a monitor stopped or can't show anything (β part 2), under its switch.
    fn wallpaper_why(&self, i: usize, st: Option<&Value>) -> AnyElement {
        let mut out = div().flex().flex_col().gap(px(tokens::SP_4)).px(px(tokens::SP_12));
        let Some(st) = st else { return out.into_any_element() };
        if st.get("stopped").and_then(Value::as_str) == Some("outside") {
            out = out.child(hint(format!("wp-stopped-{i}"), t("Se detuvo porque pusiste otro fondo desde Windows. Actívala de nuevo para que siga rotando.")));
        }
        if let Some(p) = st.get("problem").and_then(Value::as_str) {
            out = out.child(hint(format!("wp-problem-{i}"), p.to_string()));
        }
        out.into_any_element()
    }

    fn set_wallpapers(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let cfg = self.wallpapers_load();
        let keys = self.monitor_keys(cx);
        let paused = cfg.get("paused").and_then(Value::as_bool).unwrap_or(false);
        let collections: Vec<(String, String)> = self.library.collections().into_iter().filter(|c| c.photos).map(|c| (c.path.to_string(), c.name.to_string())).collect();
        let mut list = div().flex().flex_col().gap(px(tokens::SP_10));
        for (i, key) in keys.iter().enumerate() {
            let fresh = cfg.get("monitors").and_then(|m| m.get(key)).is_none();
            let rot = cfg.get("monitors").and_then(|m| m.get(key)).cloned().unwrap_or(json!({}));
            let on = rot.get("on").and_then(Value::as_bool).unwrap_or(false);
            let every = rot.get("every_min").and_then(Value::as_u64).unwrap_or(60).to_string();
            let order = rot.get("order").and_then(Value::as_str).unwrap_or("random").to_string();
            let src_kind = rot.pointer("/source/kind").and_then(Value::as_str).unwrap_or("favorites").to_string();
            let src_folder = rot.pointer("/source/folders/0").and_then(Value::as_str).unwrap_or("").to_string();
            let src_value = if src_kind == "folder" { format!("folder:{src_folder}") } else { "favorites".into() };
            let st = self.wallpaper_state(key, cx);
            // «Monitor 1 · 1920×1080 (vertical)» and what it shows now (`wallpaperRow`)
            let (w, h) = key.split('#').next().and_then(|s| s.split_once('x')).map(|(a, b)| (a.parse::<i64>().unwrap_or(0), b.parse::<i64>().unwrap_or(0))).unwrap_or((0, 0));
            let number = st.as_ref().and_then(|s| s.get("number")).and_then(Value::as_i64).unwrap_or(i as i64 + 1);
            let vertical = st.as_ref().and_then(|s| s.get("vertical")).and_then(Value::as_bool).unwrap_or(h > w);
            let title = bakin_core::i18n::tr_vars("Monitor {number} · {w}×{h}", &[("number", &number), ("w", &w), ("h", &h)]) + &if vertical { t(" (vertical)").to_string() } else { String::new() };
            let current = st.as_ref().and_then(|s| s.get("current")).and_then(Value::as_str).map(|c| c.rsplit(['\\', '/']).next().unwrap_or(c).to_string());
            let now: SharedString = match current {
                Some(c) => format!("{} {c}", t("Ahora:")).into(),
                None if fresh => t("Sin rotación"),
                None => t("Todavía sin fondo de Bakin"),
            };
            let tab = 340 + (i as isize) * 8;
            let (k1, k2, k3, k4, k5, k6, k7) = (key.clone(), key.clone(), key.clone(), key.clone(), key.clone(), key.clone(), key.clone());
            let (m1, m2, m3, m4, m5, m6, m7) = (cx.entity(), cx.entity(), cx.entity(), cx.entity(), cx.entity(), cx.entity(), cx.entity());
            let mut card = div()
                .flex()
                .flex_col()
                .gap(px(tokens::SP_6))
                .pt(px(tokens::SP_6))
                .px(px(tokens::SP_4))
                .pb(px(tokens::SP_10))
                .rounded(px(tokens::R_12))
                .bg(color(tokens::C_FILL_1))
                .child(div().px(px(tokens::SP_4)).child(ToggleRow::new(format!("wp-on-{i}"), tab, title, on).hint(now).on_toggle(move |v, _, cx| m1.update(cx, |m, cx| m.wallpapers_set(Some(&k1), json!({"on": v}), cx)))))
                .child(self.wallpaper_why(i, st.as_ref()));
            // `.wp-opts`, only while it rotates
            if on {
                let mut src = Select::new(format!("wp-source-{i}"), tab + 1, t("De dónde")).option("favorites", t("Favoritas"));
                for (path, name) in &collections {
                    src = src.option(format!("folder:{path}"), name.clone());
                }
                let cols = collections.clone();
                let src = src.value(src_value).on_change(move |v, _, cx| {
                    let v = v.to_string();
                    let source = match v.strip_prefix("folder:") {
                        Some(p) => json!({"kind": "folder", "label": cols.iter().find(|c| c.0 == p).map(|c| c.1.clone()).unwrap_or_default(), "folders": [p], "metas": []}),
                        None => json!({"kind": "favorites", "label": "Favoritas", "folders": [], "metas": []}),
                    };
                    m2.update(cx, |m, cx| m.wallpapers_set(Some(&k2), json!({"source": source}), cx))
                });
                let mut every_sel = Select::new(format!("wp-every-{i}"), tab + 2, t("Cada cuánto"));
                for (v, n) in [("5", "5 minutos"), ("15", "15 minutos"), ("30", "30 minutos"), ("60", "1 hora"), ("180", "3 horas"), ("720", "12 horas"), ("1440", "1 día")] {
                    every_sel = every_sel.option(v, t(n));
                }
                let every_sel = every_sel.value(every).on_change(move |v, _, cx| {
                    let n: u64 = v.parse().unwrap_or(60);
                    m3.update(cx, |m, cx| m.wallpapers_set(Some(&k3), json!({"every_min": n}), cx))
                });
                let order_sel = Select::new(format!("wp-order-{i}"), tab + 3, t("Orden")).option("random", t("al azar")).option("ordered", t("en orden")).value(order).on_change(move |v, _, cx| {
                    let v = v.to_string();
                    m4.update(cx, |m, cx| m.wallpapers_set(Some(&k4), json!({"order": v}), cx))
                });
                let fit = rot.get("fit").and_then(Value::as_bool).unwrap_or(true);
                let daynight = rot.get("daynight").and_then(Value::as_bool).unwrap_or(false);
                let cover = rot.get("cover").and_then(Value::as_bool).unwrap_or(false);
                let state = |b: bool| if b { CheckState::On } else { CheckState::Off };
                // `.wp-fit`: a checkbox with its words, 13 px, muted
                let wish = |id: String, tab: isize, label: SharedString, on: bool, f: Box<dyn Fn(bool, &mut Window, &mut gpui::App)>| {
                    div().text_color(color(tokens::GM_INK_MUTED)).text_size(px(tokens::FS_13)).child(Check::new(id, tab, label, state(on)).label().on_change(move |s, w, cx| f(s == CheckState::On, w, cx)))
                };
                let back = st.as_ref().and_then(|s| s.get("can_go_back")).and_then(Value::as_bool).unwrap_or(false);
                let (k8, k9) = (key.clone(), key.clone());
                let (m8, m9) = (cx.entity(), cx.entity());
                card = card.child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap(px(tokens::SP_8))
                        .px(px(tokens::SP_12))
                        .child(div().min_w(px(144.)).child(src))
                        .child(div().min_w(px(144.)).child(every_sel))
                        .child(div().min_w(px(144.)).child(order_sel))
                        .child(wish(format!("wp-fit-{i}"), tab + 4, SharedString::from(if vertical { t(" Solo verticales") } else { t(" Solo horizontales") }.trim().to_string()), fit, Box::new(move |v, _, cx| m5.update(cx, |m, cx| m.wallpapers_set(Some(&k5), json!({"fit": v}), cx)))))
                        .child(wish(format!("wp-daynight-{i}"), tab + 5, t("De día claros, de noche oscuros"), daynight, Box::new(move |v, _, cx| m6.update(cx, |m, cx| m.wallpapers_set(Some(&k6), json!({"daynight": v}), cx)))))
                        .child(wish(format!("wp-cover-{i}"), tab + 6, t("Que siga la portada"), cover, Box::new(move |v, _, cx| m7.update(cx, |m, cx| m.wallpapers_set(Some(&k7), json!({"cover": v}), cx)))))
                        .child(Chip::new(format!("wp-next-{i}"), tab + 7, t("Siguiente")).compact(true).on_click(move |_, _, cx| {
                            m8.update(cx, |m, cx| {
                                let _ = crate::system::call("wallpaper_next", json!({ "key": k8 }), cx);
                                m.did(format!("fondos siguiente {k8}"));
                                cx.notify();
                            })
                        }))
                        // native: «Siguiente» regretted (β part 2)
                        .child(Chip::new(format!("wp-back-{i}"), 381 + 2 * i as isize, t("Volver al anterior")).compact(true).disabled(!back).on_click(move |_, _, cx| {
                            m9.update(cx, |m, cx| {
                                if let Err(e) = crate::system::call("wallpaper_back", json!({ "key": k9 }), cx) {
                                    m.show_toast(t(&e), cx);
                                }
                                m.did(format!("fondos anterior {k9}"));
                                cx.notify();
                            })
                        })),
                );
            }
            list = list.child(card);
        }
        let _ = window;
        let mp = cx.entity();
        div()
            .flex()
            .flex_col()
            .gap(px(tokens::SP_12))
            .child(lead("wp-lead", t("Cada monitor puede ir cambiando de fondo solo, desde Wallhaven, tus favoritas o una carpeta. Sigue con la ventana cerrada.")))
            .child(div().pb(px(tokens::SP_12)).child(list))
            .child(ToggleRow::new("wp-paused", 398, t("Pausar la rotación"), paused).hint(t("Los fondos quedan como están hasta que la reanudes (también desde la bandeja).")).on_toggle(move |v, _, cx| mp.update(cx, |m, cx| m.wallpapers_set(None, json!({"paused": v}), cx))))
            .child(hint("wp-hint", t("Mientras algún monitor rota, Bakin queda en la bandeja al cerrar la ventana. Para una foto suelta: clic derecho › «Poner de fondo».")))
            .into_any_element()
    }

    // ------------------------------------------------------------------ Música

    fn set_music(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let s = self.settings.as_ref().expect("open");
        let skip = self.mus.skip_secs.to_string();
        let fade = s.audio.get("crossfade").and_then(Value::as_u64).unwrap_or(0) as f32;
        let mode = s.get("loudness_mode").as_str().unwrap_or("off").to_string();
        let preamp = s.get("loudness_preamp").as_f64().unwrap_or(0.0) as f32;
        let eq_on = s.audio.pointer("/eq/on").and_then(Value::as_bool).unwrap_or(false);
        let mut gains = [0i32; 10];
        for (i, g) in s.audio.pointer("/eq/gains").and_then(Value::as_array).into_iter().flatten().take(10).enumerate() {
            gains[i] = g.as_f64().unwrap_or(0.0).round() as i32;
        }
        let device = s.audio.get("device").and_then(Value::as_str).unwrap_or("").to_string();
        let devices = s.devices.clone();
        let (ly_online, ly_beside, mb) = (s.on("lyrics_online"), s.on("lyrics_beside"), s.on("musicbrainz"));
        let remember = crate::mini::Prefs::load(&self.host.data_dir()).remember;
        let dim = self.prefs.get(PREF_MINI_DIM).as_deref() == Some("on");
        let fade_label = if fade < 1.0 { t("sin fundido") } else { format!("{} s", fade as u32).into() };

        let skip_chips = chip_group("po-skip", 350, t("Segundos que saltan"), &skip, &[("5", "5 s"), ("10", "10 s"), ("15", "15 s"), ("30", "30 s")], |v, m, cx| {
            let n: u32 = v.parse().unwrap_or(10);
            m.mus.skip_secs = n;
            m.settings_pref(super::music::PREF_SKIP, v, cx);
        }, window, cx);
        let mode_chips = chip_group("ld-mode", 356, t("Volumen parejo"), &mode, &[("off", "Apagado"), ("track", "Por tema"), ("album", "Por álbum")], |v, m, cx| {
            m.settings_set(json!({"loudness_mode": v}), cx);
            m.playback.post(json!({"cmd": "set", "loudness": v != "off"}));
        }, window, cx);
        let (m1, m2, m3, m4, m5, m6, m7, m8, m9, m10, m11) = (cx.entity(), cx.entity(), cx.entity(), cx.entity(), cx.entity(), cx.entity(), cx.entity(), cx.entity(), cx.entity(), cx.entity(), cx.entity());
        let mut out_sel = Select::new("out-device", 372, t("Dispositivo de salida")).option("", t("Predeterminado de Windows"));
        let gone = !device.is_empty() && !devices.iter().any(|(id, _)| *id == device);
        for (id, name) in &devices {
            out_sel = out_sel.option(id.clone(), name.clone());
        }
        let out_sel = out_sel.value(if gone { String::new() } else { device.clone() }).on_change(move |v, _, cx| {
            let v = v.to_string();
            m4.update(cx, |m, cx| {
                m.playback.post(json!({"cmd": "set", "device": v}));
                if let Some(s) = m.settings.as_mut() {
                    s.audio["device"] = json!(v);
                }
                m.did(format!("salida «{v}»"));
                cx.notify();
            })
        });
        let mut out = div()
            .flex()
            .flex_col()
            .gap(px(tokens::SP_12))
            // «Botones ⏮ ⏭»: the two signs drawn as the player's icons (DirectWrite shows them as blue emoji, even with U+FE0E)
            .child(div().flex().items_center().gap(px(tokens::SP_4)).child(h3_top("h-skip", t("Botones ⏮ ⏭").trim_matches(['⏮', '⏭', '\u{fe0e}', ' ']).to_string())).child(icon(icons::PREV, 12.0, tokens::GM_INK_MUTED)).child(icon(icons::NEXT, 12.0, tokens::GM_INK_MUTED)))
            .child(skip_chips)
            .child(hint("skip-hint", t("Clic: atrasan o adelantan esos segundos. Clic derecho: tema anterior o siguiente.")))
            .child(h3("h-fade", t("Fundido entre temas")))
            .child(label_row("po-fade", t("Duración"), Some(fade_label), div().w(px(180.)).child(Slider::new("po-fade", 351, t("Segundos de fundido"), fade, 0.0, 12.0).step(1.0).track(6.4, 24.0).on_commit(move |v, _, cx| {
                m1.update(cx, |m, cx| {
                    let n = v.round() as u32;
                    m.playback.post(json!({"cmd": "set", "crossfade": n}));
                    if let Some(s) = m.settings.as_mut() {
                        s.audio["crossfade"] = json!(n);
                    }
                    m.did(format!("fundido {n}"));
                    cx.notify();
                })
            }))))
            // the hint says what the slider is set to (C918: «2 s» over «Sin fundido…»)
            .child(hint(
                "fade-hint",
                if fade < 1.0 {
                    t("Sin fundido, un tema sigue al otro sin ningún silencio entre medio.")
                } else {
                    bakin_core::i18n::tr_vars("Al terminar un tema, el siguiente entra fundiéndose durante {n} s.", &[("n", &(fade as u32))]).into()
                },
            ))
            .child(h3("h-loud", t("Volumen parejo")))
            .child(hint("loud-hint", t("Que todos los temas suenen igual de fuerte, sin tocar los archivos. Bakin mide cada tema una vez (despacio, de a uno).")))
            .child(mode_chips)
            .child(label_row("ld-preamp", t("Más fuerte"), Some(format!("+{} dB", preamp.round() as i32).into()), div().w(px(180.)).child(Slider::new("ld-preamp", 360, t("Pre-amplificación"), preamp, 0.0, 6.0).step(1.0).track(6.4, 24.0).disabled(mode == "off").on_commit(move |v, _, cx| m2.update(cx, |m, cx| m.settings_set(json!({"loudness_preamp": v.round()}), cx))))))
            .child(h3("h-eq", t("Ecualizador")))
            .child(
                Equalizer::new("eq", 362, eq_on, gains)
                    .on_toggle(move |on, _, cx| m3.update(cx, |m, cx| m.settings_eq(Some(on), None, cx)))
                    .on_preset(move |_, g, _, cx| m5.update(cx, |m, cx| m.settings_eq(Some(g.iter().any(|x| *x != 0)), Some(g), cx)))
                    .on_band(move |i, v, _, cx| {
                        m6.update(cx, |m, cx| {
                            let mut g = m.settings_gains();
                            g[i] = v;
                            m.settings_eq(Some(true), Some(g), cx)
                        })
                    }),
            )
            .child(h3("h-out", t("Salida de audio")))
            .child(out_sel);
        if gone {
            out = out.child(hint("out-gone", t("El dispositivo elegido no está conectado: suena por el predeterminado de Windows hasta que vuelva.")));
        }
        out = out
            .child(h3("h-lyrics", t("Letras")))
            .child(ToggleRow::new("ly-online", 374, t("Buscar letras en LRCLIB"), ly_online).hint(t("Cuando un tema no tiene letra, «Letra» la busca en LRCLIB (gratis y abierta). Se envían el título, el artista, el álbum y la duración; nada más.")).on_toggle(move |on, _, cx| m7.update(cx, |m, cx| m.settings_set(json!({"lyrics_online": on}), cx))))
            .child(ToggleRow::new("ly-beside", 375, t("Guardar la letra al lado del tema"), ly_beside).hint(t("Como «tema.lrc»: la leen también otros reproductores. Apagado: queda dentro de Bakin.")).on_toggle(move |on, _, cx| m8.update(cx, |m, cx| m.settings_set(json!({"lyrics_beside": on}), cx))))
            .child(h3("h-mb", t("Títulos y portadas")))
            .child(ToggleRow::new("mb-on", 376, t("Consultar MusicBrainz"), mb).hint(t("En «Limpiar títulos y artistas…», busca el artista, el título, el álbum y la portada oficiales. Se envían el título, el artista y la duración de los temas que elijas; nada más. Siempre te muestra el cambio antes.")).on_toggle(move |on, _, cx| m9.update(cx, |m, cx| m.settings_set(json!({"musicbrainz": on}), cx))))
            .child(h3("h-mini", t("Modo mínimo")))
            .child(ToggleRow::new("mini-remember", 377, t("Recordar dónde estaba"), remember).hint(t("La barrita vuelve al mismo lugar y tamaño, también después de reiniciar Bakin.")).on_toggle(move |on, _, cx| {
                m10.update(cx, |m, cx| {
                    let data = m.host.data_dir();
                    let mut p = crate::mini::Prefs::load(&data);
                    p.remember = on;
                    if m.host.writable() {
                        p.save(&data);
                    }
                    m.did(format!("mini recordar {on}"));
                    cx.notify();
                })
            }))
            .child(ToggleRow::new("mini-dim", 378, t("Atenuarse sin el mouse encima"), dim).hint(t("A los 3 segundos queda más transparente; vuelve al pasar el mouse.")).on_toggle(move |on, _, cx| m11.update(cx, |m, cx| m.settings_pref(PREF_MINI_DIM, if on { "on" } else { "off" }, cx))));
        out.into_any_element()
    }

    fn settings_gains(&self) -> [i32; 10] {
        let mut g = [0i32; 10];
        if let Some(s) = &self.settings {
            for (i, v) in s.audio.pointer("/eq/gains").and_then(Value::as_array).into_iter().flatten().take(10).enumerate() {
                g[i] = v.as_f64().unwrap_or(0.0).round() as i32;
            }
        }
        g
    }

    fn settings_eq(&mut self, on: Option<bool>, gains: Option<[i32; 10]>, cx: &mut Context<Self>) {
        let Some(s) = self.settings.as_mut() else { return };
        if !s.audio.is_object() {
            s.audio = json!({});
        }
        let cur_on = s.audio.pointer("/eq/on").and_then(Value::as_bool).unwrap_or(false);
        let g = gains.unwrap_or_else(|| self.settings_gains());
        let s = self.settings.as_mut().expect("open");
        let eq = json!({"on": on.unwrap_or(cur_on), "gains": g});
        s.audio["eq"] = eq.clone();
        self.playback.post(json!({"cmd": "set", "eq": eq}));
        self.did(format!("ecualizador {eq}"));
        cx.notify();
    }

    // ------------------------------------------------------------------ Atajos

    fn set_keys(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let s = self.settings.as_ref().expect("open");
        let hotkeys = s.hotkeys.clone();
        let recording = s.recording.clone();
        let note = s.hotkey_note.clone();
        let mut list = div().flex().flex_col().gap(px(tokens::SP_4));
        for (i, (action, combo)) in hotkeys.iter().enumerate() {
            let name = bakin_core::settings::HOTKEY_ACTIONS.iter().find(|(id, _, _)| id == action).map(|(_, n, _)| *n).unwrap_or("");
            let (a1, a2) = (action.clone(), action.clone());
            let (m1, m2) = (cx.entity(), cx.entity());
            let rec = HotkeyRecorder::new(format!("hk-{action}"), 380 + i as isize, t(name), Some(combo.as_str()).filter(|c| !c.is_empty()))
                .recording(recording.as_deref() == Some(action.as_str()))
                .hint(note.as_ref().filter(|(a, _)| a == action).map(|(_, n)| n.clone()))
                .on_start(move |_, cx| m1.update(cx, |m, cx| m.settings_record(Some(&a1), cx)))
                .on_recorded(move |r, _, cx| {
                    m2.update(cx, |m, cx| match r {
                        Recorded::Cancel => m.settings_record(None, cx),
                        Recorded::Clear => m.settings_hotkey(&a2, "", cx),
                        Recorded::NeedModifier => {
                            if let Some(s) = m.settings.as_mut() {
                                s.hotkey_note = Some((a2.clone(), t("Con Ctrl, Alt o Shift…")));
                            }
                            cx.notify();
                        }
                        Recorded::Combo(c) => m.settings_hotkey(&a2, &c, cx),
                    })
                });
            list = list.child(rec);
        }
        // `.keylist`: the keys (11rem) and what they do (14 px, muted); `[X]` is a key, the rest
        // plain words («Rueda del mouse», «clic»)
        let keylist = |id: &str, rows: &[(&str, &str)]| {
            let mut d = div().flex().flex_col().gap(px(tokens::SP_6)).text_size(px(tokens::FS_14));
            for (i, (keys, what)) in rows.iter().enumerate() {
                let mut ks = div().flex().flex_wrap().items_center().gap(px(tokens::SP_4)).w(px(NAV_W)).flex_none();
                let mut rest = *keys;
                let mut j = 0;
                while !rest.is_empty() {
                    if let Some(r) = rest.strip_prefix('[') {
                        let end = r.find(']').unwrap_or(r.len());
                        ks = ks.child(key_cap(format!("{id}-{i}-{j}"), t(&r[..end])));
                        rest = r.get(end + 1..).unwrap_or("").trim_start();
                    } else {
                        let end = rest.find('[').unwrap_or(rest.len());
                        let word = rest[..end].trim();
                        if !word.is_empty() {
                            let text = word.split('·').map(str::trim).map(|p| if p.is_empty() { String::new() } else { t(p).to_string() }).collect::<Vec<_>>().join(" · ");
                            ks = ks.child(div().text_size(px(tokens::FS_14)).child(text.trim().to_string()));
                        }
                        rest = &rest[end..];
                    }
                    j += 1;
                }
                d = d.child(div().flex().items_center().gap(px(tokens::SP_16)).child(ks).child(div().flex_1().min_w(px(0.)).child(para(format!("{id}-{i}-what"), t(what), true, tokens::FS_14))));
            }
            d
        };
        div()
            .flex()
            .flex_col()
            .gap(px(tokens::SP_12))
            .child(h3_top("h-keys-global", t("En cualquier lado")))
            .child(hint("keys-global-hint", t("Funcionan en cualquier lado, también con un juego en primer plano. Toca una acción y presiona la combinación (Esc cancela, Retroceso la borra).")))
            .child(list)
            .child(h3("h-keys-window", t("Con la ventana de Bakin")))
            .child(keylist("kl-window", &[
                ("[Espacio]", "Reproducir o pausar"),
                ("[Ctrl] [←] [→]", "Tema anterior o siguiente"),
                ("[←] [→]", "Atrasar o adelantar (los segundos de Música)"),
                ("[F]", "Favorita"),
                ("[M]", "Silencio"),
                ("[S]", "Aleatorio"),
                ("[R]", "Repetir"),
                ("[Q]", "Cola"),
                ("[L]", "Mostrar el tema en la lista"),
                ("[N]", "Modo mínimo"),
                ("[Ctrl] [K]", "Buscar"),
                ("[Ctrl] [D]", "Descargar"),
                ("[Ctrl] [B]", "Barra lateral"),
            ]))
            .child(h3("h-keys-list", t("En la lista")))
            .child(keylist("kl-list", &[("[Ctrl] [A]", "Seleccionar todo"), ("[Ctrl] clic · [Mayús] clic", "Elegir varios"), ("[Supr]", "Eliminar lo elegido (en Cola: quitar el tema)"), ("[Esc]", "Dejar de elegir")]))
            .child(h3("h-keys-photo", t("Viendo una foto")))
            .child(keylist("kl-photo", &[("[←] [→]", "Anterior o siguiente"), ("[I]", "Información"), ("[F]", "Favorita")]))
            .child(h3("h-keys-mini", t("En el modo mínimo")))
            .child(keylist("kl-mini", &[("[Espacio]", "Reproducir o pausar"), ("Rueda del mouse", "Volumen"), ("[Esc] · doble clic", "Volver a la ventana completa")]))
            .child(hint("keys-media", t("Las teclas multimedia del teclado y el control de Windows también funcionan.")))
            .into_any_element()
    }

    // ------------------------------------------------------------------ Descargas

    fn set_dl_section(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let _ = window;
        let s = self.settings.as_ref().expect("open");
        let input = s.out_dir.clone().expect("built");
        let media = s.media.clone().unwrap_or(json!({}));
        let presets: Vec<(String, String)> = media.get("presets").and_then(Value::as_array).into_iter().flatten().map(|p| (p["id"].as_str().unwrap_or("").to_string(), format!("{} · {}", p["name"].as_str().unwrap_or(""), format_label(p)))).collect();
        let default = media.get("default_preset").and_then(Value::as_str).unwrap_or("").to_string();
        let limit = media.get("daily_limit").and_then(Value::as_f64).unwrap_or(0.0);
        let hourly = s.get("catalog_hourly").as_f64().unwrap_or(100.0);
        let covers = s.get("catalog_covers").as_bool().unwrap_or(true);
        let hours = media.get("hours").cloned().unwrap_or(Value::Null);
        // `media_settings`' `{enabled, from, to}` (the engine's and bakin-core's shape). The window
        // read an array and sent no `enabled`, so the switch could never stay on (QA C963)
        let hours_on = hours.get("enabled").and_then(Value::as_bool).unwrap_or(false);
        let (h_from, h_to) = (hours.get("from").and_then(Value::as_u64).unwrap_or(1), hours.get("to").and_then(Value::as_u64).unwrap_or(8));
        let cookies = s.cookies.clone();
        // «Usar las guardadas en Bakin» only with cookies saved in Bakin that still work
        let vault_ok = s.vault.as_ref().and_then(|v| v.get("vault")).is_some_and(|v| v.get("exists").and_then(Value::as_bool) == Some(true) && v.get("expired").and_then(Value::as_bool) != Some(true));
        let moving = s.moving.clone();
        let last = s.last_move.clone();
        let (m1, m2, m3, m4, m5, m6, m7, m8, m9, m10, m11) = (cx.entity(), cx.entity(), cx.entity(), cx.entity(), cx.entity(), cx.entity(), cx.entity(), cx.entity(), cx.entity(), cx.entity(), cx.entity());
        let input2 = input.clone();
        // `.gm-input-group`: the folder, and the round folder button inside it at the end; a typed
        // folder counts with Enter (the web's `change`)
        let folder_focus = focus_handle(&"btn-folder".into(), 402, window, cx);
        let folder_btn = chip_hover(round_button("btn-folder", 2.0 * 16.0))
            .aria_label(t("Elegir carpeta"))
            .track_focus(&folder_focus)
            .tooltip(crate::components::hint(t("Elegir carpeta")))
            .on_click(move |_, _, cx| {
                let pick = super::settings::pick_download_folder(cx);
                let me = m2.clone();
                cx.spawn(async move |cx| {
                    if let Some(p) = pick.await {
                        let _ = me.update(cx, |m, cx| m.settings_out_dir(p, cx));
                    }
                })
                .detach();
            })
            .child(icon(icons::FOLDER, 17.0, tokens::GM_INK))
            .child(registry::overlay(Meta::new("btn-folder", Role::Button).tab(402, &folder_focus).label(t("Elegir carpeta"))));
        let mut out = div()
            .flex()
            .flex_col()
            .gap(px(tokens::SP_12))
            .child(h3_top("h-folder", t("Carpeta")))
            .child(
                div()
                    .on_key_down(move |e: &gpui::KeyDownEvent, _, cx| {
                        if e.keystroke.key == "enter" {
                            let v = input2.read(cx).value().trim().to_string();
                            if !v.is_empty() {
                                m1.update(cx, |m, cx| m.settings_out_dir(PathBuf::from(v), cx));
                            }
                        }
                    })
                    .child(InputGroup::new("out-dir", 400, t("Carpeta de descargas"), &input).trailing(folder_btn)),
            );
        if let Some((p, what)) = moving {
            out = out.child(crate::components::Meter::new("move-meter", t("Moviendo descargas"), Some(p))).child(hint("move-status", what));
        } else if let Some(l) = last {
            let from = l["from"].as_str().unwrap_or_default().to_string();
            out = out.child(row().child(hint("previous-dir", bakin_core::i18n::tr_vars("Antes estaban en {dir}.", &[("dir", &from)]))).child(Chip::new("btn-undo-move", 403, t("Deshacer")).on_click(move |_, _, cx| m3.update(cx, |m, cx| m.settings_move(true, cx)))));
        }
        // «name · format», like the web's `fillPresetSelect`
        let mut sel = Select::new("media-preset", 404, t("Preset por defecto"));
        for (id, name) in &presets {
            sel = sel.option(id.clone(), name.clone());
        }
        let sel = sel.value(default).on_change(move |v, _, cx| {
            let v = v.to_string();
            m4.update(cx, |m, cx| m.settings_media_option("default_preset", json!(v), cx))
        });
        out = out
            .child(h3("h-media", t("Música y video")))
            .child(label_row("media-preset", t("Preset"), Some(t("por defecto")), sel))
            .child(label_row("media-limit", t("Límite diario"), Some(t("descargas; 0 = sin límite")), Quantity::new("media-limit", 405, t("Límite diario de descargas de música y video"), limit).range(0.0, 5000.0).step(50.0).on_change(move |v, _, cx| m5.update(cx, |m, cx| m.settings_media_option("daily_limit", json!(v as i64), cx)))))
            .child(compact_row().child(Chip::new("btn-presets", 406, t("Presets…")).compact(true).on_click(move |_, _, cx| m6.update(cx, |m, cx| m.settings_to_hub("presets", cx)))).child(Chip::new("btn-set-tools", 407, t("Herramientas")).compact(true).on_click(move |_, _, cx| m7.update(cx, |m, cx| m.settings_to_hub("tools", cx)))));
        // `renderCookiesHealth`: the presets on a browser Windows locks in one amber line with its
        // way out, then one line per other cookies source
        if let Some(health) = cookies_health(cookies.as_ref(), vault_ok) {
            let mut col = div().id("cookies-health").relative().flex().flex_col().gap(px(tokens::SP_6)).child(registry::overlay(Meta::new("cookies-health", Role::Region)));
            if let Some((text, who, saved)) = health.locked {
                let go = Chip::new("cookies-use-vault", 408, if saved { t("Usar las guardadas en Bakin") } else { t("Importar cookies…") }).title(bakin_core::i18n::tr_vars("Lo usan: {who}", &[("who", &who)]));
                let go = if saved {
                    go.on_click(move |_, _, cx| m8.update(cx, |m, cx| m.settings_cookies_do("cookies_use_vault", json!({}), cx)))
                } else {
                    go.on_click(move |_, _, cx| m8.update(cx, |m, cx| m.settings_section("accounts", cx)))
                };
                col = col.child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(tokens::SP_12))
                        .child(div().flex_1().min_w(px(0.)).text_size(px(tokens::FS_12)).line_height(px(17.)).text_color(color(tokens::C_WARN)).child(text))
                        .child(go),
                );
            }
            for (i, (warn, text)) in health.lines.into_iter().enumerate() {
                col = col.child(div().id(SharedString::from(format!("cookies-health-{i}"))).text_size(px(tokens::FS_12)).line_height(px(17.)).text_color(color(if warn { tokens::C_WARN } else { tokens::GM_INK_MUTED })).child(text));
            }
            out = out.child(col);
        }
        out = out
            .child(h3("h-catalog", t("Buscar música")))
            .child(label_row("perf-hourly", t("Tope de búsquedas por hora"), Some(t("0 = sin tope")), Quantity::new("perf-hourly", 409, t("Búsquedas por hora en YouTube Music"), hourly).range(0.0, 1000.0).step(25.0).on_change(move |v, _, cx| m9.update(cx, |m, cx| m.settings_set(json!({"catalog_hourly": v as i64}), cx)))))
            .child(hint("perf-hint", t("YouTube frena alrededor de 300 temas o páginas por hora sin cuenta; con el tope, nunca llegas. Las listas de Spotify usan el triple.")))
            .child(ToggleRow::new("perf-covers", 410, t("Portadas en los resultados"), covers).hint(t("Una imagen chica por resultado (unos 15 KB), guardadas para la próxima. Apagado: más rápido y sin imágenes.")).on_toggle(move |on, _, cx| m10.update(cx, |m, cx| m.settings_set(json!({"catalog_covers": on}), cx))))
            .child(h3("h-hours", t("Horario")))
            .child(ToggleRow::new("hours-on", 411, t("Descargar solo en un horario"), hours_on).hint(t("Fuera de ese horario la cola espera sola. Útil para bajar de noche.")).on_toggle(move |on, _, cx| m11.update(cx, |m, cx| m.settings_hours(on.then_some((h_from, h_to)), cx))));
        if hours_on {
            let (ma, mb) = (cx.entity(), cx.entity());
            let hour_sel = |id: &str, tab: isize, label: &str, cur: u64| {
                let mut s = Select::new(SharedString::from(id.to_string()), tab, t(label));
                for h in 0..24 {
                    s = s.option(h.to_string(), format!("{h:02}:00"));
                }
                s.value(cur.to_string())
            };
            out = out.child(
                row()
                    .child(Label::new("hours-from-label", t("De")).size(tokens::FS_13))
                    .child(hour_sel("hours-from", 412, "Desde la hora", h_from).on_change(move |v, _, cx| {
                        let a: u64 = v.parse().unwrap_or(0);
                        ma.update(cx, |m, cx| m.settings_hours(Some((a, h_to)), cx))
                    }))
                    .child(Label::new("hours-to-label", t("a")).size(tokens::FS_13))
                    .child(hour_sel("hours-to", 413, "Hasta la hora", h_to).on_change(move |v, _, cx| {
                        let b: u64 = v.parse().unwrap_or(0);
                        mb.update(cx, |m, cx| m.settings_hours(Some((h_from, b)), cx))
                    })),
            );
            if h_from == h_to {
                out = out.child(hint("hours-same", t("Desde y hasta la misma hora: descarga todo el día.")));
            }
        }
        out.into_any_element()
    }

    fn settings_media_option(&mut self, key: &str, value: Value, cx: &mut Context<Self>) {
        self.did(format!("descargas {key}={value}"));
        self.dl_do("media_set_option", json!({"key": key, "value": value}), |m, r, cx| {
            match r {
                Ok(v) if v.get("ok").and_then(Value::as_bool) == Some(false) => {
                    if let Some(s) = m.settings.as_mut() {
                        s.note = Some(t(v.get("error").and_then(Value::as_str).unwrap_or("No se pudo.")));
                    }
                }
                Err(e) => {
                    if let Some(s) = m.settings.as_mut() {
                        s.note = Some(t(&e));
                    }
                }
                _ => {}
            }
            m.settings_section_reload(cx);
        }, cx);
    }

    fn settings_hours(&mut self, hours: Option<(u64, u64)>, cx: &mut Context<Self>) {
        // `set_hours(enabled, start, end)`: off keeps the hours it had, for the next time
        let (a, b) = hours.unwrap_or_else(|| self.settings_hours_now());
        let params = json!({"enabled": hours.is_some(), "start": a, "end": b});
        self.did(format!("horario {params}"));
        // drawn at once (C960): the switch and the hours don't wait for the engine's answer, so a
        // second click meanwhile reads what the first one did, not the old value
        if let Some(s) = self.settings.as_mut() {
            let media = s.media.get_or_insert_with(|| json!({}));
            if media.is_object() {
                media["hours"] = json!({"enabled": hours.is_some(), "from": a, "to": b});
            }
        }
        cx.notify();
        self.dl_do("set_hours", params, |m, _, cx| m.settings_section_reload(cx), cx);
    }

    /// The hours saved now (`from`, `to`), whether on or off.
    fn settings_hours_now(&self) -> (u64, u64) {
        let h = self.settings.as_ref().and_then(|s| s.media.as_ref()).and_then(|m| m.get("hours")).cloned().unwrap_or(Value::Null);
        (h.get("from").and_then(Value::as_u64).unwrap_or(1), h.get("to").and_then(Value::as_u64).unwrap_or(8))
    }

    fn settings_section_reload(&mut self, cx: &mut Context<Self>) {
        self.dl_do("media_settings", json!({}), |m, r, cx| {
            if let (Some(s), Ok(v)) = (m.settings.as_mut(), r) {
                s.media = Some(v);
            }
            cx.notify();
        }, cx);
    }

    /// «Presets…» / «Herramientas»: their dialogs over Configuración, which stays open under them
    /// (the web's `#preset-dialog` / `#tools-dialog` over `#settings-dialog`, B13 QA C738).
    fn settings_to_hub(&mut self, panel: &'static str, cx: &mut Context<Self>) {
        self.did(format!("abre {panel} sobre Configuración"));
        // the hub's state holds them (not its last section: that stays the user's)
        self.hub = Some(super::dl_view::Hub::new("link".into(), None));
        self.hub_panel(Some(panel), cx);
    }

    // ------------------------------------------------------------------ Cuentas

    fn set_accounts(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let s = self.settings.as_ref().expect("open");
        let vault = s.vault.clone().unwrap_or(json!({}));
        let v = vault.get("vault").cloned().unwrap_or(json!({}));
        let has = v.get("exists").and_then(Value::as_bool).unwrap_or(false);
        let unreadable = v.get("unreadable").and_then(Value::as_bool).unwrap_or(false);
        let session = v.get("youtube_session").and_then(Value::as_bool).unwrap_or(false);
        let expired = v.get("expired").and_then(Value::as_bool).unwrap_or(false);
        let original = vault.get("imported_from").and_then(Value::as_str).unwrap_or("").to_string();
        // the cookies.txt files presets point at, in plain text (`renderCookiesVault`)
        let plain: Vec<String> = vault.get("files").and_then(Value::as_array).into_iter().flatten().filter(|f| f.get("exists").and_then(Value::as_bool) == Some(true)).filter_map(|f| f.get("file").and_then(Value::as_str).map(str::to_string)).collect();
        let until = v.get("expires").and_then(Value::as_i64).filter(|x| *x > 0).and_then(|secs| {
            let fmt = if bakin_core::i18n::lang() == bakin_core::i18n::Lang::Es { "%-d/%-m/%Y" } else { "%-m/%-d/%Y" };
            chrono::DateTime::from_timestamp(secs, 0).map(|d| bakin_core::i18n::tr_vars(" hasta el {x}", &[("x", &d.with_timezone(&chrono::Local).format(fmt))]))
        }).unwrap_or_default();
        let status: SharedString = if unreadable {
            t("No se pudieron leer las cookies guardadas (¿otro usuario de Windows?). Impórtalas de nuevo.")
        } else if has {
            if session && !expired {
                bakin_core::i18n::tr_vars("Guardadas en Bakin, cifradas · sesión de YouTube válida{until}.", &[("until", &until)]).into()
            } else {
                t("Guardadas en Bakin, pero la sesión de YouTube venció: importa unas nuevas.")
            }
        } else if !plain.is_empty() {
            bakin_core::i18n::tr_vars("Tus presets usan {x}, en texto plano: pásalo a Bakin y bórralo.", &[("x", &plain.join(", "))]).into()
        } else {
            t("No hay cookies guardadas.")
        };
        let acc = s.wh_account.clone().unwrap_or(Value::Null);
        let key_saved = acc.get("key").and_then(Value::as_bool).unwrap_or(false);
        let acc_user = acc.get("user").and_then(Value::as_str).is_some_and(|u| !u.is_empty());
        let wh_status: SharedString = match acc.get("error").and_then(Value::as_str) {
            Some(e) => e.to_string().into(),
            None if key_saved && acc_user => t("Clave guardada en Windows: tus colecciones aparecen en «Descargar › Fondos de Wallhaven»."),
            None if key_saved => t("Clave guardada. Escribe tu usuario para ver tus colecciones."),
            None => t("Sin clave: solo lo público."),
        };
        let user = s.wh_user.clone().expect("built");
        let key = s.wh_key.clone().expect("built");
        let reveal = s.wh_reveal;
        let (m1, m2, m3, m4, m5, m6, m7, m8) = (cx.entity(), cx.entity(), cx.entity(), cx.entity(), cx.entity(), cx.entity(), cx.entity(), cx.entity());
        let mut out = div()
            .flex()
            .flex_col()
            .gap(px(tokens::SP_12))
            .child(h3_top("h-cookies", t("YouTube (cookies)")))
            .child(hint("cv-hint", t("Para tus «Me gusta» y lo privado. Bakin las guarda cifradas con tu usuario de Windows: en otra PC o con otro usuario no se pueden leer, y nunca se muestran.")))
            // `.cookies-vault`: 14 px, the ink
            .child(para("cv-status", status, false, tokens::FS_14));
        let mut r = compact_row();
        if plain.len() == 1 && !has {
            r = r.child(Chip::new("cv-import", 419, t("Pasar a Bakin")).compact(true).on_click(move |_, _, cx| m7.update(cx, |m, cx| m.settings_cookies_do("cookies_import", json!({"path": ""}), cx))));
        }
        r = r.child(Chip::new("cv-pick", 420, t("Importar un cookies.txt…")).compact(true).on_click(move |_, _, cx| {
            let rx = cx.prompt_for_paths(gpui::PathPromptOptions { files: true, directories: false, multiple: false, prompt: Some(t("Importar un cookies.txt")) });
            // a test copy never opens Windows' file dialog
            if crate::window::is_test_copy() {
                return;
            }
            let me = m1.clone();
            cx.spawn(async move |cx| {
                if let Ok(Ok(Some(paths))) = rx.await {
                    if let Some(p) = paths.into_iter().next() {
                        let _ = me.update(cx, |m, cx| m.settings_cookies_do("cookies_import", json!({"path": p.display().to_string()}), cx));
                    }
                }
            })
            .detach();
        }));
        if has && !original.is_empty() {
            r = r.child(Chip::new("cv-delete-file", 421, t("Borrar el archivo original")).compact(true).title(original.clone()).on_click(move |_, _, cx| m2.update(cx, |m, cx| m.settings_cookies_do("cookies_delete_original", json!({}), cx))));
        }
        if has {
            r = r.child(Chip::new("cv-forget", 422, t("Quitar de Bakin")).compact(true).on_click(move |_, _, cx| m3.update(cx, |m, cx| m.settings_cookies_do("cookies_forget", json!({}), cx))));
        }
        out = out
            .child(r)
            .child(hint("cv-extension-hint", t("Lo más fácil, sin exportar nada: con la extensión de Bakin en tu navegador, clic derecho en su ícono › «Darle a Bakin mi sesión de YouTube».")))
            .child(compact_row().child(Chip::new("cv-extension", 425, t("Instalar la extensión…")).compact(true).on_click(move |_, _, cx| m8.update(cx, |m, cx| m.open_extension(cx)))))
            .child(h3("h-wallhaven", "Wallhaven"))
            .child(hint("wh-hint", t("Opcional: con tu clave de API ves y sigues tus colecciones de Wallhaven, también las privadas. Se copia de wallhaven.cc › Settings › Account. Se guarda en el Administrador de credenciales de Windows, nunca en un archivo.")))
            .child(
                // `.row.wh-account`: the two fields share the room (at least 9rem each), the buttons after
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(tokens::SP_8))
                    .child(div().flex_grow(1.0).flex_basis(px(160.)).min_w(px(144.)).child(TextField::new("wh-user", 423, t("Tu usuario de Wallhaven"), &user)))
                    .child(div().flex_grow(1.0).flex_basis(px(160.)).min_w(px(144.)).child(PasswordField::new("wh-key", 424, t("Clave de API de Wallhaven"), &key).revealed(reveal).on_reveal(move |on, _, cx| {
                        m4.update(cx, |m, cx| {
                            if let Some(s) = m.settings.as_mut() {
                                s.wh_reveal = on;
                            }
                            cx.notify();
                        })
                    })))
                    .child(Chip::new("wh-key-save", 426, t("Guardar")).on_click(move |_, window, cx| m5.update(cx, |m, cx| m.settings_wallhaven_save(window, cx))))
                    .when(key_saved, |d| {
                        d.child(Chip::new("wh-key-clear", 427, t("Quitar la clave")).on_click(move |_, _, cx| {
                            m6.update(cx, |m, cx| {
                                m.dl_do("wallhaven_account_clear", json!({}), |m, r, cx| {
                                    match r {
                                        Ok(_) => m.settings_wallhaven_account(cx),
                                        Err(e) => m.show_toast(t(&e), cx),
                                    }
                                    cx.notify();
                                }, cx)
                            })
                        }))
                    }),
            )
            .child(hint("wh-key-status", wh_status));
        out.into_any_element()
    }

    // ------------------------------------------------------------------ En tu casa

    fn set_home(&mut self, cx: &mut Context<Self>) -> AnyElement {
        // settings_backup.rs: the switch, the QR, the code and what can go wrong
        self.home_block(cx)
    }

    // ------------------------------------------------------------------ Consumo

    fn set_usage(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let s = self.settings.as_ref().expect("open");
        let usage = s.usage.clone();
        let total: f64 = usage.iter().map(|(_, mb)| mb).sum();
        let comma = bakin_core::i18n::lang() == bakin_core::i18n::Lang::Es;
        let log = bakin_core::settings::human_size(s.log_size, comma);
        let (m1, m2) = (cx.entity(), cx.entity());
        // `.usage-list li`: 8/12 of padding, radius 12, `--c-fill-1`, 14 px, the number bold
        let mut list = div().flex().flex_col().gap(px(tokens::SP_4));
        for (i, (what, mb)) in usage.iter().enumerate() {
            list = list.child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(tokens::SP_12))
                    .px(px(tokens::SP_12))
                    .py(px(tokens::SP_8))
                    .rounded(px(tokens::R_12))
                    .bg(color(tokens::C_FILL_1))
                    .child(Label::new(format!("usage-{i}"), t(what)).size(tokens::FS_14))
                    .child(div().font_features(crate::bakin::tabular()).child(Label::new(format!("usage-{i}-mb"), format!("{mb:.0} MB")).size(tokens::FS_14).weight(FontWeight::BOLD))),
            );
        }
        div()
            .flex()
            .flex_col()
            .gap(px(tokens::SP_12))
            .child(lead("usage-lead", t("Todo lo que Bakin tiene abierto ahora, contado como el Administrador de tareas.")))
            // `.usage-total`: 32 px semibold and «en total» muted, on one baseline
            .child(
                div()
                    .flex()
                    .items_baseline()
                    .gap(px(tokens::SP_8))
                    .child(div().font_features(crate::bakin::tabular()).child(Label::new("usage-total", if usage.is_empty() { "…".to_string() } else { format!("{total:.0} MB") }).size(tokens::FS_32).weight(FontWeight::SEMIBOLD)))
                    .child(Label::new("usage-total-what", t("en total")).size(tokens::FS_13).muted()),
            )
            .child(list)
            .child(hint("usage-hint", t("Con la ventana cerrada y nada por bajar, Bakin es un solo proceso: el reproductor. El motor de descargas y la ventana aparecen aparte en el Administrador de tareas solo mientras existen, y vuelven solos cuando hacen falta.")))
            .child(compact_row().child(Chip::new("usage-refresh", 440, t("Volver a medir")).compact(true).on_click(move |_, _, cx| m1.update(cx, |m, cx| m.settings_measure(cx)))))
            .child(h3("h-log", t("Registro de actividad")))
            .child(
                // `.settings-row`: the size and what it is, «Abrir carpeta» at the right
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(tokens::SP_16))
                    .child(div().flex_1().min_w(px(0.)).flex().flex_col().gap(px(tokens::SP_2)).child(Label::new("log-size", log).size(tokens::FS_16).weight(FontWeight::SEMIBOLD)).child(hint("log-hint", t("Lo que hace Bakin, sin secretos. Se recorta solo: nunca pasa de unos 8 MB."))))
                    .child(Chip::new("log-open", 441, t("Abrir carpeta")).on_click(move |_, _, cx| {
                        m2.update(cx, |m, _| {
                            let p = m.host.data_dir().join("logs");
                            m.host.open_folder(&p);
                        })
                    })),
            )
            .into_any_element()
    }

    // ------------------------------------------------------------------ ¿Mover tus descargas?

    fn render_move_ask(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let a = self.settings.as_ref()?.move_ask.clone()?;
        let (m1, m2, m3) = (cx.entity(), cx.entity(), cx.entity());
        let to = a.to.clone();
        Some(
            div()
                .id("move-dialog")
                .flex()
                .flex_col()
                .gap(px(tokens::SP_8))
                .p(px(tokens::SP_12))
                .rounded(px(tokens::R_16))
                .bg(color(tokens::C_FILL_2))
                .border_1()
                .border_color(color(tokens::C_LINE))
                .relative()
                .child(registry::overlay(Meta::new("move-dialog", Role::Region)))
                .child(Label::new("move-title", t("¿Mover tus descargas?")).weight(FontWeight::SEMIBOLD))
                .child(para("move-summary", bakin_core::i18n::tr_vars("En la carpeta de ahora hay {n} carpetas de Bakin: {names}.", &[("n", &a.folders.len()), ("names", &a.folders.join(", "))]), false, tokens::FS_13))
                // Windows separators, however the folder was typed (B13 final d: «C:/b13/Otra»)
                .child(hint("move-from", format!("{} {}", t("Ahora"), a.from.display().to_string().replace('/', "\\"))))
                .child(hint("move-to", format!("{} {}", t("Nueva"), a.to.display().to_string().replace('/', "\\"))))
                .child(hint("move-hint", t("Solo se mueven las carpetas que hizo Bakin; lo demás de esa carpeta queda donde está. Entre discos distintos cada foto se copia y se comprueba antes de borrar el original. Puedes deshacerlo después.")))
                .child(
                    row()
                        .justify_end()
                        .child(Chip::new("move-cancel", 450, t("Cancelar")).on_click(move |_, _, cx| {
                            m1.update(cx, |m, cx| {
                                if let Some(s) = m.settings.as_mut() {
                                    s.move_ask = None;
                                }
                                cx.notify();
                            })
                        }))
                        .child(Chip::new("move-switch", 451, t("Solo cambiar la carpeta")).on_click(move |_, _, cx| m2.update(cx, |m, cx| m.settings_switch_out_dir(&to, cx))))
                        .child(Button::new("move-go", 452, t("Mover descargas")).primary(true).on_click(move |_, _, cx| m3.update(cx, |m, cx| m.settings_move(false, cx)))),
                )
                .into_any_element(),
        )
    }
}


