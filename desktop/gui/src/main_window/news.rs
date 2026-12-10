//! P10 (PLAN-1.0 α7; PAR §19, §24.3): «Novedades de esta versión», the update's dialog behind the
//! top bar's pill, and «Extensión del navegador…». What each is for:
//!
//! * **Novedades**: after an update, what changed, once — the user didn't ask for it, so it opens
//!   only after an update (never on a first run, never twice) and Esc closes it; the version next
//!   to the brand opens it again any time.
//! * **The update**: never by itself and never in the middle of something. The dialog says what
//!   comes, what it costs (the music stops a few seconds; a download in course makes it wait) and
//!   offers «al salir» instead of now. A failed check or an installer-only version says so with a
//!   way forward instead of a dead button.
//! * **The extension**: the steps, the folder, the bookmarklet, and whether the browsers would
//!   reach *this* Bakin. When another Bakin holds the extension, it says which and offers to use
//!   this one (the user decides; a test copy only writes a fake, never the registry).
//!
//! The data comes from the app through `crate::system` (`info("update")`, `extension_status`).

use std::cell::RefCell;

use gpui::{div, prelude::*, px, AnyElement, ClipboardItem, Context, FontWeight, SharedString};
use serde_json::{json, Value};

use super::{t, MainWindow, Pending};
use crate::components::{Button, Chip, CodeInline, Dialog, InputGroup, Label, ScrollArea, ToggleRow};
use crate::registry::{self, Meta, Role};
use crate::{color, tokens};

/// `ui-state.json`: the version whose Novedades were seen.
pub const PREF_NEWS_SEEN: &str = "news.seen";
/// The same, as the 0.x web app kept it (`bakin.seenVersion`, handed over without its prefix).
pub const PREF_WEB_SEEN: &str = "seenVersion";

const CHANGELOG: &str = include_str!("../../../ui/changelog.json");

const BOOKMARKLET: &str = "javascript:location.href='bakin://download?url='+encodeURIComponent(location.href)";

thread_local! {
    /// The version Bakin updated from (what Novedades shows starts after it).
    static NEWS_FROM: RefCell<Option<String>> = const { RefCell::new(None) };
    /// `extension_status` when the dialog opened (or after «Usar este Bakin»).
    static EXT: RefCell<Value> = const { RefCell::new(Value::Null) };
    /// The update dialog's last answer (a needed confirmation, an error).
    static UPDATE_NOTE: RefCell<Option<SharedString>> = const { RefCell::new(None) };
    /// «Sin extensión»'s field with the bookmarklet (`#ext-bookmarklet`).
    static BOOKMARKLET_FIELD: RefCell<Option<gpui::Entity<gpui_kit::component::input::InputState>>> = const { RefCell::new(None) };
}

fn ver(v: &str) -> Vec<u64> {
    v.trim_start_matches('v').split(['.', '-']).map(|p| p.parse().unwrap_or(0)).collect()
}

/// Every version in the changelog, newest first (Novedades opened by hand, like the web's).
pub fn all_entries() -> Vec<(String, String, Vec<String>)> {
    entries_all()
}

/// The changelog's entries to show: the ones newer than `from` (at most four), else the latest.
pub fn entries(from: Option<&str>) -> Vec<(String, String, Vec<String>)> {
    let all = entries_all();
    let newer: Vec<_> = match from {
        Some(f) => all.iter().filter(|e| ver(&e.0) > ver(f)).take(4).cloned().collect(),
        None => Vec::new(),
    };
    if newer.is_empty() {
        all.into_iter().take(1).collect()
    } else {
        newer
    }
}

fn entries_all() -> Vec<(String, String, Vec<String>)> {
    serde_json::from_str::<Value>(CHANGELOG)
        .ok()
        .and_then(|v| v.as_array().cloned())
        .unwrap_or_default()
        .iter()
        .filter_map(|e| {
            let items = e.get("items")?.as_array()?.iter().filter_map(|i| i.as_str().map(str::to_string)).collect();
            Some((e.get("version")?.as_str()?.to_string(), e.get("date").and_then(Value::as_str).unwrap_or("").to_string(), items))
        })
        .collect()
}

