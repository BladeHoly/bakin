//! The rest of the «Descargar» hub and Descargas' sidebar (PLAN-1.0 α6 D4, D5b, D5c; PAR §12, §13):
//!
//! * «Desde Spotify» row by row (`spRow` + `drawSpMatch`): each song as Spotify has it, what Bakin
//!   found on YouTube Music as the engine's `sp_track` events come, «revisar» / «ya la tienes»,
//!   «Otro…» to pick another result by hand («elegido a mano»), «Bajar (n)» with what's left today,
//!   «Importar CSV…» through Windows' picker.
//! * «Fondos de Wallhaven»: the search (words, order, «sketchy» opt-in, never NSFW), the justified
//!   grid with the thumbnails through the shell's disk cache, «Ya lo tienes», «Bajar (n)».
//! * Herramientas: each tool, installed where and its version, «Instalar lo que falta» /
//!   «Actualizar» / «Reinstalar todo» (Rust: the release's SHA-256, staging and renames),
//!   «Buscar actualizaciones», «Actualizar yt-dlp solo» and «Registro detallado».
//! * Presets: the whole editor of the web's `#preset-dialog` lives in dl_dialogs.rs (B13).
//! * Descargas' sidebar: the summary, «Configurar descargas…», «Herramientas» and «Seguidos» (each
//!   with what its last check brought, «Revisar», ✕; «Revisar todos ahora»).

use std::collections::HashMap;

use gpui::{div, prelude::*, px, AnyElement, Context, SharedString, Window};
use serde_json::{json, Value};

use super::{t, MainWindow};
use crate::bakin::spotify_row::{Match, SpotifyRow};
use crate::bakin::wallhaven_grid::{ratio, WallhavenGrid, WhItem};
use crate::components::{Badge, Button, Chip, IconButton, IconKind, Label, Menu, MenuItem, Meter, Select, TextField, Tone, ToggleRow};

/// `#wh-filters-btn`'s three lines.
const FILTER_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M4 6h16M7 12h10M10 18h4"/></svg>"##;
use crate::registry::{self, Meta, Role};
use crate::tokens;

/// A Spotify list being matched.
#[derive(Default)]
pub struct SpotifyList {
    pub name: String,
    pub count: usize,
    pub limited: bool,
    pub tracks: Vec<Value>,
    /// The engine's `sp_track` per song, by index.
    pub found: HashMap<usize, Value>,
    /// A result picked by hand: its index in [match, ...alternatives].
    pub picked: HashMap<usize, usize>,
    /// Ticks the user changed (otherwise: sure and not had).
    pub ticks: HashMap<usize, bool>,
    pub done: Option<Value>,
    /// How many `spotify_events` were read.
    pub seen: usize,
}

impl SpotifyList {
    fn options(&self, i: usize) -> Vec<Value> {
        let Some(r) = self.found.get(&i) else { return Vec::new() };
        let mut v: Vec<Value> = r.get("match").filter(|m| m.is_object()).cloned().into_iter().collect();
        v.extend(r.get("alternatives").and_then(Value::as_array).cloned().unwrap_or_default());
        v
    }
    /// What will be downloaded for row `i`, if anything.
    pub fn pick(&self, i: usize) -> Option<Value> {
        let opts = self.options(i);
        match self.picked.get(&i) {
            Some(&k) => opts.get(k).cloned(),
            None => self.found.get(&i).and_then(|r| r.get("match")).filter(|m| m.is_object()).cloned(),
        }
    }
    pub fn ticked(&self, i: usize) -> bool {
        if self.pick(i).is_none() {
            return false;
        }
        if let Some(&t) = self.ticks.get(&i) {
            return t;
        }
        let r = &self.found[&i];
        self.picked.contains_key(&i) || (r.get("verdict").and_then(Value::as_str) == Some("sure") && !r.get("match").and_then(|m| m.get("have")).and_then(Value::as_bool).unwrap_or(false))
    }
    pub fn chosen(&self) -> Vec<Value> {
        (0..self.tracks.len()).filter(|&i| self.ticked(i)).filter_map(|i| self.pick(i)).collect()
    }
}

/// The tools Herramientas lists (`bakin_core::tools::TOOLS`).
pub const TOOL_NAMES: [&str; 3] = ["yt-dlp", "ffmpeg", "deno"];
pub const WH_CATEGORIES: [(&str, &str); 3] = [("general", "General"), ("anime", "Anime"), ("people", "Personas")];

/// Wallhaven's filters as saved.
#[derive(Clone, Debug, PartialEq)]
pub struct WhFilters {
    pub cats: Vec<String>,
    pub sort: String,
    /// "{w}x{h}|{ratio}" of a monitor, or empty.
    pub screen: String,
    pub sketchy: bool,
}

impl WhFilters {
    /// How many differ from the defaults («Filtros · n»).
    pub fn changed(&self) -> usize {
        usize::from(self.cats.len() < 3) + usize::from(self.sort != "toplist:1M") + usize::from(!self.screen.is_empty()) + usize::from(self.sketchy)
    }
}

/// «Fondos de Wallhaven» beyond the grid: its pages, its status, the monitors, «Mis colecciones».
#[derive(Default)]
pub struct WhState {
    pub started: bool,
    pub filters_open: bool,
    pub page: u64,
    pub last: u64,
    pub seed: Option<String>,
    pub status: Option<SharedString>,
    /// «Para qué pantalla»: (value, label).
    pub monitors: Vec<(SharedString, SharedString)>,
    pub user: String,
    pub mine: Vec<Value>,
    pub collection: Option<Value>,
    /// «Selección»: the cards picked, each with size and mode (wallhaven-selection.json).
    pub cart: Vec<Value>,
    /// The one question when some are already there in that size.
    pub ask: Option<Value>,
    /// The panel's rows ticked (ids): «Medida» and «Modo» for those at once (none: for all).
    pub ticked: std::collections::BTreeSet<String>,
    /// A screen dense enough for the large thumbnail (C49).
    pub dense: bool,
    /// «Ver grande» (⤢ or a double click): the result shown big, and its full file's key once it
    /// came (asked only if they stay on it: C49).
    pub preview: Option<usize>,
    pub preview_full: Option<SharedString>,
    /// ⋯'s menu («Elegir todos», «Seguir esta búsqueda…») is open.
    pub more_open: bool,
}

/// Above this scale a 220 px tile needs more than the 300 px small thumbnail (the web's
/// `srcset="small 300w, large 600w" sizes="220px"`).
pub const DENSE_SCALE: f32 = 300.0 / 220.0;
/// How long a preview stays before the full file is asked for (the web's 600 ms).
pub const PREVIEW_FULL_AFTER: std::time::Duration = std::time::Duration::from_millis(600);

/// The thumbnail a tile loads (C49): the small one (300 px) unless the screen is dense or there is
/// no small one; the large one otherwise.
pub fn tile_thumb(it: &Value, dense: bool) -> Option<&str> {
    let large = it.get("thumb").and_then(Value::as_str).filter(|s| !s.is_empty());
    let small = it.get("small").and_then(Value::as_str).filter(|s| !s.is_empty());
    if dense { large.or(small) } else { small.or(large) }
}

pub const WH_SORTS: [(&str, &str); 7] = [("toplist:1M", "Populares del mes"), ("toplist:1w", "Populares de la semana"), ("toplist:1y", "Populares del año"), ("date_added", "Recientes"), ("random", "Al azar"), ("views", "Más vistos"), ("favorites", "Más guardados")];

fn dur(secs: f64) -> String {
    let s = secs.max(0.0) as u64;
    format!("{}:{:02}", s / 60, s % 60)
}

/// «Título · Artista · 3:40».
fn result_line(o: &Value) -> String {
    let mut parts = vec![o.get("title").and_then(Value::as_str).unwrap_or("").to_string(), o.get("artist").and_then(Value::as_str).unwrap_or("").to_string()];
    if let Some(d) = o.get("duration").and_then(Value::as_f64) {
        parts.push(dur(d));
    }
    parts.retain(|p| !p.is_empty());
    parts.join(" · ")
}

/// «hoy quedan {left}» next to «Bajar (n)» when there's a daily limit (C113).
pub fn today_left(n: usize, today: Option<(u64, u64)>) -> String {
    let Some((used, limit)) = today else { return String::new() };
    if n == 0 || limit == 0 {
        return String::new();
    }
    let left = limit.saturating_sub(used);
    let left_s = left.to_string();
    if n as u64 > left {
        bakin_core::i18n::tr_vars("hoy quedan {left}: el resto sigue mañana", &[("left", &left_s)])
    } else {
        bakin_core::i18n::tr_vars("hoy quedan {left}", &[("left", &left_s)])
    }
}

impl MainWindow {
    /// A panel over the hub's section (`None`: back to the section).
    pub fn hub_panel(&mut self, panel: Option<&str>, cx: &mut Context<Self>) {
        let Some(h) = self.hub.as_mut() else { return };
        h.panel = panel.map(SharedString::from);
        h.note = None;
        match panel {
            Some("tools") => self.tools_load(cx),
            Some("presets") => self.presets_open(None, cx),
            _ => {}
        }
        cx.notify();
    }

    pub(super) fn hub_back(&mut self, cx: &mut Context<Self>) {
        let panel = self.hub.as_ref().and_then(|h| h.panel.clone());
        // Presets, Herramientas, «Elegir formato y preset…» and «Seguir» are dialogs of their own
        // (dl_dialogs.rs): leaving one closes it, as the web's `#preset-dialog`, `#tools-dialog`,
        // `#media-dialog`, `#follow-dialog`
        if matches!(panel.as_deref(), Some("presets" | "tools" | "media" | "follow")) {
            self.hub_close(cx);
            return;
        }
        if let Some(h) = self.hub.as_mut() {
            h.whs.ask = None;
            h.whs.preview = None;
            h.whs.preview_full = None;
        }
        self.hub_panel(None, cx);
    }