/// Whether Novedades opens at start: after an update (`from`), or when the version changed since
/// the last start (an installer run); never on a first run. A test copy only with `from` or
/// `BAKIN_NEWS=1`.
pub fn should_show(version: &str, from: Option<&str>, seen: Option<&str>, test_copy: bool, forced: bool) -> bool {
    if from.is_some() || forced {
        return true;
    }
    match seen {
        None => false,
        Some(s) => s != version && !test_copy,
    }
}

/// The version whose Novedades were seen last: the native window's, else the one the 0.x web app
/// handed over to ui-state.json (`seenVersion`): a 0.24 user's first 1.0 start is an update too.
pub fn seen_version(native: Option<String>, web: Option<&str>) -> Option<String> {
    native.or_else(|| web.filter(|v| !v.is_empty()).map(str::to_string))
}

impl MainWindow {
    /// After the window opened (the app calls it once).
    pub fn news_after_start(&mut self, version: &str, from: Option<&str>, cx: &mut Context<Self>) {
        let web = self.prefs.get(PREF_WEB_SEEN);
        let seen = seen_version(self.prefs.get(PREF_NEWS_SEEN), web.as_deref());
        let forced = std::env::var("BAKIN_NEWS").is_ok_and(|v| v == "1") && crate::window::is_test_copy();
        let show = should_show(version, from, seen.as_deref(), crate::window::is_test_copy(), forced);
        self.prefs.set(PREF_NEWS_SEEN, version);
        if show && !self.dialog_open() {
            NEWS_FROM.with(|n| *n.borrow_mut() = from.map(str::to_string).or(seen));
            self.open_pending(Pending::News, cx);
        }
    }

    /// «Extensión del navegador…» (Configuración › General, Cuentas › YouTube): one modal at a
    /// time, so it takes Configuración's place.
    pub fn open_extension(&mut self, cx: &mut Context<Self>) {
        let st = crate::system::call("extension_status", json!({}), cx).unwrap_or(Value::Null);
        EXT.with(|e| *e.borrow_mut() = st);
        self.settings = None;
        self.pending = None;
        self.open_pending(Pending::Extension, cx);
    }

    fn close_p10(&mut self, cx: &mut Context<Self>) {
        self.pending = None;
        UPDATE_NOTE.with(|n| *n.borrow_mut() = None);
        cx.notify();
    }

    /// Novedades, the update and the extension; None for the other pending dialogs.
    pub(super) fn render_p10(&mut self, p: &Pending, window: &mut gpui::Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        match p {
            Pending::News => Some(self.render_news(window, cx)),
            Pending::Update(v) => Some(self.render_update(v.clone(), cx)),
            Pending::Extension => Some(self.render_extension(window, cx)),
            _ => None,
        }
    }

    /// `#news-dialog` (34rem): «Tienes Bakin …», the changelog (`.changelog`: each version's
    /// heading 13 px muted, its items a 14 px list that wraps) scrolling inside, «Buscar
    /// actualizaciones» and «Cerrar». After an update, what's new since; opened by hand, all of it.
    fn render_news(&mut self, window: &mut gpui::Window, cx: &mut Context<Self>) -> AnyElement {
        let from = NEWS_FROM.with(|n| n.borrow().clone());
        let shown = if from.is_some() { entries(from.as_deref()) } else { all_entries() };
        let vh = f32::from(window.viewport_size().height);
        let mut list = div().flex().flex_col().gap(px(tokens::SP_12)).pr(px(tokens::SP_4));
        for (i, (v, date, items)) in shown.into_iter().enumerate() {
            let head = if date.is_empty() { v.clone() } else { format!("{v} · {date}") };
            let mut sec = div().flex().flex_col().gap(px(tokens::SP_4)).child(Label::new(format!("news-v-{i}"), head).size(tokens::FS_13).weight(FontWeight::SEMIBOLD).muted());
            let mut ul = div().flex().flex_col().gap(px(tokens::SP_4)).pl(px(tokens::SP_16)).text_size(px(tokens::FS_14)).line_height(px(20.)).text_color(color(tokens::GM_INK));
            for (j, it) in items.iter().enumerate() {
                ul = ul.child(
                    div()
                        .relative()
                        .flex()
                        .gap(px(tokens::SP_8))
                        .child(div().flex_none().ml(px(-12.)).text_color(color(tokens::GM_INK_MUTED)).child("•"))
                        .child(div().flex_1().min_w(px(0.)).child(bakin_core::i18n::tr(it).into_owned()))
                        .child(registry::overlay(Meta::new(format!("news-{i}-{j}"), Role::Label))),
                );
            }
            sec = sec.child(ul);
            list = list.child(sec);
        }
        let version = self.status.version();
        let (c1, c2, chk) = (cx.entity(), cx.entity(), cx.entity());
        Dialog::new("news-dialog", t("Novedades"))
            .width(544.)
            .body(Label::new("news-meta", bakin_core::i18n::tr_vars("Tienes Bakin {appVersion}.", &[("appVersion", &version.trim_start_matches('v'))])).size(tokens::FS_12).muted())
            // a plain scroll: ScrollArea follows the focus, and the dialog's first stop («Cerrar», under
            // the list) would scroll the newest version out of sight
            .body(div().id("news-list").max_h(px((vh * 0.46).max(160.))).overflow_y_scroll().child(list))
            .button(Chip::new("btn-check-update", 2, t("Buscar actualizaciones")).plain(true).on_click(move |_, _, cx| {
                let st = crate::system::call("update_check", json!({}), cx);
                chk.update(cx, |m, cx| {
                    match st {
                        Ok(st) => {
                            crate::system::set_info("update", st.clone(), cx);
                            match (st.get("state").and_then(Value::as_str), st.get("version").and_then(Value::as_str)) {
                                (Some("ready" | "installer_only"), Some(v)) => {
                                    m.pending = None;
                                    m.open_pending(Pending::Update(v.to_string().into()), cx);
                                }
                                (Some("failed"), _) => m.show_toast(t(st.get("message").and_then(Value::as_str).unwrap_or("No se pudo.")), cx),
                                (Some("up_to_date"), _) => m.show_toast(SharedString::from(bakin_core::i18n::tr_vars("Bakin {appVersion} es la última versión.", &[("appVersion", &version.trim_start_matches('v'))])), cx),
                                _ => m.show_toast(t("Buscando actualizaciones…"), cx),
                            }
                        }
                        Err(e) => m.show_toast(t(&e), cx),
                    }
                    cx.notify();
                })
            }))
            .button(Button::new("news-close", 1, t("Cerrar")).primary(true).on_click(move |_, _, cx| c1.update(cx, |m, cx| m.close_p10(cx))))
            .on_cancel(move |_, cx| c2.update(cx, |m, cx| m.close_p10(cx)))
            .into_any_element()
    }