    /// Thumbnails through the shell's disk cache (≤ 4 at a time): their keys come back.
    pub fn hub_thumbs(&mut self, urls: Vec<String>, cx: &mut Context<Self>) {
        let urls: Vec<String> = urls.into_iter().filter(|u| self.hub.as_ref().is_some_and(|h| !h.thumbs.contains_key(u))).collect();
        if urls.is_empty() || self.prefs.get("catalog.covers").as_deref() == Some("off") {
            return;
        }
        self.dl_do("catalog_thumbs", json!({"urls": urls}), |m, r, _| {
            if let (Some(h), Ok(v)) = (m.hub.as_mut(), r) {
                for (u, k) in v.get("thumbs").and_then(Value::as_object).into_iter().flatten() {
                    if let Some(k) = k.as_str() {
                        h.thumbs.insert(u.clone(), k.to_string().into());
                    }
                }
            }
        }, cx);
    }

    // ------------------------------------------------------------------ Spotify

    pub(super) fn hub_spotify(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        self.spotify_poll();
        let h = self.hub.as_ref().unwrap();
        let input = h.sp_link.clone().unwrap();
        let busy = h.busy;
        let note = h.note.clone();
        let me = cx.entity();
        let go = Chip::new("sp-resolve", 110, t("Buscar estos temas en YouTube Music")).primary(true).font(tokens::FS_16).disabled(busy).on_click(move |_, _, cx| {
            me.update(cx, |m, cx| {
                let url = m.hub_input("spotify", cx).unwrap_or_default();
                m.spotify_resolve(json!({"url": url.trim()}), cx);
            })
        });
        let me = cx.entity();
        let csv = Chip::new("sp-csv", 111, t("Importar CSV…")).plain(true).font(tokens::FS_16).on_click(move |_, _, cx| me.update(cx, |m, cx| m.spotify_csv(cx)));
        // like «Un enlace» (`.dialog-form`): the lead, the box, what to do with it
        let mut col = div()
            .flex()
            .flex_col()
            .gap(px(tokens::SP_16))
            .min_w(px(0.))
            .child(super::dl_kit::para("sp-hint", t("Pega el enlace de una playlist o un álbum de Spotify: Bakin toma los nombres y baja cada tema de YouTube Music."), tokens::FS_14, true))
            .child(super::dl_kit::field("sp-url", 105, t("Enlace de Spotify"), &input, window, cx))
            .child(div().flex().flex_wrap().items_center().gap(px(tokens::SP_8)).child(go).child(csv))
            .children(note.map(|n| Label::new("hub-note", n).muted().size(tokens::FS_12)));
        let h = self.hub.as_ref().unwrap();
        let Some(sp) = h.sp.as_ref() else { return col.into_any_element() };
        let mut lead = if sp.name.is_empty() { String::new() } else { format!("«{}»: ", sp.name) };
        lead.push_str(&bakin_core::i18n::tn("{n} tema. De Spotify se toman solo los nombres; cada uno se busca y se baja de YouTube Music.", "{n} temas. De Spotify se toman solo los nombres; cada uno se busca y se baja de YouTube Music.", sp.count as i64, &[]));
        if sp.limited {
            lead.push_str(&t(" Spotify muestra solo los primeros 100 de una playlist: para el resto, «Importar CSV…»."));
        }
        col = col.child(Label::new("sp-lead", lead).muted().size(tokens::FS_12));
        let mut list = div().id("sp-list").flex().flex_col().gap(px(2.)).max_h(px(340.)).overflow_y_scroll();
        for (i, tr) in sp.tracks.iter().enumerate() {
            let title = tr.get("title").and_then(Value::as_str).unwrap_or("").to_string();
            let artists = tr.get("artists").and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(", ")).unwrap_or_default();
            let mut line = vec![artists];
            if let Some(d) = tr.get("duration").and_then(Value::as_f64).filter(|d| *d > 0.0) {
                line.push(dur(d));
            }
            line.retain(|s| !s.is_empty());
            let r = sp.found.get(&i);
            let found = match (r, sp.pick(i)) {
                (None, _) => Match::Pending,
                (Some(r), None) => Match::None(r.get("error").and_then(Value::as_str).filter(|e| !e.is_empty()).map(|e| t(e)).unwrap_or_else(|| t("No está en YouTube Music"))),
                (Some(r), Some(c)) => {
                    let why = if sp.picked.contains_key(&i) { t("elegido a mano").to_string() } else { t(r.get("why").and_then(Value::as_str).unwrap_or("")).to_string() };
                    let mut l = vec![c.get("artist").and_then(Value::as_str).unwrap_or("").to_string()];
                    if let Some(d) = c.get("duration").and_then(Value::as_f64) {
                        l.push(dur(d));
                    }
                    l.push(why);
                    l.retain(|s| !s.is_empty());
                    Match::Found { title: c.get("title").and_then(Value::as_str).unwrap_or("").to_string().into(), line: l.join(" · ").into() }
                }
            };
            let doubt = r.is_some_and(|r| r.get("verdict").and_then(Value::as_str) == Some("doubt")) && !sp.picked.contains_key(&i);
            let have = sp.pick(i).and_then(|c| c.get("have").and_then(Value::as_bool)).unwrap_or(false);
            let others: Vec<SharedString> = sp.options(i).iter().map(|o| SharedString::from(result_line(o))).collect();
            let me = cx.entity();
            let me2 = cx.entity();
            list = list.child(
                SpotifyRow::new(SharedString::from(format!("sp-{i}")), 300 + 2 * i as isize, title, line.join(" · "), found)
                    .ticked(sp.ticked(i))
                    .doubt(doubt)
                    .have(have)
                    .others(others)
                    .on_tick(move |on, _, cx| {
                        me.update(cx, |m, cx| {
                            if let Some(sp) = m.hub.as_mut().and_then(|h| h.sp.as_mut()) {
                                sp.ticks.insert(i, on);
                            }
                            cx.notify();
                        })
                    })
                    .on_pick(move |k, _, cx| {
                        me2.update(cx, |m, cx| {
                            if let Some(sp) = m.hub.as_mut().and_then(|h| h.sp.as_mut()) {
                                sp.picked.insert(i, k);
                                sp.ticks.insert(i, true);
                            }
                            cx.notify();
                        })
                    }),
            );
        }
        col = col.child(list);
        let status = match &sp.done {
            Some(d) => match d.get("note").and_then(Value::as_str).filter(|n| !n.is_empty()) {
                Some(n) => t(n).to_string(),
                None => bakin_core::i18n::tr_vars("{found} de {count} encontrados.", &[("found", &d["found"].as_i64().unwrap_or(0).to_string()), ("count", &d["count"].as_i64().unwrap_or(0).to_string())]),
            },
            None if sp.found.is_empty() => t("Buscando…").to_string(),
            None => bakin_core::i18n::tr_vars("Buscando {x} de {count}…", &[("x", &(sp.found.keys().max().copied().unwrap_or(0) + 1).to_string()), ("count", &sp.count.to_string())]),
        };
        let n = sp.chosen().len();
        let today = self.dl.snapshot().today;
        let count = [bakin_core::i18n::tr_vars("{n} de {rows} para bajar", &[("n", &n.to_string()), ("rows", &sp.tracks.len().to_string())]), today_left(n, today)].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · ");
        let me = cx.entity();
        let label = if n > 0 { bakin_core::i18n::tr_vars("Bajar ({n})", &[("n", &n.to_string())]) } else { t("Bajar").to_string() };
        col.child(Label::new("sp-status", status).muted().size(tokens::FS_12))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(tokens::SP_8))
                    .child(Label::new("sp-count", count).size(tokens::FS_12))
                    .child(Chip::new("sp-download", 290, label).primary(true).font(tokens::FS_16).disabled(n == 0).on_click(move |_, _, cx| me.update(cx, |m, cx| m.spotify_download(cx)))),
            )
            .into_any_element()
    }

    /// `spotify_resolve` (a link or a CSV's text): the songs, then each match as it comes.
    pub fn spotify_resolve(&mut self, params: Value, cx: &mut Context<Self>) {
        if let Some(h) = self.hub.as_mut() {
            h.busy = true;
            h.note = None;
        }
        self.dl_do("spotify_resolve", params, |m, r, cx| {
            let Some(h) = m.hub.as_mut() else { return };
            h.busy = false;
            match r {
                Ok(v) if v.get("ok").and_then(Value::as_bool) == Some(true) => {
                    let tracks = v.get("tracks").and_then(Value::as_array).cloned().unwrap_or_default();
                    h.sp = Some(SpotifyList {
                        name: v.get("name").and_then(Value::as_str).unwrap_or("").to_string(),
                        count: v.get("count").and_then(Value::as_u64).map(|c| c as usize).unwrap_or(tracks.len()),
                        limited: v.get("limited").and_then(Value::as_bool).unwrap_or(false),
                        tracks,
                        ..SpotifyList::default()
                    });
                }
                Ok(v) => h.note = Some(t(v.get("error").and_then(Value::as_str).unwrap_or("No se pudo."))),
                Err(e) => h.note = Some(e.into()),
            }
            let _ = cx;
        }, cx);
    }

    /// The engine's `sp_track` / `sp_done` since the last look.
    fn spotify_poll(&mut self) {
        let Some(sp) = self.hub.as_ref().and_then(|h| h.sp.as_ref()) else { return };
        let seen = sp.seen;
        let Ok(v) = self.dl.call("spotify_events", json!({"after": seen})) else { return };
        let evs = v.get("events").and_then(Value::as_array).cloned().unwrap_or_default();
        let total = v.get("total").and_then(Value::as_u64).map(|n| n as usize).unwrap_or(seen + evs.len());
        let Some(sp) = self.hub.as_mut().and_then(|h| h.sp.as_mut()) else { return };
        for ev in evs {
            match ev.get("kind").and_then(Value::as_str) {
                Some("sp_done") => sp.done = Some(ev),
                Some("sp_track") => {
                    if let Some(i) = ev.get("index").and_then(Value::as_u64) {
                        sp.found.insert(i as usize, ev);
                    }
                }
                _ => {}
            }
        }
        sp.seen = total;
    }

    fn spotify_download(&mut self, cx: &mut Context<Self>) {
        let Some(items) = self.hub.as_ref().and_then(|h| h.sp.as_ref()).map(SpotifyList::chosen) else { return };
        let preset = self.hub.as_ref().map(|h| h.preset.to_string()).unwrap_or_default();
        self.dl_do("catalog_download", json!({"items": items, "preset": preset}), |m, r, cx| {
            let msg = r.as_ref().ok().and_then(|v| v.get("message").and_then(Value::as_str)).map(str::to_string);
            match msg {
                Some(msg) => m.show_toast(t(&msg).to_string(), cx),
                None => m.dl_toast(&r, Some("En cola."), cx),
            }
            if matches!(&r, Ok(v) if v.get("ok").and_then(Value::as_bool) == Some(true)) {
                if let Some(h) = m.hub.as_mut() {
                    h.sp = None;
                }
                m.dl_do("spotify_cancel", json!({}), |_, _, _| {}, cx);
            }
        }, cx);
    }

    /// «Importar CSV…»: Windows' picker (`BAKIN_FAKE_PICK` in a test copy), then the engine reads it.
    fn spotify_csv(&mut self, cx: &mut Context<Self>) {
        let read = |m: &mut MainWindow, path: String, cx: &mut Context<MainWindow>| {
            m.dl_do("read_text_file", json!({"path": path}), |m, r, cx| match r {
                Ok(v) if v.get("ok").and_then(Value::as_bool) == Some(true) => {
                    let text = v.get("text").and_then(Value::as_str).unwrap_or("").to_string();
                    m.dl_do("spotify_cancel", json!({}), |_, _, _| {}, cx);
                    m.spotify_resolve(json!({"csv_text": text}), cx);
                }
                other => m.dl_toast(&other, None, cx),
            }, cx);
        };
        if std::env::var_os("BAKIN_HOME").is_some() {
            if let Some(p) = std::env::var_os("BAKIN_FAKE_PICK") {
                read(self, std::path::PathBuf::from(p).display().to_string(), cx);
                return;
            }
        }
        let rx = cx.prompt_for_paths(gpui::PathPromptOptions { files: true, directories: false, multiple: false, prompt: Some(t("CSV exportado de Spotify").into()) });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await {
                if let Some(p) = paths.first() {
                    let p = p.display().to_string();
                    let _ = this.update(cx, |m, cx| read(m, p, cx));
                }
            }
        })
        .detach();
    }

    // ------------------------------------------------------------------ Wallhaven

    pub(super) fn hub_wallhaven(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        if !self.hub.as_ref().unwrap().whs.started {
            self.wh_start(cx);
        }
        // the large thumbnail only on a dense screen (C49, the web's `srcset 300w, 600w` at 220px)
        let dense = window.scale_factor() > DENSE_SCALE;
        if let Some(h) = self.hub.as_mut() {
            h.whs.dense = dense;
        }
        let h = self.hub.as_ref().unwrap();
        let q = h.wh_q.clone().unwrap();
        let f = self.wh_filters();
        let me = cx.entity();
        let search = Chip::new("wh-go", 110, t("Buscar")).primary(true).disabled(h.busy).on_click(move |_, _, cx| {
            me.update(cx, |m, cx| {
                // typing a search leaves the collection shown
                if let Some(h) = m.hub.as_mut() {
                    h.whs.collection = None;
                }
                m.wh_search(false, cx)
            })
        });
        let n = f.changed();
        let me = cx.entity();
        let open = h.whs.filters_open;
        let fbtn = Chip::new("wh-filters-btn", 111, if n > 0 { bakin_core::i18n::tr_vars("Filtros · {n}", &[("n", &n.to_string())]) } else { t("Filtros").to_string() }).plain(true).icon(FILTER_SVG).selected(open).on_click(move |_, _, cx| {
            me.update(cx, |m, cx| {
                if let Some(h) = m.hub.as_mut() {
                    h.whs.filters_open = !h.whs.filters_open;
                }
                cx.notify();
            })
        });
        let mut col = div()
            .flex()
            .flex_col()
            .size_full()
            .min_h(px(0.))
            // `.wh`: 12 px between its rows
            .gap(px(tokens::SP_12))
            .min_w(px(0.))
            .child(div().flex().items_center().gap(px(tokens::SP_8)).child(div().flex_1().min_w(px(0.)).child(TextField::new("wh-q", 105, t("Buscar fondos"), &q))).child(fbtn).child(search));
        if open {
            // the categories (at least one), the order, the screen, «sketchy» (folded by default)
            // `.chips.group`: the three in one pill (2 px apart, 13 px, 2rem tall)
            let mut cats = div().flex().flex_none().items_center().gap(px(tokens::SP_2)).p(px(tokens::SP_2)).rounded(px(tokens::R_PILL)).bg(crate::color(tokens::C_FILL_2));
            for (i, (v, name)) in WH_CATEGORIES.iter().enumerate() {
                let on = f.cats.iter().any(|c| c == v);
                let me = cx.entity();
                cats = cats.child(Chip::new(format!("wh-cat-{v}"), 113 + i as isize, t(name)).plain(true).text_size(tokens::FS_13, 32.0).pad_x(tokens::SP_10).selected(on).on_click(move |_, _, cx| {
                    me.update(cx, |m, cx| {
                        let mut cats = m.wh_filters().cats;
                        if on {
                            if cats.len() == 1 {
                                return; // at least one category
                            }
                            cats.retain(|c| c != v);
                        } else {
                            cats.push(v.to_string());
                        }
                        let order: Vec<String> = WH_CATEGORIES.iter().map(|c| c.0.to_string()).filter(|c| cats.contains(c)).collect();
                        m.prefs.set("wh.cats", &order.join(","));
                        m.wh_search(false, cx);
                    })
                }));
            }
            let me = cx.entity();
            let mut sel = Select::new("wh-sort", 117, t("Orden")).value(f.sort.clone());
            for (v, n) in WH_SORTS {
                sel = sel.option(v, t(n));
            }
            let sel = sel.on_change(move |v, _, cx| {
                let v = v.to_string();
                me.update(cx, |m, cx| {
                    m.prefs.set("wh.sort", &v);
                    m.wh_search(false, cx);
                })
            });
            let me = cx.entity();
            let mut scr = Select::new("wh-for", 118, t("Para qué pantalla")).value(f.screen.clone()).option("", t("Cualquier pantalla"));
            for (v, n) in &h.whs.monitors {
                scr = scr.option(v.clone(), n.clone());
            }
            let scr = scr.on_change(move |v, _, cx| {
                let v = v.to_string();
                me.update(cx, |m, cx| {
                    m.prefs.set("wh.for", &v);
                    m.wh_search(false, cx);
                })
            });
            let me = cx.entity();
            let sk = crate::components::Toggle::new("wh-sketchy", 119, t("Incluir «sketchy»"), f.sketchy).on_toggle(move |on, _, cx| {
                me.update(cx, |m, cx| {
                    m.prefs.set("wh.sketchy", if on { "on" } else { "off" });
                    m.wh_search(false, cx);
                })
            });
            // `.wh-filters`: one row that wraps, 8 px apart; the selects 11rem at least; «sketchy» a
            // switch with its words beside it (muted, 14 px) and the warning as its hint
            let sketchy = div()
                .id("wh-sketchy-row")
                .flex()
                .items_center()
                .gap(px(tokens::SP_8))
                .child(sk)
                .child(Label::new("wh-sketchy-label", t("Incluir «sketchy»")).muted().size(tokens::FS_14))
                .tooltip(crate::components::hint(t("Contenido algo subido de tono, sin desnudos. Nunca se baja contenido NSFW.")));
            col = col.child(
                div()
                    .id("wh-filters")
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(tokens::SP_8))
                    .child(cats)
                    .child(div().min_w(px(176.)).child(sel))
                    .child(div().min_w(px(176.)).child(scr))
                    .child(sketchy),
            );
        }
        // «Mis colecciones», with the user's key saved
        if !h.whs.mine.is_empty() {
            let mut mine = div().id("wh-mine").flex().flex_wrap().items_center().gap(px(tokens::SP_6)).child(Label::new("wh-mine-title", t("Mis colecciones:")).muted().size(tokens::FS_12));
            for (i, c) in h.whs.mine.iter().enumerate() {
                let cid = c.get("id").map(|v| v.to_string()).unwrap_or_default();
                let on = h.whs.collection.as_ref().and_then(|x| x.get("id")).map(|v| v.to_string()) == Some(cid.clone());
                let lock = if c.get("public").and_then(Value::as_bool).unwrap_or(true) { "" } else { " 🔒" };
                let label = format!("{} · {}{}", c.get("label").and_then(Value::as_str).unwrap_or(""), c.get("count").and_then(Value::as_i64).unwrap_or(0), lock);
                let me = cx.entity();
                let c = c.clone();
                mine = mine.child(Chip::new(format!("wh-mine-{i}"), 125 + i as isize, label).plain(true).selected(on).on_click(move |_, _, cx| {
                    let c = c.clone();
                    me.update(cx, |m, cx| {
                        if let Some(h) = m.hub.as_mut() {
                            h.whs.collection = if on { None } else { Some(c) };
                        }
                        m.wh_search(false, cx);
                    })
                }));
            }
            col = col.child(mine);
        }
        let status = h.whs.status.clone().unwrap_or_else(|| t("Elige qué buscar: por defecto, lo más popular del mes, solo contenido apto."));
        col = col.child(Label::new("wh-status", status).muted().size(tokens::FS_12));
        let items: Vec<WhItem> = h
            .wh
            .iter()
            .map(|it| {
                let id = it.get("id").and_then(Value::as_str).unwrap_or("").to_string();
                let thumb = tile_thumb(it, dense).unwrap_or("");
                WhItem {
                    picture: h.thumbs.get(thumb).cloned().unwrap_or_else(|| SharedString::from(format!("wh-{id}"))),
                    res: it.get("resolution").and_then(Value::as_str).unwrap_or("").to_string().into(),
                    ratio: ratio(it.get("width").and_then(Value::as_u64).map(|v| v as u32), it.get("height").and_then(Value::as_u64).map(|v| v as u32)),
                    picked: h.wh_picked.contains(&id),
                    have: it.get("have").and_then(Value::as_bool).unwrap_or(false),
                    marks: it.get("have_sizes").and_then(Value::as_array).filter(|a| !a.is_empty()).map(|a| {
                        let s: Vec<String> = a.iter().filter_map(Value::as_str).map(|s| bakin_core::wallhaven::size_label(bakin_core::wallhaven::Size::parse(s))).collect();
                        SharedString::from(format!("{} {}", t("Ya la tienes:"), s.join(", ")))
                    }),
                }
            })
            .collect();
        if !items.is_empty() {
            let me = cx.entity();
            // the rows fill the section's width (B13: they were packed into 640 px): the hub's
            // 72rem (or the window less 32), its padding, the nav (12rem + 16; above it when
            // narrow), and `.wh-scroll`'s 2 px and its scrollbar
            let vw = f32::from(window.viewport_size().width);
            let nav = if vw <= 900.0 { 0.0 } else { 192.0 + tokens::SP_16 };
            let width = (super::dl_view::HUB_WIDE.min(vw - tokens::SP_32) - 2.0 * (tokens::SP_24 - tokens::SP_2) - nav - 4.0 - 14.0).max(240.0).floor();
            let zm = cx.entity();
            let grid = WallhavenGrid::new("wh-grid", 400, width, items)
                .on_pick(move |i, _, cx| me.update(cx, |m, cx| m.wh_toggle(i, cx)))
                .on_zoom(move |i, _, cx| zm.update(cx, |m, cx| m.wh_preview(Some(i), cx)));
            let mut scroll = div().id("wh-scroll").flex_1().min_h(px(0.)).p(px(tokens::SP_2)).overflow_y_scroll().child(grid);
            if h.whs.page < h.whs.last {
                let me = cx.entity();
                scroll = scroll.child(div().flex().justify_center().pt(px(tokens::SP_8)).child(Chip::new("wh-more", 395, t("Más")).disabled(h.busy).on_click(move |_, _, cx| me.update(cx, |m, cx| m.wh_search(true, cx)))));
            }
            col = col.child(scroll);
        }
        // the cart: «7 elegidas · ~48 MB», «Ver selección», the size new picks take, «Bajar (n)»
        let n = h.whs.cart.len();
        let line = Self::wh_cart_line(&h.whs.cart);
        let label = if n > 0 { bakin_core::i18n::tr_vars("Bajar ({n})", &[("n", &n.to_string())]) } else { t("Bajar").to_string() };
        let sizes = self.wh_sizes();
        let me = cx.entity();
        let mut size = Select::new("wh-size", 385, t("Medida al elegir")).value(self.prefs.get("wh.size").unwrap_or_else(|| "original".into()));
        for (v, n) in sizes {
            size = size.option(v, n);
        }
        let size = size.on_change(move |v, _, cx| {
            let v = v.to_string();
            me.update(cx, |m, cx| {
                m.prefs.set("wh.size", &v);
                cx.notify();
            })
        });
        let me = cx.entity();
        let me2 = cx.entity();
        // ⋯ (`#wh-follow`): «Elegir todos» / «Ninguno» and «Seguir esta búsqueda…» (QA C47)
        let more_open = h.whs.more_open;
        let free: Vec<String> = h.wh.iter().filter(|i| !i.get("have").and_then(Value::as_bool).unwrap_or(false)).filter_map(|i| i.get("id").and_then(Value::as_str).map(String::from)).collect();
        let all_picked = !free.is_empty() && free.iter().all(|id| h.wh_picked.contains(id));
        let mm = cx.entity();
        let mut more = div().relative().child(IconButton::new("wh-follow", 389, IconKind::More, t("Más opciones")).expanded(more_open).on_click(move |_, _, cx| {
            mm.update(cx, |m, cx| {
                if let Some(h) = m.hub.as_mut() {
                    h.whs.more_open = !h.whs.more_open;
                }
                cx.notify()
            })
        }));
        if more_open {
            let (a, b, d) = (cx.entity(), cx.entity(), cx.entity());
            let menu = Menu::new("wh-follow-menu", 500)
                .item(MenuItem::new("wh-all", if all_picked { t("Ninguno") } else { t("Elegir todos") }, move |_, cx| a.update(cx, |m, cx| m.wh_pick_all(cx))).disabled(free.is_empty()))
                .separator()
                .item(MenuItem::new("wh-follow-search", t("Seguir esta búsqueda…"), move |_, cx| b.update(cx, |m, cx| m.wh_follow_open(cx))))
                .on_dismiss(move |_, cx| {
                    d.update(cx, |m, cx| {
                        if let Some(h) = m.hub.as_mut() {
                            h.whs.more_open = false;
                        }
                        cx.notify()
                    })
                });
            more = more.child(crate::bakin::context_menu::under(menu));
        }
        col.child(
            div()
                .id("wh-bar")
                .flex()
                .flex_wrap()
                .items_center()
                .justify_end()
                .gap(px(tokens::SP_8))
                .child(div().flex_1().child(Label::new("wh-sel-line", line).muted().size(tokens::FS_12)))
                .child(size)
                .child(Chip::new("wh-sel-open", 388, t("Ver selección")).on_click(move |_, _, cx| me2.update(cx, |m, cx| m.hub_panel(Some("selection"), cx))))
                .child(more)
                .child(Button::new("wh-download", 390, label).primary(true).disabled(n == 0).on_click(move |_, _, cx| me.update(cx, |m, cx| m.wh_download(cx)))),
        )
        .into_any_element()
    }

    /// The filters as they are saved (`bakin.wh.*`, like the web's store).
    pub fn wh_filters(&self) -> WhFilters {
        let cats: Vec<String> = self.prefs.get("wh.cats").unwrap_or_else(|| "general,anime,people".into()).split(',').filter(|c| WH_CATEGORIES.iter().any(|x| x.0 == *c)).map(String::from).collect();
        WhFilters {
            cats: if cats.is_empty() { WH_CATEGORIES.iter().map(|c| c.0.to_string()).collect() } else { cats },
            sort: self.prefs.get("wh.sort").unwrap_or_else(|| "toplist:1M".into()),
            screen: self.prefs.get("wh.for").unwrap_or_default(),
            sketchy: self.prefs.get("wh.sketchy").as_deref() == Some("on"),
        }
    }

    /// The section opened: the monitors, «Mis colecciones» and, with nothing shown yet, a search.
    fn wh_start(&mut self, cx: &mut Context<Self>) {
        if let Some(h) = self.hub.as_mut() {
            h.whs.started = true;
        }
        self.wh_cart_load(cx);
        self.dl_do("wallpaper_monitors", json!({}), |m, r, cx| {
            if let (Some(h), Ok(v)) = (m.hub.as_mut(), r) {
                h.whs.monitors = v
                    .get("monitors")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .map(|x| {
                        let (w, hh) = (x["w"].as_i64().unwrap_or(0), x["h"].as_i64().unwrap_or(0));
                        let ratio = x["ratio"].as_str().unwrap_or("16x9").to_string();
                        let label = bakin_core::i18n::tr_vars("Monitor {x} · {w}×{h} ({x2})", &[("x", &x["number"].as_i64().unwrap_or(1)), ("w", &w), ("h", &hh), ("x2", &ratio.replace('x', ":"))]);
                        (SharedString::from(format!("{w}x{hh}|{ratio}")), SharedString::from(label))
                    })
                    .collect();
            }
            cx.notify();
        }, cx);
        self.dl_do("wallhaven_account", json!({}), |m, r, cx| {
            let has = r.as_ref().ok().is_some_and(|a| a.get("key").is_some_and(|k| k.as_bool() == Some(true) || k.as_str().is_some_and(|s| !s.is_empty())) && a.get("user").and_then(Value::as_str).is_some_and(|u| !u.is_empty()));
            if has {
                m.dl_do("wallhaven_my_collections", json!({}), |m, r, cx| {
                    if let (Some(h), Ok(v)) = (m.hub.as_mut(), r) {
                        if v.get("ok").and_then(Value::as_bool) == Some(true) {
                            h.whs.user = v.get("user").and_then(Value::as_str).unwrap_or("").to_string();
                            h.whs.mine = v.get("collections").and_then(Value::as_array).cloned().unwrap_or_default();
                        }
                    }
                    cx.notify();
                }, cx);
            }
        }, cx);
        // nothing shown yet: the month's most popular, like the web
        if self.hub.as_ref().is_some_and(|h| h.wh.is_empty()) {
            self.wh_search(false, cx);
        }
    }

    pub(super) fn wh_search(&mut self, more: bool, cx: &mut Context<Self>) {
        let q = self.hub_input("wh", cx).unwrap_or_default();
        let f = self.wh_filters();
        let (sorting, top) = f.sort.split_once(':').map(|(a, b)| (a.to_string(), b.to_string())).unwrap_or((f.sort.clone(), "1M".into()));
        let Some(h) = self.hub.as_mut() else { return };
        if h.busy {
            return;
        }
        h.busy = true;
        h.whs.status = Some(t("Buscando en Wallhaven…"));
        if !more {
            h.whs.page = 0;
            h.whs.seed = None;
        }
        let page = h.whs.page + 1;
        let (method, params) = match &h.whs.collection {
            Some(c) => ("wallhaven_collection", json!({"user": h.whs.user, "collection_id": c.get("id").cloned().unwrap_or(Value::Null), "page": page, "sketchy": f.sketchy})),
            None => {
                let mut filters = json!({"q": q.trim(), "categories": f.cats, "sorting": sorting, "topRange": top, "sketchy": f.sketchy});
                if let Some((a, r)) = f.screen.split_once('|') {
                    filters["atleast"] = json!(a);
                    filters["ratios"] = json!([r]);
                }
                if let Some(s) = &h.whs.seed {
                    filters["seed"] = json!(s);
                }
                ("wallhaven_search", json!({"filters": filters, "page": page}))
            }
        };
        self.prefs.set("wh.q", q.trim());
        self.dl_do(method, params, move |m, r, cx| {
            let Some(h) = m.hub.as_mut() else { return };
            h.busy = false;
            h.note = None;
            match r {
                Ok(v) if v.get("ok").and_then(Value::as_bool) == Some(true) => {
                    let items = v.get("items").and_then(Value::as_array).cloned().unwrap_or_default();
                    if more {
                        h.wh.extend(items);
                    } else {
                        h.wh = items;
                        h.wh_picked.clear();
                    }
                    h.whs.page = v.get("page").and_then(Value::as_u64).unwrap_or(page);
                    h.whs.last = v.get("last_page").and_then(Value::as_u64).unwrap_or(h.whs.page);
                    if let Some(s) = v.get("seed").and_then(Value::as_str) {
                        h.whs.seed = Some(s.to_string());
                    }
                    let total = v.get("total").and_then(Value::as_u64).unwrap_or(h.wh.len() as u64);
                    h.whs.status = Some(if total > 0 {
                        bakin_core::i18n::tr_vars("{total} fondos. Toca los que quieras bajar.", &[("total", &total)]).into()
                    } else {
                        t("No hay fondos con esos filtros. Prueba con otros tags o «Cualquier pantalla».")
                    });
                    let dense = h.whs.dense;
                    let urls: Vec<String> = h.wh.iter().filter_map(|i| tile_thumb(i, dense).map(String::from)).collect();
                    m.hub_thumbs(urls, cx);
                }
                Ok(v) => h.whs.status = Some(t(v.get("error").and_then(Value::as_str).unwrap_or("No se pudo buscar."))),
                Err(e) => h.whs.status = Some(e.into()),
            }
            cx.notify();
        }, cx);
        cx.notify();
    }

    // ------------------------------------------------------------------ «Selección» (the cart)

    /// The sizes on offer: the original, each monitor's, then the usual ones (rule 3).
    pub fn wh_sizes(&self) -> Vec<(SharedString, SharedString)> {
        let mut out: Vec<(SharedString, SharedString)> = vec![("original".into(), t("Original"))];
        if let Some(h) = self.hub.as_ref() {
            for (v, _) in &h.whs.monitors {
                let s = v.split('|').next().unwrap_or("").to_string();
                if !out.iter().any(|o| o.0.as_ref() == s) {
                    let label = bakin_core::wallhaven::size_label(bakin_core::wallhaven::Size::parse(&s));
                    out.push((s.into(), bakin_core::i18n::tr_vars("{size} (tu monitor)", &[("size", &label)]).into()));
                }
            }
        }
        for s in ["3840x2160", "2560x1440", "1920x1080"] {
            if !out.iter().any(|o| o.0.as_ref() == s) {
                out.push((s.into(), bakin_core::wallhaven::size_label(bakin_core::wallhaven::Size::parse(s)).into()));
            }
        }
        out
    }

    /// A card into or out of the cart (kept on disk: it outlives Bakin).
    fn wh_toggle(&mut self, i: usize, cx: &mut Context<Self>) {
        let size = self.prefs.get("wh.size").unwrap_or_else(|| "original".into());
        let mode = self.prefs.get("wh.mode").unwrap_or_else(|| "fill".into());
        let Some(h) = self.hub.as_mut() else { return };
        let Some(it) = h.wh.get(i).cloned() else { return };
        let id = it.get("id").and_then(Value::as_str).unwrap_or("").to_string();
        if h.wh_picked.remove(&id) {
            h.whs.cart.retain(|c| c.get("id").and_then(Value::as_str) != Some(id.as_str()));
        } else {
            h.wh_picked.insert(id);
            let mut c = it;
            c["size"] = json!(size);
            c["mode"] = json!(mode);
            h.whs.cart.push(c);
        }
        self.wh_cart_save(cx);
    }

    /// «Elegir todos» (the web's `#wh-all`): every result you don't have into the selection, or, when
    /// they all are, out of it («Ninguno»).
    fn wh_pick_all(&mut self, cx: &mut Context<Self>) {
        let Some(h) = self.hub.as_mut() else { return };
        h.whs.more_open = false;
        let free: Vec<usize> = h.wh.iter().enumerate().filter(|(_, i)| !i.get("have").and_then(Value::as_bool).unwrap_or(false)).map(|(n, _)| n).collect();
        let id = |h: &super::dl_view::Hub, n: usize| h.wh.get(n).and_then(|i| i.get("id")).and_then(Value::as_str).unwrap_or("").to_string();
        let all = !free.is_empty() && free.iter().all(|n| h.wh_picked.contains(&id(h, *n)));
        let flip: Vec<usize> = free.into_iter().filter(|n| h.wh_picked.contains(&id(h, *n)) == all).collect();
        for n in flip {
            self.wh_toggle(n, cx);
        }
        cx.notify();
    }

    /// What is shown now as a job (the web's `whSource`): the collection, or the search with its
    /// filters and a label (the words, or the order's name).
    fn wh_source(&mut self, cx: &mut Context<Self>) -> Value {
        let q = self.hub_input("wh", cx).unwrap_or_default();
        let f = self.wh_filters();
        let Some(h) = self.hub.as_ref() else { return Value::Null };
        if let Some(c) = &h.whs.collection {
            return json!({"type": "collection", "user": h.whs.user, "id": c.get("id").map(|v| v.as_str().map(String::from).unwrap_or_else(|| v.to_string())).unwrap_or_default(),
                          "label": c.get("label").and_then(Value::as_str).unwrap_or(""), "sketchy": f.sketchy});
        }
        let (sorting, top) = f.sort.split_once(':').map(|(a, b)| (a.to_string(), b.to_string())).unwrap_or((f.sort.clone(), "1M".into()));
        let mut filters = json!({"q": q.trim(), "categories": f.cats, "sorting": sorting, "topRange": top, "sketchy": f.sketchy});
        if let Some((a, r)) = f.screen.split_once('|') {
            filters["atleast"] = json!(a);
            filters["ratios"] = json!([r]);
        }
        let label = if q.trim().is_empty() { WH_SORTS.iter().find(|(v, _)| *v == f.sort).map(|(_, n)| t(n).to_string()).unwrap_or_else(|| "Wallhaven".into()) } else { q.trim().to_string() };
        json!({"type": "search", "filters": filters, "label": label})
    }

    /// «Seguir esta búsqueda…»: the same «Seguir» dialog as a channel's, for Wallhaven (no preset,
    /// no «solo lo nuevo»: a search only ever brings the new).
    fn wh_follow_open(&mut self, cx: &mut Context<Self>) {
        let job = self.wh_source(cx);
        let Some(h) = self.hub.as_mut() else { return };
        h.whs.more_open = false;
        h.fw = Some(super::dl_dialogs::FollowDialog { url: String::new(), preset: "".into(), every: "24".into(), only_new: false, status: None, busy: false, wh: Some(job) });
        self.did("abre Seguir (Wallhaven)".to_string());
        self.hub_panel(Some("follow"), cx);
        if let Some(h) = self.hub.as_mut() {
            h.focus = true;
        }
    }

    /// «Ver grande» (⤢ or a double click, the web's `whPreview`): the result big in the hub's place,
    /// its thumbnail at once and the full file only if they stay on it for a moment (C49: flicking
    /// through stays light); `None` goes back to the grid.
    pub(super) fn wh_preview(&mut self, i: Option<usize>, cx: &mut Context<Self>) {
        let covers_off = self.prefs.get("catalog.covers").as_deref() == Some("off");
        let Some(h) = self.hub.as_mut() else { return };
        h.whs.preview = i;
        h.whs.preview_full = None;
        h.panel = i.map(|_| SharedString::from("preview"));
        h.note = None;
        let full = i.and_then(|i| h.wh.get(i)).and_then(|it| it.get("path")).and_then(Value::as_str).filter(|p| !p.is_empty()).map(String::from);
        if let (Some(i), Some(url), false) = (i, full, covers_off) {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(PREVIEW_FULL_AFTER).await;
                let _ = this.update(cx, |m, cx| {
                    if !m.hub.as_ref().is_some_and(|h| h.whs.preview == Some(i)) {
                        return;
                    }
                    let key = url.clone();
                    m.dl_do("catalog_thumbs", json!({"urls": [url]}), move |m, r, cx| {
                        if let (Some(h), Ok(v)) = (m.hub.as_mut(), r) {
                            if h.whs.preview == Some(i) {
                                h.whs.preview_full = v.get("thumbs").and_then(|t| t.get(&key)).and_then(Value::as_str).map(|k| SharedString::from(k.to_string()));
                            }
                        }
                        cx.notify();
                    }, cx);
                });
            })
            .detach();
        }
        cx.notify();
    }

    /// The preview itself: the picture as big as the panel allows, «2400×1350 · 1,2 MB», «Elegir» /
    /// «Quitar» (not for one you already have) and «Volver».
    pub(super) fn wh_preview_panel(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let h = self.hub.as_ref().unwrap();
        let Some((i, it)) = h.whs.preview.and_then(|i| h.wh.get(i).map(|it| (i, it.clone()))) else {
            return div().into_any_element();
        };
        let id = it.get("id").and_then(Value::as_str).unwrap_or("").to_string();
        let key = h
            .whs
            .preview_full
            .clone()
            .or_else(|| tile_thumb(&it, h.whs.dense).and_then(|u| h.thumbs.get(u)).cloned())
            .unwrap_or_else(|| SharedString::from(format!("wh-{id}")));
        let (pw, ph) = (it.get("width").and_then(Value::as_u64).unwrap_or(16) as f32, it.get("height").and_then(Value::as_u64).unwrap_or(9) as f32);
        let vp = window.viewport_size();
        let (vw, vh) = (f32::from(vp.width), f32::from(vp.height));
        let top = (vh * 0.08).clamp(tokens::SP_16, 72.0);
        let max_w = (super::dl_view::HUB_WIDE.min(vw - tokens::SP_32) - 2.0 * tokens::SP_24).max(200.0);
        let max_h = (704f32.min(vh - 2.0 * top - 84.0) - 72.0).max(120.0);
        let s = (max_w / pw.max(1.0)).min(max_h / ph.max(1.0));
        let (w, hh) = ((pw * s).floor(), (ph * s).floor());
        let mut info = vec![it.get("resolution").and_then(Value::as_str).unwrap_or("").to_string()];
        if let Some(b) = it.get("file_size").and_then(Value::as_f64).filter(|b| *b > 0.0) {
            info.push(super::music_more::bytes_text(b));
        }
        if it.get("purity").and_then(Value::as_str) == Some("sketchy") {
            info.push("sketchy".into());
        }
        let have = it.get("have").and_then(Value::as_bool).unwrap_or(false);
        let picked = h.wh_picked.contains(&id);
        let picture = div()
            .id("wh-preview")
            .flex()
            .justify_center()
            .child(crate::images::thumb(&key, w, hh, window, cx).w(px(w)).h(px(hh)).object_fit(gpui::ObjectFit::Contain).rounded(px(tokens::R_12)))
            .child(registry::overlay(Meta::new("wh-preview", Role::Region).label(info.join(" · "))));
        let back = cx.entity();
        let mut bar = div()
            .flex()
            .items_center()
            .gap(px(tokens::SP_8))
            .mt(px(tokens::SP_10))
            .child(div().flex_1().child(Label::new("wh-preview-info", info.join(" · ")).muted().size(tokens::FS_13)))
            .child(Chip::new("wh-preview-open", 119, t("Abrir en Wallhaven")).plain(true).title(t("Ver en wallhaven.cc")).on_click({
                let me = cx.entity();
                let id = id.clone();
                move |_, _, cx| {
                    let id = id.clone();
                    me.update(cx, |m, cx| m.dl_do("wallhaven_open", json!({"wallpaper_id": id}), |_, _, _| {}, cx))
                }
            }))
            .child(Chip::new("wh-preview-close", 120, t("Volver")).plain(true).on_click(move |_, _, cx| back.update(cx, |m, cx| m.wh_preview(None, cx))));
        if !have {
            let me = cx.entity();
            bar = bar.child(Button::new("wh-preview-pick", 121, if picked { t("Quitar") } else { t("Elegir") }).primary(!picked).on_click(move |_, _, cx| me.update(cx, |m, cx| m.wh_toggle(i, cx))));
        }
        div().flex().flex_col().child(picture).child(bar).into_any_element()
    }

    /// The cart to disk. Each save is a call of its own thread, so saves made close together
    /// (a double click, «Elegir todos») could land out of order and leave an older cart: only
    /// the last one within 120 ms is sent.
    fn wh_cart_save(&mut self, cx: &mut Context<Self>) {
        // the cart as it is now (the hub may be closed before the save goes)
        let items = self.hub.as_ref().map(|h| h.whs.cart.clone()).unwrap_or_default();
        self.dlx.cart_gen += 1;
        let gen = self.dlx.cart_gen;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(std::time::Duration::from_millis(120)).await;
            let _ = this.update(cx, |m, cx| {
                if m.dlx.cart_gen == gen {
                    m.dl_do("wh_selection", json!({"items": items}), |_, _, _| {}, cx);
                }
            });
        })
        .detach();
        cx.notify();
    }

    fn wh_cart_load(&mut self, cx: &mut Context<Self>) {
        self.dl_do("wh_selection", json!({}), |m, r, cx| {
            if let (Some(h), Ok(v)) = (m.hub.as_mut(), r) {
                h.whs.cart = v.get("items").and_then(Value::as_array).cloned().unwrap_or_default();
                h.wh_picked = h.whs.cart.iter().filter_map(|c| c.get("id").and_then(Value::as_str)).map(String::from).collect();
            }
            cx.notify();
        }, cx);
    }

    /// «7 elegidas · ~48 MB».
    pub fn wh_cart_line(cart: &[Value]) -> String {
        let n = cart.len();
        if n == 0 {
            return String::new();
        }
        let mb = bakin_core::wallhaven::estimate(cart) as f64 / 1_048_576.0;
        format!("{} · ~{} MB", bakin_core::i18n::tn("{n} elegida", "{n} elegidas", n as i64, &[]), (mb.max(0.1) * 10.0).round() / 10.0)
    }

    /// The cart's panel: each wallpaper with its size and mode, all at once, the total, «Descargar», «Vaciar».
    pub(super) fn wh_selection_panel(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let sizes = self.wh_sizes();
        let h = self.hub.as_ref().unwrap();
        let cart = h.whs.cart.clone();
        let mut list = div().id("whsel-list").flex().flex_col().gap(px(tokens::SP_6));
        for (i, c) in cart.iter().enumerate() {
            let id = c.get("id").and_then(Value::as_str).unwrap_or("").to_string();
            let (w, hh) = (c.get("width").and_then(Value::as_u64).unwrap_or(0) as u32, c.get("height").and_then(Value::as_u64).unwrap_or(0) as u32);
            let size = c.get("size").and_then(Value::as_str).unwrap_or("original").to_string();
            let mode = c.get("mode").and_then(Value::as_str).unwrap_or("fill").to_string();
            let mut info = vec![id.clone(), format!("{w}×{hh}")];
            if let Some(sizes) = c.get("have_sizes").and_then(Value::as_array).filter(|a| !a.is_empty()) {
                info.push(format!("{} {}", t("Ya la tienes:"), sizes.iter().filter_map(Value::as_str).map(|s| bakin_core::wallhaven::size_label(bakin_core::wallhaven::Size::parse(s))).collect::<Vec<_>>().join(", ")));
            }
            let tab = 200 + 4 * i as isize;
            let set = |key: &'static str, cx: &mut Context<Self>| {
                let me = cx.entity();
                move |v: &SharedString, _: &mut Window, cx: &mut gpui::App| {
                    let v = v.to_string();
                    me.update(cx, |m, cx| {
                        if let Some(c) = m.hub.as_mut().and_then(|h| h.whs.cart.get_mut(i)) {
                            c[key] = json!(v);
                        }
                        m.wh_cart_save(cx);
                    })
                }
            };
            let mut ss = Select::new(format!("whsel-{i}-size"), tab, t("Medida")).value(size.clone());
            for (v, n) in &sizes {
                ss = ss.option(v.clone(), n.clone());
            }
            let ms = Select::new(format!("whsel-{i}-mode"), tab + 1, t("Modo")).value(mode.clone()).option("fill", t("Llenar")).option("whole", t("Entera"));
            let me = cx.entity();
            let tick_me = cx.entity();
            let tick_id = id.clone();
            let on = h.whs.ticked.contains(&id);
            let mut row = div()
                .id(SharedString::from(format!("whsel-{i}")))
                .flex()
                .items_center()
                .gap(px(tokens::SP_8))
                .child(crate::components::Check::new(SharedString::from(format!("whsel-{i}-tick")), tab + 3, t("Tildar"), if on { crate::components::CheckState::On } else { crate::components::CheckState::Off }).on_change(move |_, _, cx| {
                    let id = tick_id.clone();
                    tick_me.update(cx, |m, cx| {
                        if let Some(h) = m.hub.as_mut() {
                            if !h.whs.ticked.remove(&id) {
                                h.whs.ticked.insert(id);
                            }
                        }
                        cx.notify()
                    })
                }))
                .child(crate::bakin::cover::Cover::new(format!("whsel-{i}-pic"), c.get("thumb").and_then(Value::as_str).and_then(|u| h.thumbs.get(u)).cloned(), 48.0).radius(tokens::R_8).icon(None))
                .child(div().flex().flex_col().flex_1().min_w(px(0.)).child(Label::new(format!("whsel-{i}-info"), info.join(" · ")).size(tokens::FS_12)))
                .child(ss.on_change(set("size", cx)))
                .child(ms.on_change(set("mode", cx)))
                .child(Chip::new(format!("whsel-{i}-x"), tab + 2, "✕").title(t("Quitar de la selección")).on_click(move |_, _, cx| {
                    me.update(cx, |m, cx| {
                        if let Some(h) = m.hub.as_mut() {
                            if i < h.whs.cart.len() {
                                let c = h.whs.cart.remove(i);
                                if let Some(id) = c.get("id").and_then(Value::as_str) {
                                    h.wh_picked.remove(id);
                                }
                            }
                        }
                        m.wh_cart_save(cx);
                    })
                }));
            // «Llenar» cutting more than 15 %: said on its row (the framing is in Imágenes › visor)
            if let Some(s) = bakin_core::wallhaven::Size::parse(&size) {
                let loss = bakin_core::wallhaven::crop_loss(w, hh, s.w, s.h);
                if mode == "fill" && loss > bakin_core::wallhaven::CROP_WARN {
                    row = row.child(Label::new(format!("whsel-{i}-crop"), bakin_core::i18n::tr_vars("recorta {p} %", &[("p", &((loss * 100.0).round() as i64))])).size(tokens::FS_12));
                }
                if w > 0 && w < s.w && hh < s.h {
                    row = row.child(Label::new(format!("whsel-{i}-small"), t("más chico que lo pedido: queda el original")).muted().size(tokens::FS_12));
                }
            }
            list = list.child(row);
        }
        // «para todas» or, with rows ticked, «para las tildadas» (docs/research › rule 4)
        let some = h.whs.ticked.iter().filter(|id| cart.iter().any(|c| c.get("id").and_then(Value::as_str) == Some(id.as_str()))).count();
        let (size_label, mode_label) = if some > 0 {
            (bakin_core::i18n::tn("Medida para la tildada…", "Medida para las {n} tildadas…", some as i64, &[]), bakin_core::i18n::tn("Modo para la tildada…", "Modo para las {n} tildadas…", some as i64, &[]))
        } else {
            (t("Medida para todas…").to_string(), t("Modo para todas…").to_string())
        };
        let bulk = |key: &'static str, cx: &mut Context<Self>| {
            let me = cx.entity();
            move |v: &SharedString, _: &mut Window, cx: &mut gpui::App| {
                let v = v.to_string();
                if v.is_empty() {
                    return;
                }
                me.update(cx, |m, cx| {
                    if let Some(h) = m.hub.as_mut() {
                        let only = !h.whs.ticked.is_empty() && h.whs.cart.iter().any(|c| c.get("id").and_then(Value::as_str).is_some_and(|i| h.whs.ticked.contains(i)));
                        for c in h.whs.cart.iter_mut() {
                            if !only || c.get("id").and_then(Value::as_str).is_some_and(|i| h.whs.ticked.contains(i)) {
                                c[key] = json!(v);
                            }
                        }
                    }
                    m.wh_cart_save(cx);
                })
            }
        };
        let mut all = Select::new("whsel-all-size", 190, size_label.clone()).value("");
        all = all.option("", size_label);
        for (v, n) in &sizes {
            all = all.option(v.clone(), n.clone());
        }
        let all = all.on_change(bulk("size", cx));
        let all_mode = Select::new("whsel-all-mode", 191, mode_label.clone()).value("").option("", mode_label).option("fill", t("Llenar")).option("whole", t("Entera")).on_change(bulk("mode", cx));
        let me_t = cx.entity();
        let tick_all = Chip::new("whsel-tick-all", 192, if some > 0 { t("Destildar") } else { t("Tildar todas") }).plain(true).disabled(cart.is_empty()).on_click(move |_, _, cx| {
            me_t.update(cx, |m, cx| {
                if let Some(h) = m.hub.as_mut() {
                    if h.whs.ticked.is_empty() {
                        h.whs.ticked = h.whs.cart.iter().filter_map(|c| c.get("id").and_then(Value::as_str)).map(String::from).collect();
                    } else {
                        h.whs.ticked.clear();
                    }
                }
                cx.notify()
            })
        });
        let (me, me2, me3) = (cx.entity(), cx.entity(), cx.entity());
        let empty = cart.is_empty();
        div()
            .flex()
            .flex_col()
            .gap(px(tokens::SP_8))
            .child(Label::new("whsel-title", t("Selección")).size(tokens::FS_16).weight(gpui::FontWeight::SEMIBOLD))
            .child(Label::new("whsel-total", if empty { t("Nada elegido todavía: tilda fondos en la búsqueda.").to_string() } else { Self::wh_cart_line(&cart) }).muted().size(tokens::FS_12))
            .child(div().flex().flex_wrap().items_center().gap(px(tokens::SP_8)).child(tick_all).child(all).child(all_mode))
            .child(list)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(tokens::SP_8))
                    .child(Button::new("whsel-download", 196, t("Descargar")).primary(true).disabled(empty).on_click(move |_, _, cx| me.update(cx, |m, cx| m.wh_download(cx))))
                    .child(Chip::new("whsel-empty", 197, t("Vaciar")).disabled(empty).on_click(move |_, _, cx| {
                        me2.update(cx, |m, cx| {
                            if let Some(h) = m.hub.as_mut() {
                                h.whs.cart.clear();
                                h.wh_picked.clear();
                            }
                            m.wh_cart_save(cx);
                        })
                    }))
                    .child(Chip::new("whsel-back", 198, t("Volver")).on_click(move |_, _, cx| me3.update(cx, |m, cx| m.hub_back(cx)))),
            )
            .into_any_element()
    }

    /// «Descargar» (the cart): asks once if some are already there in that size (rule 2).
    fn wh_download(&mut self, cx: &mut Context<Self>) {
        let Some(h) = self.hub.as_ref() else { return };
        let wants: Vec<Value> = h.whs.cart.iter().map(|c| json!({"id": c.get("id"), "size": c.get("size").cloned().unwrap_or(json!("original")), "mode": c.get("mode").cloned().unwrap_or(json!("fill"))})).collect();
        self.wh_queue(wants, "ask", Vec::new(), cx);
    }

    fn wh_queue(&mut self, wants: Vec<Value>, on: &str, skip: Vec<usize>, cx: &mut Context<Self>) {
        let n = wants.len();
        let label = self.hub_input("wh", cx).filter(|q| !q.trim().is_empty()).map(|q| q.trim().to_string()).unwrap_or_else(|| "Selección".into());
        let p = json!({"wants": wants.clone(), "on_exists": on, "skip": skip, "label": label});
        self.dl_do("wh_queue", p, move |m, r, cx| {
            match r {
                Ok(v) if v.get("ask").and_then(Value::as_bool) == Some(true) => {
                    if let Some(h) = m.hub.as_mut() {
                        h.whs.ask = Some(json!({"wants": wants, "repeated": v.get("repeated").cloned().unwrap_or(json!([])), "each": false, "no": []}));
                        h.panel = Some("ask".into());
                    }
                }
                Ok(v) if v.get("ok").and_then(Value::as_bool) == Some(true) => {
                    let q = v.get("queued").and_then(Value::as_u64).unwrap_or(0);
                    let s = v.get("skipped").and_then(Value::as_u64).unwrap_or(0);
                    let mut msg = bakin_core::i18n::tn("{n} fondo en cola. Quedan en Imágenes, en la colección «Wallhaven».", "{n} fondos en cola. Quedan en Imágenes, en la colección «Wallhaven».", q as i64, &[]);
                    if s > 0 {
                        msg.push_str(&format!(" {}", bakin_core::i18n::tn("{n} ya la tenías.", "{n} ya las tenías.", s as i64, &[])));
                    }
                    m.show_toast(msg, cx);
                    if let Some(h) = m.hub.as_mut() {
                        h.whs.cart.clear();
                        h.wh_picked.clear();
                        h.whs.ask = None;
                        h.panel = None;
                    }
                    m.wh_cart_save(cx);
                    let _ = n;
                }
                other => m.dl_toast(&other, None, cx),
            }
            cx.notify();
        }, cx);
    }

    /// The one question: «Ya tienes este fondo en 1920×1080. ¿Reemplazarlo?», or for a batch «3 ya las
    /// tienes en esa medida» with «Reemplazar todas», «Saltear esas», «Elegir una por una».
    pub(super) fn wh_ask_panel(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let Some(ask) = self.hub.as_ref().and_then(|h| h.whs.ask.clone()) else { return div().into_any_element() };
        let rep = ask["repeated"].as_array().cloned().unwrap_or_default();
        let wants = ask["wants"].as_array().cloned().unwrap_or_default();
        let one = rep.len() == 1;
        let text = if one {
            bakin_core::i18n::tr_vars("Ya tienes este fondo en {size}. ¿Reemplazarlo?", &[("size", &rep[0]["size"].as_str().unwrap_or(""))])
        } else {
            bakin_core::i18n::tn("{n} ya la tienes en esa medida.", "{n} ya las tienes en esa medida.", rep.len() as i64, &[])
        };
        let mut col = div().id("wh-ask").flex().flex_col().gap(px(tokens::SP_8)).child(Label::new("wh-ask-text", text).weight(gpui::FontWeight::SEMIBOLD)).child(Label::new("wh-ask-hint", t("Reemplazar manda el archivo anterior a la Papelera y conserva sus tags y su favorito.")).muted().size(tokens::FS_12));
        let go = |on: &'static str, cx: &mut Context<Self>| {
            let me = cx.entity();
            let wants = wants.clone();
            move |_: &gpui::ClickEvent, _: &mut Window, cx: &mut gpui::App| {
                let wants = wants.clone();
                me.update(cx, |m, cx| m.wh_queue(wants, on, Vec::new(), cx))
            }
        };
        if ask["each"].as_bool() == Some(true) {
            let no: Vec<u64> = ask["no"].as_array().into_iter().flatten().filter_map(Value::as_u64).collect();
            for (k, r) in rep.iter().enumerate() {
                let idx = r["index"].as_u64().unwrap_or(0);
                let me = cx.entity();
                col = col.child(ToggleRow::new(format!("wh-ask-{k}"), 140 + k as isize, format!("{} · {}", r["id"].as_str().unwrap_or(""), r["size"].as_str().unwrap_or("")), !no.contains(&idx)).hint(t("Prendido: reemplazar")).on_toggle(move |on, _, cx| {
                    me.update(cx, |m, cx| {
                        if let Some(a) = m.hub.as_mut().and_then(|h| h.whs.ask.as_mut()) {
                            let mut no: Vec<u64> = a["no"].as_array().into_iter().flatten().filter_map(Value::as_u64).filter(|x| *x != idx).collect();
                            if !on {
                                no.push(idx);
                            }
                            a["no"] = json!(no);
                        }
                        cx.notify();
                    })
                }));
            }
            let me = cx.entity();
            let wants2 = wants.clone();
            col = col.child(div().flex().gap(px(tokens::SP_8)).child(Button::new("wh-ask-go", 180, t("Listo")).primary(true).on_click(move |_, _, cx| {
                let wants = wants2.clone();
                me.update(cx, |m, cx| {
                    let no: Vec<usize> = m.hub.as_ref().and_then(|h| h.whs.ask.as_ref()).and_then(|a| a["no"].as_array().cloned()).unwrap_or_default().iter().filter_map(Value::as_u64).map(|x| x as usize).collect();
                    m.wh_queue(wants, "each", no, cx)
                })
            })));
        } else if one {
            let me = cx.entity();
            col = col.child(
                div()
                    .flex()
                    .gap(px(tokens::SP_8))
                    .child(Button::new("wh-ask-replace", 180, t("Reemplazar")).primary(true).on_click(go("replace", cx)))
                    .child(Chip::new("wh-ask-no", 181, t("No")).on_click(move |_, _, cx| {
                        me.update(cx, |m, cx| {
                            // «No»: the others still go (another size, or new ones); this one stays as it is
                            let wants = m.hub.as_ref().and_then(|h| h.whs.ask.as_ref()).and_then(|a| a["wants"].as_array().cloned()).unwrap_or_default();
                            if wants.len() > 1 {
                                m.wh_queue(wants, "skip", Vec::new(), cx);
                            } else if let Some(h) = m.hub.as_mut() {
                                h.whs.ask = None;
                                h.panel = None;
                                cx.notify();
                            }
                        })
                    })),
            );
        } else {
            let me = cx.entity();
            col = col.child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(tokens::SP_8))
                    .child(Button::new("wh-ask-replace", 180, t("Reemplazar todas")).primary(true).on_click(go("replace", cx)))
                    .child(Chip::new("wh-ask-skip", 181, t("Saltear esas")).on_click(go("skip", cx)))
                    .child(Chip::new("wh-ask-each", 182, t("Elegir una por una")).on_click(move |_, _, cx| {
                        me.update(cx, |m, cx| {
                            if let Some(a) = m.hub.as_mut().and_then(|h| h.whs.ask.as_mut()) {
                                a["each"] = json!(true);
                            }
                            cx.notify();
                        })
                    })),
            );
        }
        col.into_any_element()
    }

    // ------------------------------------------------------------------ Herramientas

    fn tools_load(&mut self, cx: &mut Context<Self>) {
        self.dl_do("tools_status", json!({}), |m, r, _| {
            if let (Some(h), Ok(v)) = (m.hub.as_mut(), r) {
                h.tools = Some(v);
            }
        }, cx);
        self.dl_do("media_settings", json!({}), |m, r, _| {
            if let (Some(h), Ok(v)) = (m.hub.as_mut(), r) {
                h.settings = Some(v);
            }
        }, cx);
    }

    pub(super) fn hub_tools(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let h = self.hub.as_ref().unwrap();
        let progress = self.dl.call("tools_progress", json!({})).unwrap_or(Value::Null);
        let busy = progress.get("busy").and_then(Value::as_bool).unwrap_or(false);
        // `#tools-dialog` (34rem): the line about where they come from, the list, the switches, the buttons
        let mut col = div().flex().flex_col().gap(px(tokens::SP_16)).min_w(px(0.)).child(super::dl_kit::hint("tl-lead", t("Bakin baja estas herramientas de sus sitios oficiales en GitHub y comprueba su checksum antes de usarlas. yt-dlp se actualiza solo, porque los sitios cambian seguido.")));
        let tools = h.tools.clone().unwrap_or(Value::Null);
        let (mut missing, mut updates) = (false, false);
        let mut list = div().id("tl-list").flex().flex_col().gap(px(tokens::SP_8));
        for name in TOOL_NAMES {
            let tl = &tools[name];
            let installed = tl.get("installed").and_then(Value::as_bool).unwrap_or(false);
            let update = tl.get("update").and_then(Value::as_bool).unwrap_or(false);
            missing |= !installed;
            updates |= update;
            // «2026.10.26 · administrada por Bakin», «del sistema (C:/…)», «No instalada · 23 MB»
            let meta = if installed {
                let v = tl.get("version").and_then(Value::as_str).unwrap_or("?");
                let from = if tl.get("managed").and_then(Value::as_bool).unwrap_or(false) {
                    t("administrada por Bakin").to_string()
                } else {
                    bakin_core::i18n::tr_vars("del sistema ({path})", &[("path", &tl.get("path").and_then(Value::as_str).unwrap_or(""))]).replace(" ()", "")
                };
                format!("{v} · {from}")
            } else {
                bakin_core::i18n::tr_vars("No instalada · {size}", &[("size", &tl.get("size").and_then(Value::as_str).unwrap_or(""))])
            };
            let label = match name {
                "ffmpeg" => "ffmpeg + ffprobe".to_string(),
                "deno" => t("Deno (resuelve los desafíos de YouTube)").to_string(),
                n => n.to_string(),
            };
            let badge = if !installed {
                Badge::new(format!("tl-{name}-badge"), t("Falta")).tone(Tone::Warning)
            } else if update {
                Badge::new(format!("tl-{name}-badge"), t("Hay versión nueva")).tone(Tone::Info)
            } else {
                // «Lista» is «ready» here, not a list (the shared table says «List»: B13 final, C798)
                let ready = if bakin_core::i18n::lang() == bakin_core::i18n::Lang::En { "Ready" } else { "Lista" };
                Badge::new(format!("tl-{name}-badge"), ready).tone(Tone::Success)
            };
            let mut body = div().flex().flex_col().gap(px(tokens::SP_4)).flex_1().min_w(px(0.)).child(Label::new(format!("tl-{name}"), label).size(tokens::FS_16).weight(gpui::FontWeight::SEMIBOLD)).child(div().id(SharedString::from(format!("tl-{name}-meta-box"))).relative().text_size(px(13.333)).text_color(crate::color(tokens::GM_INK_MUTED)).child(meta.clone()).child(registry::overlay(Meta::new(format!("tl-{name}-meta"), Role::Label).label(meta))));
            if let Some(p) = progress.get("progress").and_then(|p| p.get(name)) {
                let done = p.get("done").and_then(Value::as_f64).unwrap_or(0.0);
                let total = p.get("total").and_then(Value::as_f64).filter(|t| *t > 0.0);
                body = body.child(Meter::new(format!("tl-{name}-meter"), bakin_core::i18n::tr_vars("Bajando {name}", &[("name", &name)]), total.map(|t| (done / t) as f32)));
            }
            // `.tool-row`: radius 16, `--c-fill-2` with a faint line inside
            list = list.child(div().id(SharedString::from(format!("tl-row-{name}"))).flex().items_center().gap(px(tokens::SP_12)).px(px(tokens::SP_12)).py(px(tokens::SP_10)).rounded(px(tokens::R_16)).bg(crate::color(tokens::C_FILL_2)).border_1().border_color(crate::color(0xffffff0d)).child(body).child(badge));
        }
        col = col.child(list);
        let label = if missing { t("Instalar lo que falta") } else if updates { t("Actualizar") } else { t("Reinstalar todo") };
        let names: Vec<String> = TOOL_NAMES.iter().copied().filter(|n| !tools[*n].get("installed").and_then(Value::as_bool).unwrap_or(false) || tools[*n].get("update").and_then(Value::as_bool).unwrap_or(false)).map(String::from).collect();
        let me = cx.entity();
        let install = Chip::new("tl-install", 121, label).primary(true).font(tokens::FS_16).disabled(busy).on_click(move |_, _, cx| {
            let names = names.clone();
            me.update(cx, |m, cx| {
                m.dl_do("tools_install", json!({"names": names}), |m, r, cx| m.dl_toast(&r, Some("Bajando las herramientas: lo ves en Descargas › Ver el registro."), cx), cx);
            })
        });
        let me = cx.entity();
        let check = Chip::new("tl-check", 120, t("Buscar actualizaciones")).plain(true).font(tokens::FS_16).on_click(move |_, _, cx| {
            me.update(cx, |m, cx| {
                m.dl_do("tools_check", json!({}), |m, r, cx| match r {
                    Ok(v) => {
                        let any = v.get("updates").and_then(Value::as_object).is_some_and(|u| u.values().any(|x| x.as_bool() == Some(true)));
                        let mut tools = v.get("tools").cloned().unwrap_or(Value::Null);
                        for (n, up) in v.get("updates").and_then(Value::as_object).into_iter().flatten() {
                            if let Some(o) = tools.get_mut(n).and_then(Value::as_object_mut) {
                                o.insert("update".into(), json!(up.as_bool() == Some(true)));
                            }
                        }
                        if let Some(h) = m.hub.as_mut() {
                            h.tools = Some(tools);
                        }
                        m.show_toast(if any { t("Hay actualizaciones: toca «Actualizar».") } else { t("Todo al día.") }, cx);
                    }
                    Err(e) => m.show_toast(e, cx),
                }, cx)
            })
        });
        let st = h.settings.clone().unwrap_or(Value::Null);
        let toggle = |id: &'static str, tab: isize, key: &'static str, title: &str, hint: &str, cx: &mut Context<Self>| {
            let me = cx.entity();
            ToggleRow::new(id, tab, t(title), st.get(key).and_then(Value::as_bool).unwrap_or(false)).hint(t(hint)).on_toggle(move |on, _, cx| {
                me.update(cx, |m, cx| {
                    if let Some(s) = m.hub.as_mut().and_then(|h| h.settings.as_mut()) {
                        s[key] = json!(on);
                    }
                    m.dl_do("media_set_option", json!({"key": key, "value": on}), |_, _, _| {}, cx);
                })
            })
        };
        let auto = toggle("tl-auto", 122, "auto_update", "Actualizar yt-dlp automáticamente", "Al abrir Bakin, si hay una versión nueva.", cx);
        let verbose = toggle("tl-verbose", 123, "verbose", "Mostrar salida completa de yt-dlp", "En el registro de Descargas, sin filtrar (para diagnosticar).", cx);
        let me = cx.entity();
        col.child(auto)
            .child(verbose)
            .child(div().flex().flex_wrap().items_center().justify_end().gap(px(tokens::SP_8)).mt(px(tokens::SP_4)).child(check).child(install).child(Chip::new("tl-close", 124, t("Cerrar")).plain(true).font(tokens::FS_16).on_click(move |_, _, cx| me.update(cx, |m, cx| m.hub_back(cx)))))
            .into_any_element()
    }
}