    fn render_update(&mut self, v: SharedString, cx: &mut Context<Self>) -> AnyElement {
        let st = crate::system::info("update", cx).unwrap_or(Value::Null);
        let state = st.get("state").and_then(Value::as_str).unwrap_or("").to_string();
        let flag = |k: &str| st.get(k).and_then(Value::as_bool).unwrap_or(false);
        let (music, busy, at_quit) = (flag("music"), flag("busy"), flag("at_quit"));
        let mut d = Dialog::new("update-dialog", bakin_core::i18n::tr_vars("Actualizar a {version}", &[("version", &v)])).width(520.);
        let line = |id: &'static str, text: SharedString| Label::new(id, text).size(tokens::FS_13).wrap();
        match state.as_str() {
            "ready" | "" => {
                if let Some(notes) = st.get("notes").and_then(Value::as_str).filter(|n| !n.trim().is_empty()) {
                    let short: String = notes.chars().take(600).collect();
                    d = d.body(div().id("update-notes").max_h(px(200.)).overflow_y_scroll().child(line("update-notes-text", short.into())));
                }
                d = d.body(line("update-how", t("Bakin se cierra, se actualiza y vuelve a abrir solo, donde estabas.")));
                if music {
                    d = d.body(line("update-music", t("La música se corta unos segundos y sigue donde estaba.")));
                }
                if busy {
                    d = d.body(Label::new("update-busy", t("Hay una descarga en curso: espera a que termine, o elige «Al salir de Bakin».")).size(tokens::FS_13).muted().wrap());
                }
            }
            "downloading" => d = d.body(line("update-downloading", t("Bajando la actualización en segundo plano…"))),
            "installer_only" | "failed" => {
                let msg = st.get("message").and_then(Value::as_str).unwrap_or("").to_string();
                d = d.body(line("update-message", t(&msg)));
            }
            _ => d = d.body(line("update-none", t("No hay ninguna actualización lista."))),
        }
        if let Some(n) = UPDATE_NOTE.with(|n| n.borrow().clone()) {
            d = d.body(Label::new("update-note", n).size(tokens::FS_13).muted().wrap());
        }
        let q = cx.entity();
        // the system layer reads the window (is music playing?): called outside its update
        d = d.body(ToggleRow::new("update-at-quit", 3, t("Al salir de Bakin"), at_quit).hint(t("Se instala sola la próxima vez que salgas de Bakin.")).on_toggle(move |on, _, cx| {
            if let Ok(st) = crate::system::call("update_settings", json!({ "at_quit": on }), cx) {
                crate::system::set_info("update", st, cx);
            }
            q.update(cx, |m, cx| {
                m.did(format!("actualizar al salir {on}"));
                cx.notify();
            })
        }));
        let (c1, c2, go) = (cx.entity(), cx.entity(), cx.entity());
        d = d.button(Button::new("update-later", 1, t("Más tarde")).on_click(move |_, _, cx| c1.update(cx, |m, cx| m.close_p10(cx))));
        if state == "failed" {
            d = d.button(Button::new("update-check", 2, t("Buscar de nuevo")).primary(true).on_click(move |_, _, cx| {
                if let Ok(st) = crate::system::call("update_check", json!({}), cx) {
                    crate::system::set_info("update", st, cx);
                }
                go.update(cx, |_, cx| cx.notify())
            }));
        } else if state == "ready" || state.is_empty() {
            d = d.button(Button::new("update-now", 2, t("Actualizar ahora")).primary(true).disabled(busy).on_click(move |_, _, cx| {
                // the dialog already said the music stops: this click is the user's OK to it
                let r = crate::system::call("update_install", json!({ "confirm_music": true }), cx);
                go.update(cx, |m, cx| {
                    let note: Option<SharedString> = match r {
                        Ok(v) => v.get("message").and_then(Value::as_str).map(|s| s.to_string().into()),
                        Err(e) => Some(e.into()),
                    };
                    UPDATE_NOTE.with(|n| *n.borrow_mut() = note);
                    m.did("actualizar ahora".to_string());
                    cx.notify();
                })
            }));
        }
        d.on_cancel(move |_, cx| c2.update(cx, |m, cx| m.close_p10(cx))).into_any_element()
    }

    /// `#extension-dialog` (36rem, `.dialog-form`): the lead, the session hint, the steps for
    /// Brave/Chrome/Edge with their buttons, Firefox, the bookmarklet in a read-only field with
    /// «Copiar», and (native) whether the browsers reach this Bakin with «Usar este Bakin».
    fn render_extension(&mut self, window: &mut gpui::Window, cx: &mut Context<Self>) -> AnyElement {
        let st = EXT.with(|e| e.borrow().clone());
        let state = st.get("state").and_then(Value::as_str).unwrap_or("none").to_string();
        let folder = self.host.extension_folder();
        let status: SharedString = match state.as_str() {
            "ok" => t("La extensión ya puede hablar con este Bakin."),
            "other" => bakin_core::i18n::tr_vars("La extensión hoy le habla a otro Bakin ({path}). Si usas este, tócale «Usar este Bakin».", &[("path", &st.get("path").and_then(Value::as_str).unwrap_or(""))]).into(),
            _ => t("Los navegadores todavía no conocen a este Bakin: tócale «Usar este Bakin» para que la extensión le pase tus enlaces y tu sesión de YouTube."),
        };
        let bm = BOOKMARKLET_FIELD.with(|f| f.borrow().clone()).unwrap_or_else(|| {
            let e = cx.new(|cx| {
                let mut s = gpui_kit::component::input::InputState::new(window, cx);
                s.set_value(BOOKMARKLET, window, cx);
                s
            });
            BOOKMARKLET_FIELD.with(|f| *f.borrow_mut() = Some(e.clone()));
            e
        });
        let (c1, c2, open, copy_url, copy_bm, reg) = (cx.entity(), cx.entity(), cx.entity(), cx.entity(), cx.entity(), cx.entity());
        let form = div()
            .flex()
            .flex_col()
            .gap(px(tokens::SP_16))
            .child(rich_line("ext-lead", vec![Seg::Text(t("Agrega un botón y la opción de clic derecho «Descargar con Bakin» en tu navegador. La extensión solo pasa la dirección que eliges; Bakin siempre te pide confirmar antes de bajar.").into())], tokens::FS_14, false))
            .child(rich_line("ext-session", vec![Seg::Text(t("Con clic derecho en su ícono, «Darle a Bakin mi sesión de YouTube» le pasa tus cookies de YouTube a Bakin, en esta PC, sin exportar nada (para tus «Me gusta» y lo que pide cuenta). Si ya la tenías, tócale «Recargar» en la página de extensiones después de actualizar Bakin.").into())], tokens::FS_12, true))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(tokens::SP_6))
                    .child(dialog_h3("ext-h-chromium", t("Brave, Chrome o Edge")))
                    .child(
                        // `ol.steps-plain`: 14 px, 6 px apart, numbered
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(tokens::SP_6))
                            .child(step(1, "ext-step-1", vec![Seg::Text(t("Abre").into()), Seg::Code("brave://extensions"), Seg::Text(t("(o").into()), Seg::Code("chrome://extensions"), Seg::Text(",".into()), Seg::Code("edge://extensions"), Seg::Text(t(") en una pestaña.").into())]))
                            .child(step(2, "ext-step-2", vec![Seg::Text(t("Activa el").into()), Seg::Bold(t("Modo de desarrollador").into()), Seg::Text(".".into())]))
                            .child(step(3, "ext-step-3", vec![Seg::Text(t("Toca").into()), Seg::Bold(t("Cargar extensión sin empaquetar").into()), Seg::Text(t("y elige la carpeta de la extensión.").into())])),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(tokens::SP_4))
                    .child(Chip::new("ext-open", 2, t("Abrir la carpeta de la extensión")).primary(true).compact(true).disabled(folder.is_none()).on_click(move |_, _, cx| {
                        open.update(cx, |m, cx| {
                            if let Some(p) = m.host.extension_folder() {
                                m.host.open_folder(&p);
                                m.did("abre la carpeta de la extensión".to_string());
                            }
                            cx.notify();
                        })
                    }))
                    .child(Chip::new("ext-copy-url", 3, t("Copiar brave://extensions")).plain(true).compact(true).on_click(move |_, _, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string("brave://extensions".into()));
                        copy_url.update(cx, |m, cx| m.show_toast(t("Copiado: brave://extensions"), cx));
                    })),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(tokens::SP_6))
                    .child(dialog_h3("ext-h-firefox", t("Firefox")))
                    .child(rich_line("ext-firefox", vec![Seg::Text(t("Abre").into()), Seg::Code("about:debugging#/runtime/this-firefox"), Seg::Text(t(", toca «Cargar complemento temporal» y elige").into()), Seg::Code("manifest.json"), Seg::Text(t("de esa carpeta. Firefox lo quita al cerrarse, salvo que la extensión se publique firmada.").into())], tokens::FS_12, true)),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(tokens::SP_6))
                    .child(dialog_h3("ext-h-none", t("Sin extensión")))
                    .child(rich_line("ext-bm-hint", vec![Seg::Text(t("Guarda este marcador y tócalo en la página que quieras bajar:").into())], tokens::FS_12, true)),
            )
            .child(InputGroup::new("ext-bookmarklet", 4, t("Marcador"), &bm).trailing_room(96.).trailing(Chip::new("ext-copy-bm", 5, t("Copiar")).plain(true).on_click(move |_, _, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(BOOKMARKLET.into()));
                copy_bm.update(cx, |m, cx| m.show_toast(t("Marcador copiado: guárdalo en la barra de marcadores."), cx));
            })))
            .child(rich_line("ext-bm-first", vec![Seg::Text(t("La primera vez el navegador pregunta si abrir Bakin: puedes marcar que lo recuerde.").into())], tokens::FS_12, true))
            // native: whether the browsers reach this Bakin (β part 2)
            .child(rich_line("ext-status", vec![Seg::Text(status.to_string())], tokens::FS_13, true));
        // the buttons stay under the scrolling part, always in sight (a short window scrolls only the text)
        let mut actions: Vec<AnyElement> = Vec::new();
        if state != "ok" {
            actions.push(Chip::new("ext-register", 6, t("Usar este Bakin")).on_click(move |_, _, cx| {
                reg.update(cx, |m, cx| {
                    match crate::system::call("extension_register", json!({}), cx) {
                        Ok(v) => EXT.with(|e| *e.borrow_mut() = v.get("status").cloned().unwrap_or(Value::Null)),
                        Err(e) => m.show_toast(t(&e), cx),
                    }
                    m.did("extensión: usar este Bakin".to_string());
                    cx.notify();
                })
            }).into_any_element());
        }
        actions.push(Chip::new("ext-close", 7, t("Cerrar")).plain(true).on_click(move |_, _, cx| c1.update(cx, |m, cx| m.close_p10(cx))).into_any_element());
        let vh = f32::from(window.viewport_size().height);
        let top = (vh * 0.08).clamp(tokens::SP_16, 72.0);
        let mut d = Dialog::new("extension-dialog", t("Extensión «Descargar con Bakin»"))
            .width(576.)
            // `max-height: calc(100dvh - 2 × top)`: what doesn't fit scrolls inside
            .body(ScrollArea::new("extension-scroll").max_h(px((vh - 2.0 * top - 140.0).max(160.))).child(div().pr(px(tokens::SP_4)).child(form)));
        for a in actions {
            d = d.button(a);
        }
        d.on_cancel(move |_, cx| c2.update(cx, |m, cx| m.close_p10(cx)))
            .into_any_element()
    }
}