/// What a follow's last check brought: «2 nuevos · 1 ya estaba · 1 falló (El video es privado.)».
pub fn history_line(h: &Value) -> String {
    let n = |k: &str| h.get(k).and_then(Value::as_i64).unwrap_or(0);
    let failed = h.get("failed").and_then(Value::as_array).cloned().unwrap_or_default();
    let mut parts = vec![bakin_core::i18n::tn("{n} nuevo", "{n} nuevos", n("new"), &[])];
    if n("skipped") > 0 {
        parts.push(bakin_core::i18n::tn("{n} ya estaba", "{n} ya estaban", n("skipped"), &[]));
    }
    if !failed.is_empty() {
        let why = failed.first().and_then(Value::as_str).unwrap_or("");
        parts.push(format!("{} ({why})", bakin_core::i18n::tn("{n} falló", "{n} fallaron", failed.len() as i64, &[])));
    }
    if h.get("outcome").and_then(Value::as_str) == Some("error") {
        parts = vec![t("falló la revisión").to_string()];
    }
    parts.join(" · ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_follows_history_in_a_line() {
        let h = json!({"outcome": "ok", "new": 2, "skipped": 1, "failed": ["El video es privado."]});
        assert_eq!(history_line(&h), "2 nuevos · 1 ya estaba · 1 falló (El video es privado.)");
        assert_eq!(history_line(&json!({"new": 0})), "0 nuevos");
    }

    #[test]
    fn whats_left_today() {
        assert_eq!(today_left(3, None), "");
        assert_eq!(today_left(3, Some((10, 50))), "hoy quedan 40");
        assert_eq!(today_left(45, Some((10, 50))), "hoy quedan 40: el resto sigue mañana");
    }

    #[test]
    fn spotify_rows_pick_by_hand() {
        let mut sp = SpotifyList { tracks: vec![json!({}), json!({}), json!({})], ..Default::default() };
        sp.found.insert(0, json!({"verdict": "sure", "match": {"title": "A", "artist": "x"}, "alternatives": [{"title": "B"}]}));
        sp.found.insert(1, json!({"verdict": "doubt", "match": {"title": "C"}, "alternatives": []}));
        sp.found.insert(2, json!({"verdict": "none", "match": null, "alternatives": [{"title": "D"}]}));
        assert!(sp.ticked(0) && !sp.ticked(1) && !sp.ticked(2));
        sp.picked.insert(2, 0);
        assert_eq!(sp.pick(2).unwrap()["title"], "D");
        assert!(sp.ticked(2));
        sp.picked.insert(0, 1);
        assert_eq!(sp.chosen().iter().map(|c| c["title"].as_str().unwrap()).collect::<Vec<_>>(), ["B", "D"]);
    }
}