/// A piece of a line with inline code or bold words.
enum Seg {
    Text(String),
    Code(&'static str),
    Bold(String),
}

/// A paragraph made of words, code (`.gm-code-inline`) and bold words that wraps word by word
/// (GPUI has no inline boxes: each word is its own box in a wrapping row).
fn rich_line(id: &'static str, segs: Vec<Seg>, size: f32, muted: bool) -> AnyElement {
    let line = (size * 1.45).round();
    let mut row = div()
        .id(id)
        .relative()
        .flex()
        .flex_wrap()
        .items_center()
        .min_w(px(0.))
        .gap_x(px((size * 0.28).round()))
        .gap_y(px(2.))
        .text_size(px(size))
        .line_height(px(line))
        .text_color(color(if muted { tokens::GM_INK_MUTED } else { tokens::GM_INK }));
    let mut all = String::new();
    for (i, s) in segs.into_iter().enumerate() {
        match s {
            Seg::Text(text) => {
                for (k, w) in text.split_whitespace().enumerate() {
                    // a lone «.» right after bold words sticks to them, as in a sentence
                    let glued = k == 0 && i > 0 && !text.starts_with(' ') && w.chars().all(|c| matches!(c, '.' | ',' | ':' | ';'));
                    row = row.child(div().when(glued, |d| d.ml(px(-(size * 0.28).round()))).child(w.to_string()));
                }
                all.push_str(&text);
            }
            Seg::Bold(text) => {
                for w in text.split_whitespace() {
                    row = row.child(div().font_weight(FontWeight::SEMIBOLD).text_color(color(tokens::GM_INK)).child(w.to_string()));
                }
                all.push_str(&text);
            }
            Seg::Code(c) => {
                row = row.child(CodeInline::new(format!("{id}-code-{i}"), c).size(size));
                all.push_str(c);
            }
        }
        all.push(' ');
    }
    row.child(registry::overlay(Meta::new(id, Role::Label).label(all.trim().to_string()))).into_any_element()
}

/// One step of `ol.steps-plain`: its number, then the line.
fn step(n: usize, id: &'static str, segs: Vec<Seg>) -> AnyElement {
    div()
        .flex()
        .gap(px(tokens::SP_6))
        .pl(px(tokens::SP_8))
        .text_size(px(tokens::FS_14))
        .line_height(px(20.))
        .text_color(color(tokens::GM_INK))
        .child(div().flex_none().w(px(12.)).child(format!("{n}.")))
        .child(div().flex_1().min_w(px(0.)).child(rich_line(id, segs, tokens::FS_14, false)))
        .into_any_element()
}

/// `.dialog-form h3`: 12 px, semibold, capitals, muted.
fn dialog_h3(id: &'static str, text: SharedString) -> AnyElement {
    Label::new(id, text.to_uppercase()).size(tokens::FS_12).weight(FontWeight::SEMIBOLD).muted().into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn novedades_open_after_an_update_only() {
        assert!(should_show("1.0.0", Some("0.24.1"), None, false, false), "after an update");
        assert!(!should_show("1.0.0", None, None, false, false), "a first run gets the welcome instead");
        assert!(!should_show("1.0.0", None, Some("1.0.0"), false, false), "never twice");
        assert!(should_show("1.0.0", None, Some("0.24.1"), false, false), "a new version by the installer");
        assert!(!should_show("1.0.0", None, Some("0.24.1"), true, false), "a test copy only when asked");
    }

    /// QA C533: a 0.24 user's first start of the 1.0 (updated by the Tauri app's own updater, which
    /// starts the new Bakin without `--updated-from`): the version they last saw is the web's
    /// `seenVersion` (handed over to ui-state.json), so Novedades opens from it.
    #[test]
    fn a_024_user_gets_novedades_from_the_webs_seen_version() {
        assert_eq!(seen_version(None, Some("0.24.1")).as_deref(), Some("0.24.1"));
        assert_eq!(seen_version(Some("1.0.0".into()), Some("0.24.1")).as_deref(), Some("1.0.0"), "the native one wins once written");
        assert_eq!(seen_version(None, None), None, "a first run: the welcome instead");
        assert!(should_show("1.0.0", None, seen_version(None, Some("0.24.1")).as_deref(), false, false));
    }

    #[test]
    fn novedades_show_what_is_newer() {
        let latest = entries(None);
        assert_eq!(latest.len(), 1);
        assert!(!latest[0].2.is_empty());
        let since = entries(Some("0.23.0"));
        assert!(since.iter().all(|e| ver(&e.0) > ver("0.23.0")) && !since.is_empty());
        assert!(ver("0.24.1") > ver("0.9.4"));
    }
}
