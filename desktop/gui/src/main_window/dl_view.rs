//! Descargas (PAR §13), Convertir (PAR §14) and the «Descargar» hub (PAR §12) on the native
//! window (PLAN-1.0 α6 D4–D6), over [`Downloads`](super::dl_data::Downloads), drawn like the web
//! (B13: docs/research/2026-11-13-b13-descargas.md).
//!
//! * Descargas: the sidebar's summary (`#side-downloads`); the card with «Hoy: {today} de
//!   {limit}», «Pausar» / «Reanudar» (hidden with nothing), «Limpiar las listas»; the pause banner;
//!   «Bajando ahora», «Siguiente (n)», «Con problemas (n)», «Listas · hoy (n)», or the empty line
//!   with «Descargar»; then the «Seguidos» card and «Ver el registro» under them.
//! * Convertir: the sidebar's options (`#side-convert`: type and format, the picture's quality and
//!   size, the sound's kbps, the video's quality and height, where to save, metadata) and the card
//!   that takes files dropped from Explorer, its list and «Convertir {n} a {X}».
//! * The hub: `.scope` entries with their icons at the left; «Buscar música» (the catalogue in the
//!   Python sidecar), «Desde Spotify», «Fondos de Wallhaven» and «Un enlace» (the link box with its
//!   choices under it: «Elegir formato y preset…», «Descargar …», «Seguir…»). Nothing is queued
//!   without the user's click (PAR §28.36). Presets and Herramientas are their own dialogs.

use std::collections::BTreeSet;

use gpui::{div, prelude::*, px, AnyElement, Context, Entity, Focusable, SharedString, Subscription, Window};
use gpui_kit::component::input::{InputEvent, InputState};
use serde_json::{json, Value};

use super::dl_data::Snapshot;
use super::dl_kit::{self, chip_group, h3, hint, scope_row, search_field, side_card};
use super::{t, Layout, MainWindow};
use crate::bakin::download_row::{DownloadAction, DownloadRow, Tone};
use crate::bakin::drop_zone::DropZone;
use crate::bakin::icons;
use crate::bakin::pause_banner::PauseBanner;
use crate::components::{Chip, Dialog, Label, Log, LogLine, Quantity, Search, SearchResult, Select, Surface, ToggleRow};
use crate::registry::{self, Meta, Role};
use crate::{color, tokens};

/// The hub's state while it's open.
pub struct Hub {
    pub section: SharedString,
    /// «Un enlace»'s box, «Buscar música»'s, Wallhaven's tags and «Desde Spotify»'s link.
    pub link: Option<Entity<InputState>>,
    pub query: Option<Entity<InputState>>,
    pub wh_q: Option<Entity<InputState>>,
    pub sp_link: Option<Entity<InputState>>,
    pub subs: Vec<Subscription>,
    /// Put the focus in the section's box on the next draw (it opened, or its entry was chosen).
    pub focus: bool,
    /// A link pasted or dropped: put in the box on first draw.
    pub initial: Option<SharedString>,
    /// «Un enlace»: the choice under the box that's selected, whether the choices show, and
    /// «Elegir formato y preset…» picked (the analysis, the preset and «Descargar» under it).
    pub pick: usize,
    pub link_open: bool,
    pub picking: bool,
    pub analysis: Option<Value>,
    pub preset: SharedString,
    pub presets: Vec<(SharedString, SharedString)>,
    /// `media_settings` as it came (the presets' formats, `site_prefs`, `default_preset`).
    pub media: Value,
    pub results: Vec<Value>,
    /// «Buscar música»: what to look for (songs, albums, artists, playlists), the kind the
    /// results are, the page opened from a tile (an album, an artist, a playlist), and the cards
    /// picked (kind:id → the card), from the results or from a page.
    pub cat_kind: SharedString,
    pub results_kind: SharedString,
    pub cat_page: Option<Value>,
    pub searched: bool,
    pub picked: std::collections::BTreeMap<String, Value>,
    pub busy: bool,
    pub note: Option<SharedString>,
    /// Over the section: `tools` (Herramientas), `presets` (the list), `preset` (editing one),
    /// Wallhaven's `selection` and `ask`.
    pub panel: Option<SharedString>,
    /// Remote thumbnails: url → the image cache's key.
    pub thumbs: std::collections::HashMap<String, SharedString>,
    /// «Desde Spotify»: the list's name, its songs, and what each one found.
    pub sp: Option<super::dl_more::SpotifyList>,
    /// «Fondos de Wallhaven»: the results and the ones picked.
    pub wh: Vec<Value>,
    pub wh_picked: BTreeSet<String>,
    /// Its filters, pages, the monitors and «Mis colecciones».
    pub whs: super::dl_more::WhState,
    /// Herramientas: `tools_status` and the auto-update / verbose switches.
    pub tools: Option<Value>,
    /// The presets' list (`media_settings`), and the one being edited.
    pub settings: Option<Value>,
    /// `#media-dialog`, `#follow-dialog` and `#preset-dialog` (dl_dialogs.rs), and a preset or a
    /// picked path waiting for the next draw (their boxes need the window).
    pub md: Option<super::dl_dialogs::MediaDialog>,
    pub fw: Option<super::dl_dialogs::FollowDialog>,
    pub ps: Option<super::dl_dialogs::PresetForm>,
    pub ps_pending: Option<Value>,
    pub ps_path: Option<(String, String)>,
}

impl Hub {
    pub fn new(section: SharedString, text: Option<SharedString>) -> Hub {
        Hub {
            section,
            link: None,
            query: None,
            wh_q: None,
            sp_link: None,
            subs: Vec::new(),
            focus: true,
            initial: text,
            pick: 0,
            link_open: true,
            picking: false,
            analysis: None,
            preset: SharedString::default(),
            presets: Vec::new(),
            media: Value::Null,
            results: Vec::new(),
            cat_kind: "songs".into(),
            results_kind: "songs".into(),
            cat_page: None,
            searched: false,
            picked: Default::default(),
            busy: false,
            note: None,
            panel: None,
            thumbs: Default::default(),
            sp: None,
            wh: Vec::new(),
            wh_picked: BTreeSet::new(),
            whs: Default::default(),
            tools: None,
            settings: None,
            md: None,
            fw: None,
            ps: None,
            ps_pending: None,
            ps_path: None,
        }
    }
}

/// Convertir's options (`cvOptions`) and Descargas' summary, kept while the window lives.
pub struct DlExtra {
    pub cv_quality: f64,
    pub cv_size: SharedString,
    pub cv_aq: SharedString,
    pub cv_vq: SharedString,
    pub cv_height: SharedString,
    /// `same` | `folder`
    pub cv_where: SharedString,
    pub cv_outdir: Option<Entity<InputState>>,
    /// A folder picked, put in the box on the next draw (setting it needs the window).
    pub cv_outdir_pick: Option<String>,
    pub cv_meta: bool,
    /// The folder downloads go to and `media_settings` (the default preset, the limit, the hours).
    pub summary: Option<(String, Value)>,
    /// The last ended job already toasted (`Finished::seq`; `set_downloads` starts it at the
    /// queue's, so what ended before isn't toasted).
    pub finished_seen: u64,
    /// The web's `DONE`: per lane, when its «Listo» toast last grew, and its counts.
    pub done_lanes: std::collections::HashMap<String, (std::time::Instant, u64, u64)>,
    /// Bumped by each change of Wallhaven's cart: only the last one is saved (`wh_cart_save`).
    pub cart_gen: u64,
}

impl Default for DlExtra {
    fn default() -> Self {
        DlExtra {
            cv_quality: 90.0,
            cv_size: "0".into(),
            cv_aq: "0".into(),
            cv_vq: "high".into(),
            cv_height: "0".into(),
            cv_where: "same".into(),
            cv_outdir: None,
            cv_outdir_pick: None,
            cv_meta: true,
            summary: None,
            finished_seen: 0,
            done_lanes: Default::default(),
            cart_gen: 0,
        }
    }
}

/// The hub's width (`#download-hub`: 72rem).
pub const HUB_WIDE: f32 = 1152.0;
pub const HUB_SECTIONS: [(&str, &str); 4] = [("catalog", "Buscar música"), ("spotify", "Desde Spotify"), ("wallhaven", "Fondos de Wallhaven"), ("link", "Un enlace")];
pub const CONVERT_KINDS: [(&str, &str); 3] = [("image", "Imagen"), ("audio", "Audio"), ("video", "Video")];

fn hub_icon(section: &str) -> &'static str {
    match section {
        "catalog" => dl_kit::ICON_CATALOG,
        "spotify" => dl_kit::ICON_SPOTIFY,
        "wallhaven" => dl_kit::ICON_WALLHAVEN,
        _ => dl_kit::ICON_LINK,
    }
}

fn kind_icon(kind: &str) -> &'static str {
    match kind {
        "convert" => icons::DL_MEDIA,
        "wallhaven" => icons::DL_WALLHAVEN,
        _ => icons::DL_MEDIA,
    }
}

/// `CV_LABEL`: how a format is written.
pub fn cv_label(f: &str) -> String {
    match f {
        "webp" => "WebP".into(),
        "webm" => "WebM".into(),
        other => other.to_uppercase(),
    }
}

/// `CV_HINT`: a line about the format chosen.
fn cv_hint(f: &str) -> &'static str {
    match f {
        "jpg" => "Compatible con todo; sin transparencia (se rellena con blanco).",
        "png" => "Sin pérdida; archivos más grandes.",
        "webp" => "Mucho más liviano que JPG con la misma calidad.",
        "avif" => "El más liviano; algunos programas viejos no lo abren.",
        "mp3" => "Universal.",
        "m4a" => "AAC: mejor que MP3 al mismo bitrate.",
        "opus" => "La mejor relación calidad/tamaño.",
        "flac" => "Sin pérdida.",
        "ogg" => "Vorbis, open source.",
        "wav" => "Sin comprimir: muy grande.",
        "mp4" => "H.264 + AAC: se reproduce en todos lados.",
        "webm" => "VP9 + Opus: liviano, ideal para la web.",
        "mkv" => "Sin cambiar la resolución, solo cambia el contenedor: instantáneo y sin pérdida.",
        "gif" => "Animación sin sonido (12 fps).",
        _ => "",
    }
}

/// `formatLabel`: «OPUS», «audio original», «Video ≤1080p».
pub fn format_label(p: &Value) -> String {
    if p.get("mode").and_then(Value::as_str) == Some("video") {
        match p.get("video_max_height").and_then(Value::as_i64).unwrap_or(0) {
            0 => "Video".into(),
            h => format!("Video ≤{h}p"),
        }
    } else {
        match p.get("audio_format").and_then(Value::as_str).unwrap_or("") {
            "best" => t("audio original").to_string(),
            f => f.to_uppercase(),
        }
    }
}

/// One choice under «Un enlace»'s box (`actionsFor`): what it does, its title and its line.
#[derive(Clone, Debug, PartialEq)]
pub struct LinkAction {
    /// pick | download | follow | spotify | liked
    pub mode: &'static str,
    pub label: String,
    pub hint: String,
    pub urls: Vec<String>,
}

pub fn is_wallhaven(v: &str) -> bool {
    let low = v.trim().to_lowercase();
    let rest = low.trim_start_matches("https://").trim_start_matches("http://").trim_start_matches("www.");
    ["wallhaven.cc/w", "wallhaven.cc/search", "wallhaven.cc/toplist", "wallhaven.cc/latest", "wallhaven.cc/hot", "wallhaven.cc/random", "whvn.cc/", "w.wallhaven.cc/full/"].iter().any(|p| rest.starts_with(p))
        || (rest.starts_with("wallhaven.cc/user/") && rest.contains("/favorites"))
}

/// `classifyMany`: the links in what was pasted (spaces, commas, or glued «http» after «http»).
pub fn links_in(raw: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for part in raw.split(|c: char| c.is_whitespace() || c == ',' || c == ';') {
        let mut starts: Vec<usize> = part.match_indices("http://").chain(part.match_indices("https://")).map(|(i, _)| i).filter(|&i| i > 0).collect();
        starts.sort_unstable();
        let mut from = 0;
        for s in starts.into_iter().chain(std::iter::once(part.len())) {
            let piece = &part[from..s];
            from = s;
            if (super::is_link(piece) || is_wallhaven(piece)) && !out.iter().any(|x| x == piece) {
                out.push(piece.to_string());
            }
        }
    }
    out
}

/// `labelFor`: the link without its scheme, 60 characters.
fn label_for(u: &str) -> String {
    u.trim_start_matches("https://").trim_start_matches("http://").trim_start_matches("www.").chars().take(60).collect()
}

/// «Seguidos» empty: how to follow (C931: «…una búsqueda de Wallhaven, desde su ⋯.» read oddly).
pub const FOLLOW_HINT: &str = "Para seguir un canal o una playlist, pega el enlace en «Descargar» y elige «Seguir…». Para una búsqueda de Wallhaven, usa «Seguir esta búsqueda…» en el menú ⋯ de la búsqueda. Bakin revisa cada tanto y baja solo lo nuevo, aunque la ventana esté cerrada.";

impl MainWindow {
    /// An action of the downloads, off the window's thread; `then` gets the answer on it.
    pub fn dl_do(&mut self, method: &str, params: Value, then: impl FnOnce(&mut MainWindow, Result<Value, String>, &mut Context<Self>) + 'static, cx: &mut Context<Self>) {
        let (tx, rx) = futures::channel::oneshot::channel();
        self.did(format!("descargas {method}"));
        self.dl.call_async(method, params, Box::new(move |r| {
            let _ = tx.send(r);
        }));
        cx.spawn(async move |this, cx| {
            let r = rx.await.unwrap_or_else(|_| Err(t("El motor no está disponible.").to_string()));
            let _ = this.update(cx, |m, cx| {
                then(m, r, cx);
                cx.notify();
            });
        })
        .detach();
    }

    /// The answer's error as a toast, or `ok`.
    pub(super) fn dl_toast(&mut self, r: &Result<Value, String>, ok: Option<&str>, cx: &mut Context<Self>) {
        match r {
            Err(e) => self.show_toast(e.clone(), cx),
            Ok(v) if v.get("ok").and_then(Value::as_bool) == Some(false) => {
                let e = v.get("error").and_then(Value::as_str).unwrap_or("No se pudo.").to_string();
                self.show_toast(t(&e).to_string(), cx)
            }
            Ok(_) => {
                if let Some(t) = ok {
                    self.show_toast(super::t(t), cx)
                }
            }
        }
    }

    // ------------------------------------------------------------------ Descargas

    /// The content column of Descargas: its card, «Seguidos», «Ver el registro».
    pub(super) fn render_downloads(&mut self, layout: Layout, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let stacked = rows_stacked(layout);
        if self.dl_follows.is_none() {
            self.dl_follows = Some(Vec::new());
            self.follows_load(cx);
        }
        let snap: Snapshot = self.dl.snapshot();
        // the card's head (`.card-head`): «Descargas» and today's count, «Pausar», «Limpiar»
        let mut heading = div().flex().items_baseline().gap(px(tokens::SP_12)).min_w(px(0.)).child(Label::new("lib-title", t("Descargas")).size(tokens::FS_16).weight(gpui::FontWeight::SEMIBOLD));
        if let Some((today, limit)) = snap.today {
            heading = heading.child(Label::new("dl-today", bakin_core::i18n::tr_vars("Hoy: {today} de {limit}", &[("today", &today.to_string()), ("limit", &limit.to_string())])).muted().size(tokens::FS_12));
        }
        let mut chips = div().flex().items_center().gap(px(tokens::SP_4));
        let anything = snap.running.is_some() || !snap.waiting.is_empty();
        if anything || snap.pause.is_some() {
            let paused = snap.pause.is_some();
            let me = cx.entity();
            chips = chips.child(compact(Chip::new("dl-pause", 300, if paused { t("Reanudar") } else { t("Pausar") })).on_click(move |_, _, cx| {
                me.update(cx, |m, cx| {
                    let method = if paused { "resume_queue" } else { "pause_queue" };
                    m.dl_do(method, json!({}), |m, r, cx| m.dl_toast(&r, None, cx), cx);
                })
            }));
        }
        if !snap.problems.is_empty() || !snap.done.is_empty() {
            let me = cx.entity();
            chips = chips.child(compact(Chip::new("dl-clear", 301, t("Limpiar las listas"))).on_click(move |_, _, cx| me.update(cx, |m, cx| m.dl_do("dl_clear", json!({}), |_, _, _| {}, cx))));
        }
        let mut col = div().id("dl-list").flex().flex_col().gap(px(tokens::SP_12)).min_w(px(0.)).child(div().flex().items_center().justify_between().gap(px(tokens::SP_12)).min_w(px(0.)).child(heading).child(chips));
        if let Some(p) = &snap.pause {
            let me = cx.entity();
            col = col.child(
                PauseBanner::new("dl-banner", 302, super::t(&p.head), p.why.clone())
                    .by_user(p.by_user)
                    .resumable(p.resumable)
                    .on_resume(move |_, cx| me.update(cx, |m, cx| m.dl_do("resume_queue", json!({}), |_, _, _| {}, cx))),
            );
        }
        let mut tab = 310isize;
        let me = cx.entity();
        let act = move |id: &SharedString, _: &mut Window, cx: &mut gpui::App| {
            let id = id.to_string();
            me.update(cx, |m, cx| m.dl_action(&id, cx));
        };
        // `.dl-sec`: its h3 and its rows, 6 px apart; the rows of a list 4 px apart
        let sec = |title: AnyElement, rows: Vec<AnyElement>| div().flex().flex_col().gap(px(tokens::SP_6)).min_w(px(0.)).child(title).child(div().flex().flex_col().gap(px(tokens::SP_4)).children(rows));
        if let Some(r) = &snap.running {
            // the song it's on as the title, the job under it (`dlRenderNow`)
            let media = r.kind != "wallhaven" && r.kind != "convert";
            let (title, sub) = if media && !r.item.is_empty() {
                let sub = match r.of {
                    Some((i, n)) => bakin_core::i18n::tr_vars("{job} ({index} de {count})", &[("job", &r.title), ("index", &if i > 0 { i.to_string() } else { "?".into() }), ("count", &n)]),
                    None if r.sub != r.title => r.title.clone(),
                    None => String::new(),
                };
                (r.item.clone(), sub)
            } else {
                (r.title.clone(), String::new())
            };
            let cancel = if snap.waiting.is_empty() { t("Cancelar") } else { t("Cancelar esta descarga (la cola sigue)") };
            let mut row = new_row(stacked, "dl-now", tab, title).art(kind_icon(&r.kind)).state(r.line.clone()).meter(r.progress).now(true).action(DownloadAction::cancel("dl-now-x", cancel)).on_action(act.clone());
            if !sub.is_empty() {
                row = row.job(sub);
            }
            col = col.child(sec(h3("dl-now-title", &t("Bajando ahora")), vec![row.into_any_element()]));
            tab += 4;
        }
        if !snap.waiting.is_empty() {
            let mut rows = Vec::new();
            for w in &snap.waiting {
                let id = format!("dl-q-{}", w.id);
                rows.push(
                    new_row(stacked, SharedString::from(id.clone()), tab, w.title.clone())
                        .art(kind_icon(&w.kind))
                        .job(match w.kind.as_str() {
                            "wallhaven" => t("Wallhaven"),
                            "convert" => t("Convertir"),
                            _ => t("Música y video"),
                        })
                        .state(if w.held { t("En pausa") } else { t("En cola") })
                        .tone(if w.held { Tone::Warning } else { Tone::Normal })
                        .action(DownloadAction::cancel(format!("{id}-x"), bakin_core::i18n::tr_vars("Quitar {title} de la cola", &[("title", &w.title)])))
                        .on_action(act.clone())
                        .into_any_element(),
                );
                tab += 2;
            }
            if snap.total_waiting > snap.waiting.len() {
                rows.push(div().px(px(tokens::SP_8)).py(px(tokens::SP_4)).child(hint("dl-next-more", bakin_core::i18n::tr_vars("… y {x} más", &[("x", &(snap.total_waiting - snap.waiting.len()).to_string())]))).into_any_element());
            }
            col = col.child(sec(h3("dl-next-title", &format!("{} ({})", t("Siguiente"), snap.total_waiting)), rows));
        }
        if !snap.problems.is_empty() {
            let mut rows = Vec::new();
            for p in &snap.problems {
                let id = format!("dl-p-{}", p.key);
                let mut row = new_row(stacked, SharedString::from(id.clone()), tab, p.title.clone()).art(icons::DL_ERROR).state(bakin_core::mediadl::errors::localized(&p.message)).tone(Tone::Danger);
                if p.retry && !p.url.is_empty() {
                    row = row.action(DownloadAction::chip(format!("{id}-retry"), t("Reintentar")).aria(bakin_core::i18n::tr_vars("Reintentar {title}", &[("title", &p.title)])));
                }
                rows.push(row.action(DownloadAction::chip(format!("{id}-x"), t("Quitar")).aria(bakin_core::i18n::tr_vars("Quitar {title} de la lista", &[("title", &p.title)]))).on_action(act.clone()).into_any_element());
                tab += 3;
            }
            col = col.child(sec(h3("dl-err-title", &format!("{} ({})", t("Con problemas"), snap.problems.len())), rows));
        }
        if !snap.done.is_empty() {
            let mut rows = Vec::new();
            for d in snap.done.iter().take(100) {
                // `dlRenderDone`: a song plays, a picture is «Ver», a video «Abrir»; each «Mostrar en carpeta»
                let id = format!("dl-d-{}", d.key);
                let art = match d.kind.as_str() {
                    "image" => icons::DL_WALLHAVEN,
                    "video" => super::dl_dialogs::ICON_VIDEO,
                    _ => icons::DL_MEDIA,
                };
                let mut row = new_row(stacked, SharedString::from(id.clone()), tab, d.title.clone()).art(art).state(d.state());
                if !d.message.is_empty() {
                    row = row.job(d.message.clone());
                }
                let named = |s: &str| bakin_core::i18n::tr_vars(s, &[("title", &d.title)]);
                row = match d.kind.as_str() {
                    "audio" => row.action(DownloadAction::play(format!("{id}-play"), t("Reproducir")).aria(named("Reproducir {title}"))),
                    "image" => row.action(DownloadAction::chip(format!("{id}-view"), t("Ver")).aria(named("Abrir {title}"))),
                    _ => row.action(DownloadAction::chip(format!("{id}-view"), t("Abrir")).aria(named("Abrir {title}"))),
                };
                row = row.action(DownloadAction::chip(format!("{id}-open"), t("Mostrar en carpeta")).aria(named("Mostrar {title} en la carpeta")));
                rows.push(row.on_action(act.clone()).into_any_element());
                tab += 3;
            }
            if snap.done.len() > 100 {
                rows.push(div().px(px(tokens::SP_8)).py(px(tokens::SP_4)).child(hint("dl-done-more", bakin_core::i18n::tr_vars("… y {x} más", &[("x", &(snap.done.len() - 100).to_string())]))).into_any_element());
            }
            // `.dl-sec-head`: the h3 and «Abrir carpeta» (the newest one's folder)
            let first = snap.done.iter().find(|d| d.dir.is_some()).map(|d| d.key);
            let me = cx.entity();
            let open = compact(Chip::new("dl-open", 309, t("Abrir carpeta"))).min_height(tokens::HIT).pad_x(tokens::SP_12).disabled(first.is_none()).on_click(move |_, _, cx| {
                if let Some(k) = first {
                    me.update(cx, |m, cx| m.dl_do("open_dir", json!({"key": k}), |_, _, _| {}, cx));
                }
            });
            let head = div().flex().items_center().justify_between().gap(px(tokens::SP_12)).min_w(px(0.)).child(h3("dl-done-title", &format!("{} ({})", t("Listas · hoy"), snap.done.len()))).child(open);
            col = col.child(sec(head.into_any_element(), rows));
        }
        if !anything && snap.problems.is_empty() && snap.done.is_empty() {
            // `.dl-empty`: a line and «Descargar» (`--hit` high, 20 px at the sides)
            let me = cx.entity();
            col = col.child(
                div()
                    .id("dl-empty")
                    .flex()
                    .flex_col()
                    .items_start()
                    .gap(px(tokens::SP_12))
                    .pt(px(tokens::SP_8))
                    .pb(px(tokens::SP_4))
                    .child(Label::new("dl-empty-text", t("Nada descargándose. Busca en YouTube Music o pega un enlace.")).muted().size(tokens::FS_14))
                    .child(Chip::new("dl-empty-go", 320, t("Descargar")).primary(true).font(tokens::FS_16).min_height(tokens::HIT).pad_x(tokens::SP_20).on_click(move |_, _, cx| me.update(cx, |m, cx| m.open_download(cx))))
                    .child(registry::overlay(Meta::new("dl-empty", Role::Region).label(t("Nada descargándose. Busca en YouTube Music o pega un enlace.")))),
            );
        }
        let card = Surface::new("dl-card").radius(28.0).padding(tokens::SP_16).w_full().child(col).child(registry::overlay(Meta::new("dl-card", Role::Surface).label(t("Descargas"))));
        let follows = self.render_follows(window, cx);
        // «Ver el registro» (`.dl-log`): a quiet line under the cards that opens the log
        let me = cx.entity();
        let open = self.dl_log_open;
        let lf = crate::components::focus_handle(&"dl-log-toggle".into(), 399, window, cx);
        let summary = div()
            .id("dl-log-toggle")
            .track_focus(&lf)
            .relative()
            .when(crate::components::kit::focus_visible(&lf, window), |d| d.child(crate::components::kit::focus_ring_el(tokens::R_8)))
            .flex()
            .items_center()
            .gap(px(tokens::SP_4))
            .min_h(px(tokens::HIT))
            .text_size(px(tokens::FS_13))
            .text_color(color(tokens::GM_INK_MUTED))
            .hover(|s| s.text_color(color(tokens::GM_INK)))
            .cursor_pointer()
            .child(t("Ver el registro"))
            .child(div().text_size(px(tokens::FS_10)).child(if open { "▾" } else { "▸" }))
            .on_click(move |_, _, cx| {
                me.update(cx, |m, cx| {
                    m.dl_log_open = !m.dl_log_open;
                    cx.notify();
                })
            })
            .child(registry::overlay(Meta::new("dl-log-toggle", Role::Button).tab(399, &lf).label(t("Ver el registro"))));
        let mut log = div().id("dl-log-box").flex().flex_col().rounded(px(tokens::R_16)).px(px(tokens::SP_16)).child(summary);
        if open {
            // the web's first line (`log('info', …)` at start), then the queue's, in the language
            let version = self.status.version().trim_start_matches('v').to_string();
            let hello = LogLine::new("", bakin_core::i18n::tr_vars("Bakin {version} listo. Calidad por defecto: máxima.", &[("version", &version)])).tone(crate::components::Tone::Info);
            let lines: Vec<LogLine> = std::iter::once(hello)
                .chain(snap.log.iter().rev().take(super::dl_data::LOG_LINES - 1).rev().map(|l| {
                    let line = LogLine::new("", bakin_core::mediadl::errors::localized(&t(l)));
                    if l.starts_with("Error") { line.tone(crate::components::Tone::Danger) } else { line }
                }))
                .collect();
            let path = self.settings_host().data_dir().join("logs").join("shell.log");
            log = log
                .pt(px(tokens::SP_8))
                .pb(px(tokens::SP_16))
                .bg(color(tokens::C_FILL_1))
                .child(div().id("dl-log").mt(px(tokens::SP_12)).max_h(px(320.)).overflow_y_scroll().child(Log::new("dl-log-lines").lines(lines)).child(registry::overlay(Meta::new("dl-log", Role::Region).label(t("Registro")))))
                .child(div().mt(px(tokens::SP_8)).child(hint("log-path", bakin_core::i18n::tr_vars("Registro detallado (sin secretos): {log_path}", &[("log_path", &path.display().to_string())]))));
        }
        div().flex().flex_col().gap(px(tokens::SP_10)).w_full().min_w(px(0.)).child(card).child(follows).child(log).into_any_element()
    }

    /// The «Seguidos» card (`#follows`): each with what it uses, how often and when it was last
    /// checked, what that brought, «Revisar ahora» and ✕; «Revisar todos ahora».
    fn render_follows(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let follows = self.dl_follows.clone().unwrap_or_default();
        let mut heading = div().flex().items_baseline().gap(px(tokens::SP_12)).min_w(px(0.)).child(Label::new("fl-title", t("Seguidos")).size(tokens::FS_16).weight(gpui::FontWeight::SEMIBOLD));
        if !follows.is_empty() {
            heading = heading.child(Label::new("follows-count", follows.len().to_string()).muted().size(tokens::FS_12));
        }
        let mut head = div().flex().items_center().justify_between().gap(px(tokens::SP_12)).min_w(px(0.)).child(heading);
        if !follows.is_empty() {
            let me = cx.entity();
            let ids: Vec<String> = follows.iter().filter_map(|f| f.get("id").and_then(Value::as_str).map(String::from)).collect();
            head = head.child(Chip::new("fl-all", 279, t("Revisar todos ahora")).plain(true).on_click(move |_, _, cx| {
                let ids = ids.clone();
                me.update(cx, |m, cx| {
                    for id in ids {
                        m.dl_do("follow_check_now", json!({"follow_id": id}), |_, _, _| {}, cx);
                    }
                    m.show_toast(t("Revisando todos: lo nuevo se suma a la cola."), cx);
                    m.follows_load(cx);
                })
            }));
        }
        let mut col = div().flex().flex_col().gap(px(tokens::SP_12)).min_w(px(0.)).child(head);
        if follows.is_empty() {
            // the empty list is still a row of the card's grid: one more gap before the line
            col = col.child(div().pt(px(tokens::SP_12)).child(hint("fl-empty", t(FOLLOW_HINT))));
        }
        let presets = self.dlx.summary.as_ref().map(|s| s.1.clone()).unwrap_or(Value::Null);
        let mut list = div().flex().flex_col().gap(px(tokens::SP_8));
        for (i, f) in follows.iter().enumerate() {
            let id = f.get("id").and_then(Value::as_str).unwrap_or("").to_string();
            let title = f.get("title").and_then(Value::as_str).filter(|s| !s.is_empty()).or_else(|| f.get("url").and_then(Value::as_str)).unwrap_or("").to_string();
            let wh = f.get("kind").and_then(Value::as_str) == Some("wallhaven");
            let what = if wh {
                t("fondos").to_string()
            } else {
                let pid = f.get("preset").and_then(Value::as_str).unwrap_or("");
                presets.get("presets").and_then(Value::as_array).into_iter().flatten().find(|p| p.get("id").and_then(Value::as_str) == Some(pid)).and_then(|p| p.get("name").and_then(Value::as_str)).unwrap_or("preset").to_string()
            };
            let every = match f.get("every_hours").and_then(Value::as_i64).unwrap_or(24) {
                24 => t("cada día").to_string(),
                168 => t("cada semana").to_string(),
                h => bakin_core::i18n::tr_vars("cada {h} h", &[("h", &h.to_string())]),
            };
            let last = ago(f.get("last_check").and_then(Value::as_f64));
            let meta = bakin_core::i18n::tr_vars("{what} · {every_hours} · última revisión {last_check}", &[("what", &what), ("every_hours", &every), ("last_check", &last)]);
            let tab = 282 + 2 * i as isize;
            let (me, me2) = (cx.entity(), cx.entity());
            let (a, b) = (id.clone(), id.clone());
            let x = crate::bakin::round_button(format!("fl-{i}-x"), tokens::HIT).hover(|s| s.bg(color(tokens::GM_CHIP_FILL_HOVER))).child(crate::bakin::icon(icons::DL_X, 14.0, tokens::GM_INK)).on_click(move |_, _, cx| {
                let b = b.clone();
                me2.update(cx, |m, cx| m.dl_do("follow_remove", json!({"follow_id": b}), |m, _, cx| m.follows_load(cx), cx))
            });
            let xf = crate::components::focus_handle(&SharedString::from(format!("fl-{i}-x")), tab + 1, window, cx);
            let x = x.track_focus(&xf).child(registry::overlay(Meta::new(format!("fl-{i}-x"), Role::Button).tab(tab + 1, &xf).label(bakin_core::i18n::tr_vars("Dejar de seguir {title}", &[("title", &title)]))));
            let mut body = div()
                .flex()
                .flex_col()
                .gap(px(tokens::SP_2))
                .flex_1()
                .min_w(px(0.))
                .child(div().font_weight(gpui::FontWeight::SEMIBOLD).overflow_hidden().whitespace_nowrap().text_ellipsis().child(Label::new(format!("fl-{i}-title"), title.clone()).weight(gpui::FontWeight::SEMIBOLD)))
                .child(Label::new(format!("fl-{i}-meta"), meta).muted().size(13.333));
            if let Some(h) = f.get("history").and_then(Value::as_array).and_then(|h| h.last()) {
                body = body.child(Label::new(format!("fl-{i}-line"), super::dl_more::history_line(h)).muted().size(13.333));
            }
            list = list.child(
                div()
                    .id(SharedString::from(format!("fl-{i}")))
                    .flex()
                    .items_center()
                    .gap(px(tokens::SP_12))
                    .pl(px(tokens::SP_16))
                    .pr(px(tokens::SP_10))
                    .py(px(tokens::SP_8))
                    .rounded(px(tokens::R_16))
                    .bg(color(tokens::C_FILL_2))
                    .border_1()
                    .border_color(color(0xffffff0d))
                    .child(body)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(tokens::SP_4))
                            .child(Chip::new(format!("fl-{i}-check"), tab, t("Revisar ahora")).plain(true).font(tokens::FS_13).min_height(30.4).on_click(move |_, _, cx| {
                                let a = a.clone();
                                me.update(cx, |m, cx| m.dl_do("follow_check_now", json!({"follow_id": a}), |m, r, cx| {
                                    m.dl_toast(&r, Some("En cola: se baja lo nuevo."), cx);
                                    m.follows_load(cx);
                                }, cx))
                            }))
                            .child(x),
                    ),
            );
        }
        if !follows.is_empty() {
            col = col.child(list);
        }
        Surface::new("fl-card").radius(28.0).padding(tokens::SP_16).w_full().child(col).child(registry::overlay(Meta::new("fl-card", Role::Surface).label(t("Seguidos")))).into_any_element()
    }

    /// A row's button (`dl-now-x`, `dl-q-7-x`, `dl-p-3-retry`, `dl-p-3-x`, `dl-d-2-open`).
    pub fn dl_action(&mut self, id: &str, cx: &mut Context<Self>) {
        let _slow = bakin_core::perf::action("downloads.action");
        let num = |s: &str| s.split('-').nth(2).and_then(|n| n.parse::<u64>().ok()).unwrap_or(0);
        if id == "dl-now-x" {
            self.dl_do("cancel_current", json!({}), |_, _, _| {}, cx);
        } else if id.starts_with("dl-q-") {
            self.dl_do("remove_queued", json!({"item_id": num(id)}), |_, _, _| {}, cx);
        } else if id.starts_with("dl-p-") && id.ends_with("-retry") {
            self.dl_do("dl_retry", json!({"key": num(id)}), |m, r, cx| m.dl_toast(&r, None, cx), cx);
        } else if id.starts_with("dl-p-") {
            self.dl_do("dl_forget", json!({"key": num(id)}), |_, _, _| {}, cx);
        } else if id.starts_with("dl-d-") {
            self.dl_done_action(num(id), id.rsplit('-').next().unwrap_or(""), cx);
        }
    }

    /// The folder and the presets for the sidebar's summary (read once, again after a change).
    pub fn dl_summary_load(&mut self, cx: &mut Context<Self>) {
        let out = bakin_core::settings::load(&self.settings_host().data_dir()).get("out_dir").and_then(Value::as_str).unwrap_or("").to_string();
        self.dlx.summary = Some((out.clone(), Value::Null));
        self.dl_do("media_settings", json!({}), move |m, r, _| {
            if let Ok(v) = r {
                m.dlx.summary = Some((out, v));
            }
        }, cx);
    }

    /// Descargas' sidebar (`#side-downloads`): «Descargas» with the folder, the default preset
    /// (the limit and the hours when set), a line about «Descargar» and «Configurar descargas…».
    pub(super) fn render_dl_side(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        if self.dlx.summary.is_none() {
            self.dl_summary_load(cx);
        }
        let (out, media) = self.dlx.summary.clone().unwrap_or_default();
        let mut rows: Vec<(String, String)> = vec![(t("Carpeta").to_string(), if out.is_empty() { "—".into() } else { out })];
        if !media.is_null() {
            let def = media.get("default_preset").and_then(Value::as_str).unwrap_or("");
            let p = media.get("presets").and_then(Value::as_array).into_iter().flatten().find(|p| p.get("id").and_then(Value::as_str) == Some(def));
            rows.push((t("Música y video").to_string(), p.map(|p| format!("{} · {}", p.get("name").and_then(Value::as_str).unwrap_or(""), format_label(p))).unwrap_or_else(|| "—".into())));
            if let Some(n) = media.get("daily_limit").and_then(Value::as_i64).filter(|n| *n > 0) {
                rows.push((t("Límite").to_string(), bakin_core::i18n::tr_vars("{daily_limit} por día", &[("daily_limit", &n.to_string())])));
            }
            if media.get("hours").and_then(|h| h.get("enabled")).and_then(Value::as_bool) == Some(true) {
                let h = |k: &str| media["hours"].get(k).and_then(Value::as_i64).unwrap_or(0);
                rows.push((t("Horario").to_string(), format!("{:02}:00 a {:02}:00", h("from"), h("to"))));
            }
        }
        // `.dl-summary`: a two-column list, the names muted, the values cut with «…»
        let mut dl = div().id("dl-sum").flex().flex_col().gap(px(tokens::SP_6)).text_size(px(tokens::FS_13)).line_height(px(17.));
        for (i, (k, v)) in rows.iter().enumerate() {
            dl = dl.child(
                div()
                    .flex()
                    .gap(px(tokens::SP_12))
                    .min_w(px(0.))
                    .child(div().flex_none().min_w(px(85.)).whitespace_nowrap().text_color(color(tokens::GM_INK_MUTED)).child(k.clone()))
                    .child(div().id(SharedString::from(format!("dl-sum-{i}"))).flex_1().min_w(px(0.)).overflow_hidden().whitespace_nowrap().text_ellipsis().child(v.clone()).tooltip({
                        let v = v.clone();
                        move |_, cx| cx.new(|_| crate::bakin::gallery::Tip(v.clone().into())).into()
                    })),
            );
        }
        let dl = dl.child(registry::overlay(Meta::new("dl-sum", Role::Region).label(rows.iter().map(|(k, v)| format!("{k}: {v}")).collect::<Vec<_>>().join(" · "))));
        let me = cx.entity();
        let card = side_card(
            "dl-side-card",
            vec![
                h3("dl-sum-title", &t("Descargas")),
                dl.into_any_element(),
                hint("dl-side-hint", t("Para bajar algo, «Descargar» arriba: fondos de Wallhaven o cualquier enlace que soporte yt-dlp (YouTube, SoundCloud, Twitch…).")),
                div()
                    .flex()
                    .child(compact(Chip::new("dl-settings", 280, t("Configurar descargas…"))).on_click(move |_, _, cx| me.update(cx, |m, cx| m.open_settings(Some("downloads"), cx))))
                    .into_any_element(),
            ],
        );
        let _ = window;
        side_column("side-downloads", vec![card])
    }

    pub fn follows_load(&mut self, cx: &mut Context<Self>) {
        self.dl_do("follows_list", json!({}), |m, r, _| {
            if let Ok(v) = r {
                m.dl_follows = Some(v.get("follows").and_then(Value::as_array).cloned().unwrap_or_default());
            }
        }, cx);
    }

    // ------------------------------------------------------------------ Convertir

    /// The formats Convertir offers for its kind, and the one chosen (the first when it isn't one).
    fn cv_targets(&mut self, snap: &Snapshot) -> Vec<String> {
        let targets: Vec<String> = match self.cv_kind.as_ref() {
            "audio" => snap.formats.1.clone(),
            "video" => snap.formats.2.clone(),
            _ => snap.formats.0.clone(),
        };
        if !targets.iter().any(|x| x.as_str() == self.cv_target.as_ref()) {
            self.cv_target = targets.first().cloned().unwrap_or_default().into();
        }
        targets
    }

    /// Convertir's sidebar (`#side-convert`): «Convertir a», the kind's own options, «Dónde guardar».
    pub(super) fn render_cv_side(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let snap = self.dl.snapshot();
        let targets = self.cv_targets(&snap);
        let kind = self.cv_kind.clone();
        let target = self.cv_target.to_string();
        let me = cx.entity();
        let kinds = chip_group("cv-kind", 200, t("Tipo"), CONVERT_KINDS.iter().map(|(v, n)| (SharedString::from(*v), t(n))), &kind, false, window, cx, move |v, _, cx| {
            let v = v.clone();
            me.update(cx, |m, cx| {
                m.cv_kind = v;
                cx.notify();
            })
        });
        let me = cx.entity();
        let fmts = chip_group("cv-format", 210, t("Formato"), targets.iter().map(|f| (SharedString::from(f.clone()), SharedString::from(cv_label(f)))), &target, true, window, cx, move |v, _, cx| {
            let v = v.clone();
            me.update(cx, |m, cx| {
                m.cv_target = v;
                cx.notify();
            })
        });
        let ffmpeg = !snap.formats.1.is_empty();
        let fhint = if kind.as_ref() != "image" && !ffmpeg { t("Necesita ffmpeg: instálalo desde Descargas › Herramientas.").to_string() } else { t(cv_hint(&target)).to_string() };
        let mut cards = vec![side_card("cv-to-card", vec![h3("cv-to-title", &t("Convertir a")), kinds, fmts, hint("cv-format-hint", fhint)])];
        let label_col = |id: &str, name: SharedString, small: SharedString| {
            div()
                .flex()
                .flex_col()
                .min_w(px(0.))
                .child(div().text_size(px(tokens::FS_14)).font_weight(gpui::FontWeight::SEMIBOLD).line_height(px(19.)).child(name.clone()))
                .when(!small.is_empty(), |d| d.child(div().text_size(px(tokens::FS_12)).line_height(px(16.)).text_color(color(tokens::GM_INK_MUTED)).child(small.clone())))
                .child(registry::overlay(Meta::new(SharedString::from(id.to_string()), Role::Label).label(name)))
        };
        let row = |l: gpui::Div, c: AnyElement| div().flex().items_center().justify_between().gap(px(tokens::SP_12)).child(l).child(c).into_any_element();
        match kind.as_ref() {
            "audio" => {
                let lossless = matches!(target.as_str(), "flac" | "wav");
                let me = cx.entity();
                let mut parts = vec![h3("cv-audio-title", &t("Audio"))];
                if !lossless {
                    parts.push(chip_group("cv-aq", 220, t("Calidad de audio"), [("0", t("Máxima")), ("320", "320".into()), ("192", "192".into()), ("128", "128".into())].into_iter().map(|(v, n)| (SharedString::from(v), n)), &self.dlx.cv_aq.clone(), false, window, cx, move |v, _, cx| {
                        let v = v.clone();
                        me.update(cx, |m, cx| {
                            m.dlx.cv_aq = v;
                            cx.notify();
                        })
                    }));
                }
                parts.push(hint("cv-aq-hint", if lossless { bakin_core::i18n::tr_vars("{x} no pierde calidad: no hay nada que elegir.", &[("x", &cv_label(&target))]) } else { t("kbps. «Máxima» usa calidad variable (VBR), como al descargar.").to_string() }));
                cards.push(side_card("cv-opts-audio", parts));
            }
            "video" => {
                let me = cx.entity();
                let vq = chip_group("cv-vq", 220, t("Calidad de video"), [("high", t("Alta")), ("medium", t("Media")), ("small", t("Liviana"))].into_iter().map(|(v, n)| (SharedString::from(v), n)), &self.dlx.cv_vq.clone(), false, window, cx, move |v, _, cx| {
                    let v = v.clone();
                    me.update(cx, |m, cx| {
                        m.dlx.cv_vq = v;
                        cx.notify();
                    })
                });
                let me = cx.entity();
                let mut sel = Select::new("cv-height", 224, t("Resolución máx.")).value(self.dlx.cv_height.clone());
                for (v, n) in [("0", "Original"), ("2160", "4K"), ("1080", "1080p"), ("720", "720p"), ("480", "480p")] {
                    sel = sel.option(v, t(n));
                }
                let sel = sel.on_change(move |v, _, cx| {
                    let v = v.clone();
                    me.update(cx, |m, cx| {
                        m.dlx.cv_height = v;
                        cx.notify();
                    })
                });
                let vhint = match target.as_str() {
                    "mkv" => t("Elige una resolución para recomprimir a H.264.").to_string(),
                    "gif" => t("Sin resolución elegida, se reduce a 480p.").to_string(),
                    _ => String::new(),
                };
                let mut parts = vec![h3("cv-video-title", &t("Video")), vq, row(label_col("cv-height-label", t("Resolución máx."), SharedString::default()), sel.into_any_element())];
                if !vhint.is_empty() {
                    parts.push(hint("cv-video-hint", vhint));
                }
                cards.push(side_card("cv-opts-video", parts));
            }
            _ => {
                let mut parts = vec![h3("cv-image-title", &t("Imagen"))];
                if target != "png" {
                    let me = cx.entity();
                    let q = Quantity::new("cv-quality", 220, t("Calidad de imagen"), self.dlx.cv_quality).range(1.0, 100.0).step(5.0).on_change(move |v, _, cx| {
                        me.update(cx, |m, cx| {
                            m.dlx.cv_quality = v;
                            cx.notify();
                        })
                    });
                    parts.push(row(label_col("cv-quality-label", t("Calidad"), "1–100".into()), q.into_any_element()));
                }
                let me = cx.entity();
                let mut sel = Select::new("cv-size", 224, t("Tamaño")).value(self.dlx.cv_size.clone());
                for (v, n) in [("0", t("Original")), ("4096", "4096 px".into()), ("2048", "2048 px".into()), ("1080", "1080 px".into()), ("720", "720 px".into())] {
                    sel = sel.option(v, n);
                }
                let sel = sel.on_change(move |v, _, cx| {
                    let v = v.clone();
                    me.update(cx, |m, cx| {
                        m.dlx.cv_size = v;
                        cx.notify();
                    })
                });
                parts.push(row(label_col("cv-size-label", t("Tamaño"), t("lado más largo")), sel.into_any_element()));
                cards.push(side_card("cv-opts-image", parts));
            }
        }
        // «Dónde guardar»
        if self.dlx.cv_outdir.is_none() {
            self.dlx.cv_outdir = Some(cx.new(|cx| InputState::new(window, cx).placeholder(t("Carpeta de salida"))));
        }
        if let (Some(p), Some(e)) = (self.dlx.cv_outdir_pick.take(), self.dlx.cv_outdir.clone()) {
            e.update(cx, |s, cx| s.set_value(p, window, cx));
        }
        let me = cx.entity();
        let where_ = self.dlx.cv_where.clone();
        let mut parts = vec![
            h3("cv-where-title", &t("Dónde guardar")),
            chip_group("cv-where", 240, t("Dónde guardar"), [("same", t("Junto al original")), ("folder", t("Otra carpeta"))].into_iter().map(|(v, n)| (SharedString::from(v), n)), &where_, false, window, cx, move |v, _, cx| {
                let v = v.clone();
                me.update(cx, |m, cx| {
                    m.dlx.cv_where = v;
                    cx.notify();
                })
            }),
        ];
        if where_.as_ref() == "folder" {
            let input = self.dlx.cv_outdir.clone().unwrap();
            let me = cx.entity();
            // `.gm-input-group`: the folder button inside the box (B13 final, C803)
            parts.push(dl_kit::field_with_button("cv-outdir", 242, t("Carpeta de salida"), &input, ("cv-outdir-pick", dl_kit::ICON_FOLDER, t("Elegir carpeta").into()), window, cx, move |_, cx| {
                me.update(cx, |m, cx| m.cv_pick_outdir(cx))
            }));
        }
        let me = cx.entity();
        parts.push(
            ToggleRow::new("cv-meta", 245, t("Conservar metadatos"), self.dlx.cv_meta)
                .hint(t("EXIF, perfil de color, etiquetas y carátula."))
                .on_toggle(move |on, _, cx| {
                    me.update(cx, |m, cx| {
                        m.dlx.cv_meta = on;
                        cx.notify();
                    })
                })
                .into_any_element(),
        );
        parts.push(hint("cv-where-hint", t("Siempre se crea un archivo nuevo: el original no se toca y nada se sobrescribe.")));
        cards.push(side_card("cv-where-card", parts));
        side_column("side-convert", cards)
    }

    /// «Otra carpeta» › the folder: Windows' picker (`BAKIN_FAKE_PICK` in a test copy).
    fn cv_pick_outdir(&mut self, cx: &mut Context<Self>) {
        let set = |m: &mut MainWindow, p: String, cx: &mut Context<MainWindow>| {
            m.dlx.cv_outdir_pick = Some(p);
            cx.notify();
        };
        if std::env::var_os("BAKIN_HOME").is_some() {
            if let Some(p) = std::env::var_os("BAKIN_FAKE_PICK") {
                set(self, std::path::PathBuf::from(p).display().to_string(), cx);
                return;
            }
        }
        let rx = cx.prompt_for_paths(gpui::PathPromptOptions { files: false, directories: true, multiple: false, prompt: Some(t("Carpeta para los archivos convertidos").into()) });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await {
                if let Some(p) = paths.first() {
                    let p = p.display().to_string();
                    let _ = this.update(cx, |m, cx| set(m, p, cx));
                }
            }
        })
        .detach();
    }

    /// Convertir's card (`#cv-drop`): «Convertir» and how many files, «Quitar todo» and «Agregar
    /// archivos…»; the files (or «Arrastra archivos aquí»); «Convertir {n} a {X}».
    pub(super) fn render_convert(&mut self, _layout: Layout, _window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let snap = self.dl.snapshot();
        self.cv_targets(&snap);
        let target = self.cv_target.to_string();
        let kind = self.cv_kind.to_string();
        let running = snap.convert.iter().any(|f| f.status == "working");
        let accepts = |name: &str| {
            let ext = std::path::Path::new(name).extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
            let k = bakin_core::ids::kind_of(&ext);
            let same = ext == target || (matches!(ext.as_str(), "jpeg" | "jfif") && target == "jpg");
            ((k == kind) || (kind == "audio" && k == "video")) && !same
        };
        let mut rows = div().id("cv-list").flex().flex_col().gap(px(tokens::SP_8));
        let mut ready = 0;
        let mut pending = 0;
        for (i, f) in snap.convert.iter().enumerate() {
            let ext = std::path::Path::new(&f.src).extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
            let ok = accepts(&f.src);
            if f.status == "waiting" {
                pending += 1;
                if ok {
                    ready += 1;
                }
            }
            let out_name = std::path::Path::new(&f.out).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let meta = match f.status.as_str() {
                "done" => format!("{} → {out_name}", t("Listo")),
                "error" => t(&f.message).to_string(),
                "working" => bakin_core::i18n::tr_vars("Convirtiendo… {x} %", &[("x", &((f.progress * 100.0).round() as i64).to_string())]),
                _ if ok => format!("{} → {}", ext.to_uppercase(), cv_label(&target)),
                _ => bakin_core::i18n::tr_vars("{size} · no se puede convertir a {x}", &[("size", &ext.to_uppercase()), ("x", &cv_label(&target))]),
            };
            // `.cv-item .chips`: «Abrir» / «Mostrar» when done, × (Quitar de la lista) unless converting
            let tab = 230 + 2 * i as isize;
            let mut acts = div().flex().flex_none().items_center().gap(px(tokens::SP_4));
            if f.status == "done" {
                for (k, label, reveal) in [("open", t("Abrir"), false), ("show", t("Mostrar"), true)] {
                    let (me, out) = (cx.entity(), f.out.clone());
                    let off = if reveal { 1 } else { 0 };
                    acts = acts.child(Chip::new(format!("cv-f-{i}-{k}"), tab + off, label).plain(true).on_click(move |_, _, cx| {
                        let out = out.clone();
                        me.update(cx, |m, cx| m.cv_open(out, reveal, cx))
                    }));
                }
            } else if f.status != "working" {
                let (me, src) = (cx.entity(), f.src.clone());
                acts = acts.child(Chip::new(format!("cv-f-{i}-x"), tab, "×").plain(true).title(t("Quitar de la lista")).on_click(move |_, _, cx| {
                    let src = src.clone();
                    me.update(cx, |m, cx| m.cv_remove(src, cx))
                }));
            }
            rows = rows.child(cv_item(i, &f.name, &meta, &f.status, f.progress, bakin_core::ids::kind_of(&ext), f.status == "waiting" && !ok, acts.into_any_element()));
        }
        let n = snap.convert.len();
        let me = cx.entity();
        let mut chips = div().flex().items_center().gap(px(tokens::SP_4));
        if n > 0 && !running {
            chips = chips.child(Chip::new("cv-clear", 221, t("Quitar todo")).plain(true).font(tokens::FS_16).on_click(move |_, _, cx| me.update(cx, |m, cx| m.dl_do("convert_clear", json!({}), |_, _, _| {}, cx))));
        }
        let me = cx.entity();
        chips = chips.child(Chip::new("cv-drop-add", 190, t("Agregar archivos…")).font(tokens::FS_16).on_click(move |_, _, cx| me.update(cx, |m, cx| m.convert_pick(cx))));
        let label = if running {
            t("Convirtiendo…").to_string()
        } else if ready > 0 {
            bakin_core::i18n::tr_vars("Convertir {ready} a {x}", &[("ready", &ready.to_string()), ("x", &cv_label(&target))])
        } else {
            t("Convertir").to_string()
        };
        let me = cx.entity();
        let go = Chip::new("cv-go", 260, label).primary(true).font(tokens::FS_16).min_height(40.).pad_x(tokens::SP_20).disabled(ready == 0 || running || target.is_empty()).on_click(move |_, _, cx| me.update(cx, |m, cx| m.convert_go(cx)));
        let skip = pending - ready;
        let actions = div()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_end()
            .gap(px(tokens::SP_12))
            .when(skip > 0, |d| d.child(hint("cv-summary", bakin_core::i18n::tr_vars("{skip} se saltean (otro tipo o ya están en ese formato).", &[("skip", &skip.to_string())]))))
            .child(go);
        let me = cx.entity();
        let mut zone = DropZone::new("cv-drop", 190)
            .title(t("Convertir"))
            .count(if n > 0 { bakin_core::i18n::tn("{n} archivo", "{n} archivos", n as i64, &[]) } else { String::new() })
            .chips(chips.into_any_element())
            .empty(n == 0)
            .empty_text(t("Arrastra archivos aquí"), t("O usa «Agregar archivos…», o selecciona en la Biblioteca y toca «Convertir…». Imágenes, audio y video."))
            .on_files(move |paths, _, cx| {
                let paths: Vec<String> = paths.iter().map(|p| p.display().to_string()).collect();
                me.update(cx, |m, cx| m.convert_add(paths, cx))
            });
        if n > 0 {
            zone = zone.child(rows);
        }
        zone.child(actions).into_any_element()
    }

    /// Files dropped or picked: to the list (`convert_add`); one kind only: the type follows it.
    pub fn convert_add(&mut self, paths: Vec<String>, cx: &mut Context<Self>) {
        self.did(format!("convertir: {} archivos", paths.len()));
        let kinds: BTreeSet<&str> = paths.iter().map(|p| bakin_core::ids::kind_of(&std::path::Path::new(p).extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default())).collect();
        if kinds.len() == 1 {
            let k = *kinds.iter().next().unwrap();
            if matches!(k, "image" | "audio" | "video") && self.dl.snapshot().convert.iter().all(|f| f.status != "working") {
                self.cv_kind = k.into();
            }
        }
        self.dl_do("convert_add", json!({"paths": paths}), |m, r, cx| m.dl_toast(&r, None, cx), cx);
    }

    /// «Agregar archivos…»: Windows' file picker (or, in a test copy, `BAKIN_FAKE_PICK_FILES=a;b;…`
    /// — several files at once, as the picker's multiple choice — else `BAKIN_FAKE_PICK`).
    pub fn convert_pick(&mut self, cx: &mut Context<Self>) {
        if std::env::var_os("BAKIN_HOME").is_some() {
            if let Ok(list) = std::env::var("BAKIN_FAKE_PICK_FILES") {
                let paths: Vec<String> = list.split(';').filter(|p| !p.is_empty()).map(str::to_string).collect();
                if !paths.is_empty() {
                    self.convert_add(paths, cx);
                    return;
                }
            }
            if let Some(p) = std::env::var_os("BAKIN_FAKE_PICK") {
                self.convert_add(vec![std::path::PathBuf::from(p).display().to_string()], cx);
                return;
            }
        }
        let rx = cx.prompt_for_paths(gpui::PathPromptOptions { files: true, directories: false, multiple: true, prompt: Some(t("Archivos para convertir").into()) });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await {
                let paths: Vec<String> = paths.iter().map(|p| p.display().to_string()).collect();
                let _ = this.update(cx, |m, cx| m.convert_add(paths, cx));
            }
        })
        .detach();
    }

    /// «Convertir»: the files that can become the format chosen, with the options (`cvOptions`).
    pub fn convert_go(&mut self, cx: &mut Context<Self>) {
        let snap = self.dl.snapshot();
        let target = self.cv_target.to_string();
        let kind = self.cv_kind.to_string();
        let paths: Vec<String> = snap
            .convert
            .iter()
            .filter(|f| f.status == "waiting")
            .filter(|f| {
                let ext = std::path::Path::new(&f.src).extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
                let k = bakin_core::ids::kind_of(&ext);
                (k == kind || (kind == "audio" && k == "video")) && ext != target && !(matches!(ext.as_str(), "jpeg" | "jfif") && target == "jpg")
            })
            .map(|f| f.src.clone())
            .collect();
        let out_dir = if self.dlx.cv_where.as_ref() == "folder" { self.dlx.cv_outdir.as_ref().map(|e| e.read(cx).value().to_string()).unwrap_or_default() } else { String::new() };
        if self.dlx.cv_where.as_ref() == "folder" && out_dir.trim().is_empty() {
            self.show_toast(t("Elige la carpeta de salida."), cx);
            return;
        }
        let x = &self.dlx;
        let options = json!({"target": target, "quality": x.cv_quality as i64, "max_size": x.cv_size.parse::<i64>().unwrap_or(0), "audio_quality": x.cv_aq.to_string(),
            "video_quality": x.cv_vq.to_string(), "video_max_height": x.cv_height.parse::<i64>().unwrap_or(0), "keep_metadata": x.cv_meta, "out_dir": out_dir.trim()});
        self.dl_do("convert_start", json!({"paths": paths, "options": options}), |m, r, cx| m.dl_toast(&r, Some("En cola: se convierten de a uno."), cx), cx);
    }

    /// A link from outside the window (a second Bakin's `bakin://`, the clipboard, the extension):
    /// «Descargar» on «Un enlace» with it, never queued without a click (PAR §28.36); `cookies`:
    /// the extension handed its cookies over (`cookies_take_incoming`).
    pub fn outside_link(&mut self, link: &str, cx: &mut Context<Self>) {
        self.did(format!("enlace de afuera: {}", if link == "cookies" { "cookies" } else { "un enlace" }));
        if link == "cookies" {
            self.dl_do("cookies_take_incoming", json!({}), |m, r, cx| {
                let n = r.as_ref().ok().and_then(|v| v.get("count")).and_then(Value::as_u64);
                match n {
                    Some(n) => m.show_toast(bakin_core::i18n::tn("La extensión pasó {n} cookie de YouTube: quedan guardadas en Bakin.", "La extensión pasó {n} cookies de YouTube: quedan guardadas en Bakin.", n as i64, &[]), cx),
                    None => m.dl_toast(&r, None, cx),
                }
            }, cx);
            return;
        }
        if super::is_link(link) && !self.dialog_open() {
            self.open_pending(super::Pending::Hub { section: "link".into(), text: Some(link.to_string().into()) }, cx);
        }
    }

    // ------------------------------------------------------------------ the hub

    pub fn open_hub(&mut self, section: SharedString, text: Option<SharedString>, cx: &mut Context<Self>) {
        let _slow = bakin_core::perf::action("hub.open");
        self.prefs.set(super::prefs::HUB, &section);
        self.did(format!("abre Descargar ({section}){}", text.as_ref().map(|t| format!(" «{t}»")).unwrap_or_default()));
        self.hub = Some(Hub::new(section, text));
        self.tabs_menu = false;
        self.dl_do("media_settings", json!({}), |m, r, _| {
            if let (Some(h), Ok(v)) = (m.hub.as_mut(), r) {
                h.presets = v.get("presets").and_then(Value::as_array).into_iter().flatten().map(|p| (SharedString::from(p["id"].as_str().unwrap_or("").to_string()), SharedString::from(p["name"].as_str().unwrap_or("").to_string()))).collect();
                if h.preset.is_empty() {
                    h.preset = v.get("default_preset").and_then(Value::as_str).unwrap_or("").to_string().into();
                }
                h.media = v;
            }
        }, cx);
        cx.notify();
    }

    pub(super) fn hub_close(&mut self, cx: &mut Context<Self>) {
        self.hub = None;
        // over Configuración (Presets, Herramientas): it stays open under it
        if matches!(self.pending, Some(super::Pending::Hub { .. })) {
            self.pending = None;
        }
        cx.notify();
    }

    /// The hub's boxes, made on its first draw (with what came with it), and what their keys do.
    fn hub_inputs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(hub) = self.hub.as_mut() else { return };
        if hub.link.is_some() {
            return;
        }
        // what came with it: a link for «Un enlace», words for «Buscar música»
        let init = hub.initial.take();
        let (for_link, for_query) = match init {
            Some(v) if super::is_link(&v) || is_wallhaven(&v) => (Some(v), None),
            other => (None, other),
        };
        let mk = |ph: SharedString, v: Option<SharedString>, window: &mut Window, cx: &mut Context<Self>| {
            cx.new(|cx| {
                let mut s = InputState::new(window, cx).placeholder(ph);
                if let Some(v) = v {
                    s.set_value(v.to_string(), window, cx);
                }
                s
            })
        };
        let link = mk(t("Enlace de YouTube, SoundCloud, Twitch…"), for_link, window, cx);
        let query = mk(t("Un tema, un artista, un álbum…"), for_query, window, cx);
        // the last Wallhaven search in its box, like the web (`store.get('bakin.wh.q')`; B13 C674)
        let wh_q = mk(t("Buscar por tags: paisaje, espacio, anime…"), self.prefs.get("wh.q").filter(|q| !q.is_empty()).map(SharedString::from), window, cx);
        let sp_link = mk(SharedString::from("https://open.spotify.com/playlist/…"), None, window, cx);
        let subs = vec![
            cx.subscribe_in(&link, window, |m: &mut Self, _, ev: &InputEvent, _, cx| {
                if let InputEvent::Change = ev {
                    if let Some(h) = m.hub.as_mut() {
                        h.link_open = true;
                        h.pick = 0;
                        h.note = None;
                    }
                    cx.notify();
                }
            }),
            cx.subscribe_in(&query, window, |m: &mut Self, _, ev: &InputEvent, _, cx| {
                if let InputEvent::PressEnter { .. } = ev {
                    m.hub_search(cx);
                }
            }),
            cx.subscribe_in(&wh_q, window, |m: &mut Self, _, ev: &InputEvent, _, cx| {
                if let InputEvent::PressEnter { .. } = ev {
                    if let Some(h) = m.hub.as_mut() {
                        h.whs.collection = None;
                    }
                    m.wh_search(false, cx);
                }
            }),
            cx.subscribe_in(&sp_link, window, |m: &mut Self, _, ev: &InputEvent, _, cx| {
                if let InputEvent::PressEnter { .. } = ev {
                    let url = m.hub_input("spotify", cx).unwrap_or_default();
                    m.spotify_resolve(json!({"url": url.trim()}), cx);
                }
            }),
        ];
        let hub = self.hub.as_mut().unwrap();
        hub.link = Some(link);
        hub.query = Some(query);
        hub.wh_q = Some(wh_q);
        hub.sp_link = Some(sp_link);
        hub.subs = subs;
    }

    /// The section's box gets the focus when the hub opens or the section is chosen (the web's
    /// `input.focus()` in openCatalog / openLinkDialog / openWallhaven).
    fn hub_focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(h) = self.hub.as_mut() else { return };
        if !h.focus {
            return;
        }
        // `#media-dialog`, `#follow-dialog` and `#preset-dialog` open with their first control
        // focused (`showModal`): the preset (B13 final, QA C797). Its handle is the one the frame
        // drawn just now registered (a select keeps its handle in the element tree).
        let first = match h.panel.as_deref() {
            Some("media") => Some("md-preset"),
            Some("follow") => Some("fw-preset"),
            Some("presets") => Some("ps-pick"),
            Some(_) => return,
            None => None,
        };
        h.focus = false;
        if let Some(id) = first {
            window.defer(cx, move |w, cx| {
                if let Some(f) = crate::registry::find(w, id).and_then(|n| n.focus) {
                    f.focus(w, cx);
                }
            });
            return;
        }
        let e = match h.section.as_ref() {
            "catalog" => h.query.clone(),
            "wallhaven" => h.wh_q.clone(),
            "spotify" => h.sp_link.clone(),
            _ => h.link.clone(),
        };
        if let Some(e) = e {
            let f = e.read(cx).focus_handle(cx);
            window.defer(cx, move |w, cx| f.focus(w, cx));
        }
    }

    pub(super) fn render_hub(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        self.hub.as_ref()?;
        self.hub_inputs(window, cx);
        self.hub_focus(window, cx);
        let hub = self.hub.as_ref()?;
        let section = hub.section.clone();
        let panel = hub.panel.clone();
        // their own dialogs, as the web: `#tools-dialog` (34rem), `#preset-dialog` (46rem),
        // `#media-dialog` (36rem) and `#follow-dialog` (32rem); the hub gives way to them
        match panel.as_deref() {
            Some("tools") => {
                let body = self.hub_tools(cx);
                let cancel = cx.entity();
                return Some(Dialog::new("hub", t("Herramientas")).width(544.0).body(body).on_cancel(move |_, cx| cancel.update(cx, |m, cx| m.hub_back(cx))).into_any_element());
            }
            Some("presets") => return Some(self.render_preset_dialog(window, cx)),
            Some("media") => return Some(self.render_media_dialog(window, cx)),
            Some("follow") => return Some(self.render_follow_dialog(window, cx)),
            _ => {}
        }
        // the web's `.hub-nav`: a column of its entries at the left (12rem), on top when narrow
        let narrow = f32::from(window.viewport_size().width) <= 900.0;
        let mut nav = div().id("hub-nav").flex().flex_col().gap(px(tokens::SP_2)).flex_none();
        nav = if narrow { nav.w_full() } else { nav.w(px(192.)) };
        for (i, (v, n)) in HUB_SECTIONS.iter().enumerate() {
            let me = cx.entity();
            let v = SharedString::from(*v);
            let on = v == section;
            let vv = v.clone();
            nav = nav.child(scope_row(format!("hub-nav-{v}"), 100 + i as isize, hub_icon(&v), t(n), on, window, cx, move |_, cx| {
                let v = vv.clone();
                me.update(cx, |m, cx| {
                    if let Some(h) = m.hub.as_mut() {
                        h.section = v.clone();
                        h.note = None;
                        h.focus = true;
                    }
                    m.prefs.set(super::prefs::HUB, &v);
                    cx.notify();
                })
            }));
        }
        let nav = nav.child(registry::overlay(Meta::new("hub-nav", Role::Region).label(t("Qué bajar"))));
        let body = match (panel.as_deref(), section.as_ref()) {
            (Some("selection"), _) => self.wh_selection_panel(cx),
            (Some("preview"), _) => self.wh_preview_panel(window, cx),
            (Some("ask"), _) => self.wh_ask_panel(cx),
            (_, "link") => self.hub_link(window, cx),
            (_, "catalog") => self.hub_catalog(window, cx),
            (_, "spotify") => self.hub_spotify(window, cx),
            _ => self.hub_wallhaven(window, cx),
        };
        // the sections that show their own state line (`#cat-status`, «Un enlace», Spotify) keep
        // the note there; Wallhaven's panels show it under the dialog's body
        let own_note = panel.is_none() && matches!(section.as_ref(), "catalog" | "link" | "spotify");
        let note = if own_note { None } else { self.hub.as_ref().and_then(|h| h.note.clone()) };
        let cancel = cx.entity();
        // the web's #download-hub: 72rem wide, the panel never taller than the window (its top at
        // clamp(16, 8vh, 72) and as much under it), the nav at the left and the section in its place
        let vp = window.viewport_size();
        let top = (f32::from(vp.height) * 0.08).clamp(tokens::SP_16, 72.0);
        let height = 704f32.min(f32::from(vp.height) - 2.0 * top - 84.0 - if note.is_some() { 24.0 } else { 0.0 }).max(200.0);
        // Wallhaven and the catalogue keep their bars in view: only their lists scroll
        let own_scroll = panel.is_none() && matches!(section.as_ref(), "wallhaven" | "catalog");
        let section_body = div().id("hub-body").flex().flex_col().flex_1().min_w(px(0.)).min_h(px(0.)).when(own_scroll, |d| d.overflow_hidden()).when(!own_scroll, |d| d.overflow_y_scroll()).child(body);
        let grid = if panel.is_none() {
            let g = div().flex().gap(px(tokens::SP_16)).h(px(height));
            if narrow { g.flex_col().child(nav).child(section_body) } else { g.child(nav).child(section_body) }
        } else {
            div().flex().h(px(height)).child(section_body)
        };
        let d = Dialog::new("hub", t("Descargar"))
            .width(HUB_WIDE)
            .body(grid)
            .body(div().children(note.map(|n| Label::new("hub-note", n).muted().size(tokens::FS_12))))
            .on_cancel(move |_, cx| {
                // Esc leaves a panel first, then the hub
                cancel.update(cx, |m, cx| if m.hub.as_ref().is_some_and(|h| h.panel.is_some()) { m.hub_back(cx) } else { m.hub_close(cx) })
            });
        Some(d.into_any_element())
    }

    pub(super) fn hub_input(&self, which: &str, cx: &gpui::App) -> Option<String> {
        let h = self.hub.as_ref()?;
        let e = match which {
            "link" => h.link.as_ref()?,
            "wh" => h.wh_q.as_ref()?,
            "spotify" => h.sp_link.as_ref()?,
            _ => h.query.as_ref()?,
        };
        Some(e.read(cx).value().to_string())
    }

    /// The preset a link of this site starts with (`site_prefs`, else the default).
    fn site_preset(&self, url: &str) -> Option<Value> {
        let h = self.hub.as_ref()?;
        let site = bakin_core::mediadl::site_of(url);
        let id = h.media.get("site_prefs").and_then(|s| s.get(&site)).and_then(Value::as_str).or_else(|| h.media.get("default_preset").and_then(Value::as_str))?;
        h.media.get("presets").and_then(Value::as_array)?.iter().find(|p| p.get("id").and_then(Value::as_str) == Some(id)).cloned()
    }

    /// What «Un enlace» offers for what's in its box (`actionsFor` with the box in «media» mode:
    /// «Elegir formato y preset…» first, as Enter's choice).
    pub fn link_actions(&self, raw: &str) -> Vec<LinkAction> {
        let links = links_in(raw);
        if links.len() > 1 {
            let names: Vec<String> = links.iter().map(|u| label_for(u)).collect();
            let more = if names.len() > 3 { "…" } else { "" };
            let mut acts = vec![LinkAction {
                mode: "download",
                label: bakin_core::i18n::tr_vars("Descargar los {many} enlaces", &[("many", &links.len().to_string())]),
                hint: bakin_core::i18n::tr_vars("En cola, uno tras otro · {names}{x}", &[("names", &names.iter().take(3).cloned().collect::<Vec<_>>().join(", ")), ("x", &more)]),
                urls: links.clone(),
            }];
            if links.iter().any(|u| !is_wallhaven(u)) {
                acts.push(LinkAction { mode: "pick", label: t("Elegir formato para la música y los videos…").into(), hint: t("Los de Wallhaven se bajan como siempre").into(), urls: links });
            }
            return acts;
        }
        let Some(u) = links.into_iter().next() else { return Vec::new() };
        let one = |mode, label: String, hint: String| LinkAction { mode, label, hint, urls: vec![u.clone()] };
        if is_wallhaven(&u) {
            let single = { let l = u.to_lowercase(); l.contains("/w/") || l.contains("whvn.cc") || l.contains("w.wallhaven.cc") };
            return vec![if single {
                one("download", t("Bajar este fondo de Wallhaven").into(), t("En máxima calidad, con sus tags · queda en Imágenes › Wallhaven").into())
            } else {
                one("download", t("Bajar de Wallhaven (los 24 primeros)").into(), t("Una búsqueda o una colección pública · solo contenido apto").into())
            }];
        }
        let low = u.to_lowercase();
        if low.contains("open.spotify.com/") || low.starts_with("spotify:") {
            return vec![one("spotify", t("Buscar estos temas en YouTube Music").into(), t("De Spotify se toman solo los nombres; cada tema se baja de YouTube Music").into())];
        }
        let liked = self.hub.as_ref().is_some_and(|h| h.presets.iter().any(|(id, _)| id.as_ref() == "biliked"));
        if liked && (low.contains("?list=lm&") || low.contains("&list=lm&") || low.ends_with("?list=lm") || low.ends_with("&list=lm")) {
            return vec![
                one("pick", t("Elegir formato y preset…").into(), t("Recuerda que esta lista necesita cookies").into()),
                one("liked", t("Descargar tus «Me gusta» de YouTube Music").into(), t("Con el preset «Me gusta» (usa cookies: cierra Brave antes)").into()),
            ];
        }
        let p = self.site_preset(&u);
        let dl_hint = match &p {
            Some(p) => bakin_core::i18n::tr_vars("Con «{name}» · {p} · yt-dlp", &[("name", &p.get("name").and_then(Value::as_str).unwrap_or("")), ("p", &format_label(p))]),
            None => t("Música o video con yt-dlp").to_string(),
        };
        vec![
            one("pick", t("Elegir formato y preset…").into(), t("MP3, M4A, OPUS, FLAC… o video, antes de bajar").into()),
            one("download", format!("{} {}", t("Descargar"), label_for(&u)), dl_hint),
            one("follow", t("Seguir…").into(), t("Canal o playlist: Bakin revisa cada tanto y baja solo lo nuevo").into()),
        ]
    }

    /// A choice under the box, picked (Enter or a click): `runLinkAction`. As the web's `#go`, the
    /// hub gives way to what was picked (`#media-dialog`, `#follow-dialog`), or closes once queued.
    pub fn link_run(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        let raw = self.hub_input("link", cx).unwrap_or_default();
        // the empty box lists the links used lately: Enter downloads one (`bakin.recent`)
        if raw.trim().is_empty() {
            if let Some(u) = self.recent_links().into_iter().nth(i) {
                self.did("baja un enlace reciente".to_string());
                let preset = self.site_preset(&u).and_then(|p| p.get("id").and_then(Value::as_str).map(String::from)).unwrap_or_default();
                self.queue_link(u, json!({"preset": preset}), cx);
            }
            return;
        }
        let Some(a) = self.link_actions(&raw).into_iter().nth(i) else { return };
        let url = a.urls.first().cloned().unwrap_or_default();
        match a.mode {
            "pick" => {
                // the Wallhaven ones go as always; the rest to the dialog
                let (wh, web): (Vec<String>, Vec<String>) = a.urls.iter().cloned().partition(|u| is_wallhaven(u));
                for u in wh {
                    self.remember_link(&u);
                    let _ = self.dl.call("start", json!({"mode": "download", "url": u, "options": {}}));
                }
                self.media_open(web, window, cx);
            }
            "follow" => self.follow_open(url, cx),
            "liked" => self.hub_liked(cx),
            "spotify" => {
                if let Some(e) = self.hub.as_ref().and_then(|h| h.sp_link.clone()) {
                    e.update(cx, |s, cx| s.set_value(url.clone(), window, cx));
                }
                if let Some(h) = self.hub.as_mut() {
                    h.section = "spotify".into();
                    h.focus = true;
                }
                self.prefs.set(super::prefs::HUB, "spotify");
                self.spotify_resolve(json!({"url": url}), cx);
            }
            _ => {
                if a.urls.len() > 1 {
                    // `startMany`: each with its site's preset, one toast for all
                    let (mut ok, mut skipped) = (0, 0);
                    for u in a.urls {
                        self.remember_link(&u);
                        let preset = self.site_preset(&u).and_then(|p| p.get("id").and_then(Value::as_str).map(String::from)).unwrap_or_default();
                        match self.dl.call("start", json!({"mode": "download", "url": u, "options": {"preset": preset}})) {
                            Ok(v) if v.get("ok").and_then(Value::as_bool) == Some(true) => ok += 1,
                            _ => skipped += 1,
                        }
                    }
                    let n = |x: i32| x.to_string();
                    self.show_toast(if skipped > 0 {
                        bakin_core::i18n::tr_vars("{ok} en cola · {skipped} omitidos (ver el registro en Descargas).", &[("ok", &n(ok)), ("skipped", &n(skipped))])
                    } else {
                        bakin_core::i18n::tr_vars("{ok} en cola.", &[("ok", &n(ok))])
                    }, cx);
                    self.hub_close(cx);
                } else {
                    let preset = self.site_preset(&url).and_then(|p| p.get("id").and_then(Value::as_str).map(String::from)).unwrap_or_default();
                    self.queue_link(url, json!({"preset": preset}), cx);
                }
            }
        }
        cx.notify();
    }

    fn hub_link(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let h = self.hub.as_ref().unwrap();
        let input = h.link.clone().unwrap();
        let text = input.read(cx).value().to_string();
        let mut search = Search::new("hub-link", 105, t("Enlace para descargar"), &input).inline(true).empty_text(t("Eso no parece un enlace: pega uno completo, con https://"));
        if h.link_open && !text.trim().is_empty() {
            let acts = self.link_actions(&text);
            search = search.results(acts.into_iter().map(|a| SearchResult::new(a.label).text(a.hint)).collect(), h.pick);
        } else if h.link_open {
            // the empty box: the links used lately (`go.source` with no text)
            let recent = self.recent_links();
            if !recent.is_empty() {
                search = search.results(recent.iter().map(|u| SearchResult::new(super::dl_dialogs::label_for(u)).text(t("Reciente · Enter para descargar"))).collect(), h.pick);
            }
        }
        let (me, me2, me3) = (cx.entity(), cx.entity(), cx.entity());
        let search = search
            .on_select(move |i, _, cx| {
                me.update(cx, |m, cx| {
                    if let Some(h) = m.hub.as_mut() {
                        h.pick = i;
                    }
                    cx.notify();
                })
            })
            .on_pick(move |i, w, cx| me2.update(cx, |m, cx| m.link_run(i, w, cx)))
            .on_dismiss(move |_, cx| {
                me3.update(cx, |m, cx| {
                    if let Some(h) = m.hub.as_mut() {
                        h.link_open = false;
                    }
                    cx.notify();
                })
            });
        // `.dialog-form`: 16 px between the lead, the box, the hint and the card
        let col = div()
            .flex()
            .flex_col()
            .gap(px(tokens::SP_16))
            .min_w(px(0.))
            .child(Label::new("hub-lead", t("Pega el enlace de un tema, un video, una playlist o un canal.")).muted().size(tokens::FS_14))
            .child(search);
        let h = self.hub.as_ref().unwrap();
        let liked = h.presets.iter().any(|(id, _)| id.as_ref() == "biliked");
        let me = cx.entity();
        // «Tus «Me gusta» de YouTube Music» (`.hub-card`): the private list read once with your cookies
        let card = div()
            .id("hub-liked")
            .flex()
            .items_center()
            .justify_between()
            .gap(px(tokens::SP_12))
            .mt(px(tokens::SP_10))
            .pl(px(tokens::SP_16))
            .pr(px(tokens::SP_12))
            .py(px(tokens::SP_12))
            .rounded(px(tokens::R_16))
            .bg(color(tokens::C_FILL_1))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(tokens::SP_2))
                    .flex_1()
                    .min_w(px(0.))
                    .child(Label::new("hub-liked-title", t("Tus «Me gusta» de YouTube Music")).size(tokens::FS_16).weight(gpui::FontWeight::SEMIBOLD))
                    .child(dl_kit::para("hub-liked-hint", if liked { t("Tu lista privada, leída una vez con tus cookies; cada tema se baja como público.") } else { t("Falta el preset «Me gusta»: restáuralo en Configuración › Descargas.") }, tokens::FS_13, true)),
            )
            .child(Chip::new("hub-liked-go", 132, t("Bajarlos")).plain(true).font(tokens::FS_16).disabled(!liked).on_click(move |_, _, cx| me.update(cx, |m, cx| m.hub_liked(cx))));
        let _ = window;
        col.child(dl_kit::para("hub-hint", t("Enter: eliges el formato y se baja. En la lista también: «Descargar ya» o «Seguir…» (baja solo lo nuevo, cada tanto)."), tokens::FS_12, true))
            .child(card)
            .into_any_element()
    }

    /// «Bajarlos»: the YouTube Music likes with the «Me gusta» preset (`MEDIA.liked_url`).
    fn hub_liked(&mut self, cx: &mut Context<Self>) {
        self.dl_do("start", json!({"mode": "download", "url": bakin_core::mediadl::LIKED_MUSIC_URL, "options": {"preset": "biliked"}}), |m, r, cx| {
            if m.job_toast(&r, cx) {
                m.hub_close(cx);
            }
        }, cx);
    }

    fn hub_catalog(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let h = self.hub.as_ref().unwrap();
        let q = h.query.clone().unwrap();
        let me = cx.entity();
        let search = Chip::new("cat-search", 110, t("Buscar")).primary(true).font(tokens::FS_16).disabled(h.busy).on_click(move |_, _, cx| me.update(cx, |m, cx| m.hub_search(cx)));
        // `.wh-search`: the box and «Buscar»
        let mut col = div()
            .flex()
            .flex_col()
            .size_full()
            .min_h(px(0.))
            .gap(px(tokens::SP_12))
            .min_w(px(0.))
            .child(div().flex().items_center().gap(px(tokens::SP_8)).min_w(px(0.)).child(div().flex_1().min_w(px(0.)).child(search_field("hub-query", 105, t("Buscar música"), &q, window, cx))).child(search));
        // «Qué buscar»: Temas / Álbumes / Artistas / Playlists (a new search when there are words)
        let me = cx.entity();
        let kinds = chip_group("cat-kind", 111, t("Qué buscar"), CATALOG_KINDS.iter().map(|(v, n)| (SharedString::from(*v), t(n))), &h.cat_kind.clone(), false, window, cx, move |v, _, cx| {
            let v = v.clone();
            me.update(cx, |m, cx| {
                if let Some(h) = m.hub.as_mut() {
                    h.cat_kind = v;
                }
                if m.hub_input("query", cx).is_some_and(|q| !q.trim().is_empty()) {
                    m.hub_search(cx);
                }
                cx.notify();
            })
        });
        col = col.child(kinds);
        let h = self.hub.as_ref().unwrap();
        let page = h.cat_page.clone();
        let (songs, tiles): (Vec<Value>, Vec<Value>) = match &page {
            Some(p) if p.get("kind").and_then(Value::as_str) == Some("artist") => (arr(p, "songs"), arr(p, "albums")),
            Some(p) => (arr(p, "tracks"), Vec::new()),
            None if h.results_kind.as_ref() == "songs" => (h.results.clone(), Vec::new()),
            None => (Vec::new(), h.results.clone()),
        };
        if let Some(p) = &page {
            let (me, me2) = (cx.entity(), cx.entity());
            let kind = p.get("kind").and_then(Value::as_str).unwrap_or("");
            let title = p.get("title").and_then(Value::as_str).unwrap_or("").to_string();
            let thumb = p.get("thumb").and_then(Value::as_str).and_then(|u| h.thumbs.get(u)).cloned();
            let mut head = div()
                .flex()
                .items_center()
                .gap(px(tokens::SP_12))
                .child(Chip::new("cat-back", 112, t("← Resultados")).plain(true).font(tokens::FS_16).on_click(move |_, _, cx| me.update(cx, |m, cx| m.cat_back(cx))))
                .child(crate::bakin::cover::Cover::new("cat-page-art", thumb, 54.4).radius(tokens::R_12).round(kind == "artist").icon(None))
                .child(div().flex().flex_col().flex_1().min_w(px(0.)).child(Label::new("cat-page-title", title).size(tokens::FS_16).weight(gpui::FontWeight::SEMIBOLD)).child(Label::new("cat-page-sub", page_line(p)).muted().size(tokens::FS_13)));
            if kind != "artist" {
                head = head.child(Chip::new("cat-page-all", 113, t("Bajar todo")).font(tokens::FS_16).on_click(move |_, _, cx| me2.update(cx, |m, cx| m.cat_download_page(cx))));
            }
            col = col.child(head);
        }
        // `#cat-status`: what to do, «Buscando…», what went wrong; empty once there are results
        let status = match (&h.note, h.searched || page.is_some()) {
            (Some(n), _) => Some(Label::new("hub-note", n.clone()).muted().size(tokens::FS_12).into_any_element()),
            (None, false) => Some(hint("cat-status", t("Busca en YouTube Music. Lo que ya tienes aparece marcado."))),
            // the web's `#cat-status` stays there empty: one more 12 px gap above the results (C799)
            _ => Some(div().into_any_element()),
        };
        col = col.children(status);
        let mut list = div().id("cat-results").flex().flex_col().gap(px(tokens::SP_10)).min_h(px(0.)).flex_shrink(1.0).overflow_y_scroll();
        let mut song_list = div().flex().flex_col().gap(px(tokens::SP_2));
        for (i, it) in songs.iter().enumerate() {
            let key = cat_key(it);
            let dur = it.get("duration").and_then(Value::as_f64).map(|d| format!("{}:{:02}", d as u64 / 60, d as u64 % 60)).unwrap_or_default();
            let mut line = [it.get("artist"), it.get("album")].into_iter().flatten().filter_map(Value::as_str).filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · ");
            // the same song from another source (its video, a lyric video…): said, never hidden
            if it.get("same_as").and_then(Value::as_str).is_some_and(|s| !s.is_empty()) {
                line = if line.is_empty() { t("el mismo tema de otra fuente").to_string() } else { format!("{line} · {}", t("el mismo tema de otra fuente")) };
            }
            let me = cx.entity();
            let card = it.clone();
            song_list = song_list.child(
                crate::bakin::catalog::CatalogSong::new(SharedString::from(format!("cat-{i}")), 140 + i as isize, it.get("title").and_then(Value::as_str).unwrap_or("").to_string(), line, dur)
                    .picture(it.get("thumb").and_then(Value::as_str).and_then(|u| h.thumbs.get(u)).cloned())
                    .ticked(h.picked.contains_key(&key))
                    .have(it.get("have").and_then(Value::as_bool).unwrap_or(false))
                    .explicit(it.get("explicit").and_then(Value::as_bool).unwrap_or(false))
                    .available(it.get("available").and_then(Value::as_bool).unwrap_or(true))
                    .on_tick(move |on, _, cx| {
                        let (key, card) = (key.clone(), card.clone());
                        me.update(cx, |m, cx| {
                            if let Some(h) = m.hub.as_mut() {
                                if on {
                                    h.picked.insert(key, card);
                                } else {
                                    h.picked.remove(&key);
                                }
                            }
                            cx.notify();
                        })
                    }),
            );
        }
        if !songs.is_empty() {
            list = list.child(song_list);
        }
        if page.as_ref().is_some_and(|p| p.get("kind").and_then(Value::as_str) == Some("artist")) && !tiles.is_empty() {
            list = list.child(div().mt(px(tokens::SP_6)).child(h3("cat-albums-title", &t("Álbumes y sencillos"))));
        }
        // the tiles (`.cat-tiles`: minmax(150px, 1fr)), as many to a row as fit the section
        let width = (if f32::from(window.viewport_size().width) <= 900.0 { f32::from(window.viewport_size().width) - 80.0 } else { HUB_WIDE.min(f32::from(window.viewport_size().width) - tokens::SP_32) - 44.0 - 192.0 - 16.0 }).max(160.0);
        let per = ((width + tokens::SP_10) / (150.0 + tokens::SP_10)).floor().max(1.0);
        let tile_w = ((width - (per - 1.0) * tokens::SP_10) / per).floor();
        let mut grid = div().id("cat-tiles").flex().flex_wrap().gap(px(tokens::SP_10));
        for (i, c) in tiles.iter().enumerate() {
            let kind = match c.get("kind").and_then(Value::as_str) {
                Some("artist") => crate::bakin::catalog::TileKind::Artist,
                Some("playlist") => crate::bakin::catalog::TileKind::Playlist,
                _ => crate::bakin::catalog::TileKind::Album,
            };
            let line = if kind == crate::bakin::catalog::TileKind::Artist { t("Artista").to_string() } else { tile_line(c) };
            let me = cx.entity();
            let card = c.clone();
            grid = grid.child(
                crate::bakin::catalog::CatalogTile::new(SharedString::from(format!("cat-t-{i}")), 160 + i as isize, kind, c.get("title").and_then(Value::as_str).unwrap_or("").to_string(), line, tile_w)
                    .picture(c.get("thumb").and_then(Value::as_str).and_then(|u| h.thumbs.get(u)).cloned())
                    .on_open(move |_, cx| {
                        let card = card.clone();
                        me.update(cx, |m, cx| m.cat_open(card, cx))
                    }),
            );
        }
        if !tiles.is_empty() {
            list = list.child(grid);
        }
        col = col.child(list);
        let n = h.picked.len();
        let label = if n > 0 { bakin_core::i18n::tr_vars("Bajar ({n})", &[("n", &n.to_string())]) } else { t("Bajar").to_string() };
        let picked = [if n > 0 { bakin_core::i18n::tn("{n} elegido", "{n} elegidos", n as i64, &[]) } else { String::new() }, super::dl_more::today_left(n, self.dl.snapshot().today)].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · ");
        let me = cx.entity();
        col.child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .justify_end()
                .gap(px(tokens::SP_12))
                .when(!picked.is_empty(), |d| d.child(hint("cat-picked", picked)))
                .child(Chip::new("cat-download", 130, label).primary(true).font(tokens::FS_16).disabled(n == 0).on_click(move |_, _, cx| me.update(cx, |m, cx| m.hub_catalog_download(cx)))),
        )
        .into_any_element()
    }

    fn hub_search(&mut self, cx: &mut Context<Self>) {
        let Some(q) = self.hub_input("query", cx) else { return };
        if q.trim().is_empty() {
            return;
        }
        let kind = self.hub.as_ref().map(|h| h.cat_kind.to_string()).unwrap_or_else(|| "songs".into());
        if let Some(h) = self.hub.as_mut() {
            h.busy = true;
            h.cat_page = None;
            h.note = Some(t("Buscando…"));
        }
        self.dl_do("catalog_search", json!({"q": q.trim(), "kind": kind.clone()}), move |m, r, cx| {
            let Some(h) = m.hub.as_mut() else { return };
            h.busy = false;
            h.note = None;
            h.searched = true;
            match r {
                Ok(v) if v.get("items").is_some() => {
                    h.results = v["items"].as_array().cloned().unwrap_or_default();
                    h.results_kind = kind.into();
                    if h.results.is_empty() {
                        // bakin-catalog says what to try (fewer words, another kind, a link pasted here)
                        h.note = Some(t(v.get("hint").and_then(Value::as_str).unwrap_or("Nada con esas palabras.")));
                    }
                    let urls: Vec<String> = h.results.iter().filter_map(|r| r.get("thumb").and_then(Value::as_str).map(String::from)).collect();
                    m.hub_thumbs(urls, cx);
                }
                Ok(v) => {
                    h.results.clear();
                    h.note = v.get("error").and_then(Value::as_str).map(|e| SharedString::from(t(e).to_string()));
                }
                Err(e) => {
                    h.results.clear();
                    h.note = Some(e.into());
                }
            }
        }, cx);
    }

    /// A tile: its page (an album's or a playlist's songs; an artist's songs and albums).
    pub fn cat_open(&mut self, card: Value, cx: &mut Context<Self>) {
        let kind = card.get("kind").and_then(Value::as_str).unwrap_or("album").to_string();
        let id = card.get("id").and_then(Value::as_str).unwrap_or("").to_string();
        if let Some(h) = self.hub.as_mut() {
            h.note = Some(t("Abriendo…"));
        }
        self.did(format!("abre en el catálogo: {kind}"));
        self.dl_do("catalog_page", json!({"kind": kind, "id": id}), |m, r, cx| {
            let Some(h) = m.hub.as_mut() else { return };
            h.note = None;
            match r {
                Ok(v) if v.get("page").is_some_and(Value::is_object) => {
                    let p = v["page"].clone();
                    let mut urls: Vec<String> = ["songs", "albums", "tracks"].iter().flat_map(|k| arr(&p, k)).filter_map(|c| c.get("thumb").and_then(Value::as_str).map(String::from)).collect();
                    urls.extend(p.get("thumb").and_then(Value::as_str).map(String::from));
                    h.cat_page = Some(p);
                    m.hub_thumbs(urls, cx);
                }
                Ok(v) => h.note = Some(t(v.get("error").and_then(Value::as_str).unwrap_or("No se pudo abrir."))),
                Err(e) => h.note = Some(e.into()),
            }
            cx.notify();
        }, cx);
    }

    /// «← Resultados»: back to the search's results.
    pub fn cat_back(&mut self, cx: &mut Context<Self>) {
        if let Some(h) = self.hub.as_mut() {
            h.cat_page = None;
            h.note = None;
        }
        cx.notify();
    }

    /// «Bajar todo»: the album or playlist opened, as one list.
    fn cat_download_page(&mut self, cx: &mut Context<Self>) {
        let Some(p) = self.hub.as_ref().and_then(|h| h.cat_page.clone()) else { return };
        let item = json!({"kind": p.get("kind").cloned().unwrap_or(json!("album")), "id": p.get("id").cloned().unwrap_or(Value::Null), "playlist": p.get("playlist").cloned().unwrap_or(Value::Null)});
        self.cat_queue(vec![item], false, cx);
    }

    fn hub_catalog_download(&mut self, cx: &mut Context<Self>) {
        let Some(h) = self.hub.as_ref() else { return };
        let items: Vec<Value> = h.picked.values().cloned().collect();
        self.cat_queue(items, true, cx);
    }

    fn cat_queue(&mut self, items: Vec<Value>, clear: bool, cx: &mut Context<Self>) {
        let preset = self.hub.as_ref().map(|h| h.preset.to_string()).unwrap_or_default();
        self.dl_do("catalog_download", json!({"items": items, "preset": preset}), move |m, r, cx| {
            let msg = r.as_ref().ok().and_then(|v| v.get("message").and_then(Value::as_str)).map(|s| t(s).to_string());
            match msg {
                Some(s) => m.show_toast(s, cx),
                None => m.dl_toast(&r, Some("En cola."), cx),
            }
            let ok = matches!(&r, Ok(v) if v.get("ok").and_then(Value::as_bool) != Some(false));
            if let (true, true, Some(h)) = (clear, ok, m.hub.as_mut()) {
                h.picked.clear();
            }
        }, cx);
    }
}

/// `.chips.compact .gm-chip`: 13 px, 1.9rem high, 10 px at the sides, no fill at rest.
/// `.dl-card { container-type: inline-size }` and `@container (max-width: 760px)`: the card's
/// inside (the window less the sidebar, unless it's a drawer, the gaps and the card's 16 px
/// padding) is 760 px or less, so each row puts its state under the title.
pub fn rows_stacked(layout: Layout) -> bool {
    let side = if layout.narrow { 0.0 } else { crate::bakin::sidebar::WIDTH + super::GAP };
    layout.width - 2.0 * super::PAD - side - 2.0 * tokens::SP_16 <= 760.0
}

fn new_row(stacked: bool, id: impl Into<SharedString>, tab: isize, title: impl Into<SharedString>) -> DownloadRow {
    DownloadRow::new(id, tab, title).stacked(stacked)
}

pub fn compact(c: crate::components::Pressable) -> crate::components::Pressable {
    c.plain(true).font(tokens::FS_13).min_height(30.4).pad_x(tokens::SP_10)
}

/// A sidebar column (`.sidebar`): its cards 10 px apart, scrolling on its own, room for their lift.
pub fn side_column(id: &'static str, cards: Vec<AnyElement>) -> AnyElement {
    div()
        .id(id)
        .flex()
        .flex_col()
        .flex_none()
        .w(px(crate::bakin::sidebar::WIDTH + 8.0))
        .min_h(px(0.))
        .overflow_y_scroll()
        .gap(px(super::GAP))
        .pt(px(tokens::SP_4))
        .px(px(tokens::SP_4))
        .pb(px(super::PAD))
        .mx(px(-4.))
        .children(cards)
        .child(registry::overlay(Meta::new(id, Role::Region)))
        .into_any_element()
}

/// A file of Convertir (`.cv-item`): its picture or kind, the name, what will happen or happened,
/// a meter while it converts; a green line when done, a red one when it failed, dimmed when it
/// can't become the format chosen.
fn cv_item(i: usize, name: &str, meta: &str, status: &str, progress: f32, kind: &str, dim: bool, actions: AnyElement) -> AnyElement {
    let ring = match status {
        "done" => Some(0x5ad29673),
        "error" => Some(0xff6e6e80),
        _ => None,
    };
    let art = match kind {
        "image" => icons::DL_WALLHAVEN,
        "video" => crate::bakin::icons::GRID,
        _ => icons::DL_MEDIA,
    };
    let id: SharedString = format!("cv-f-{i}").into();
    div()
        .id(id.clone())
        .flex()
        .items_center()
        .gap(px(tokens::SP_12))
        .px(px(tokens::SP_10))
        .py(px(tokens::SP_8))
        .rounded(px(tokens::R_16))
        .bg(color(tokens::C_FILL_2))
        .border_1()
        .border_color(color(ring.unwrap_or(0xffffff0d)))
        .when(dim, |d| d.opacity(0.5))
        .child(div().flex().flex_none().items_center().justify_center().size(px(48.)).rounded(px(tokens::R_12)).bg(color(tokens::C_FILL_2)).child(crate::bakin::icon(art, 24.0, tokens::GM_INK_MUTED)))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(tokens::SP_4))
                .flex_1()
                .min_w(px(0.))
                .child(div().font_weight(gpui::FontWeight::SEMIBOLD).overflow_hidden().whitespace_nowrap().text_ellipsis().child(name.to_string()))
                .child(div().text_size(px(13.333)).text_color(color(if status == "error" { tokens::C_DANGER_SOFT } else { tokens::GM_INK_MUTED })).overflow_hidden().when(status != "error", |d| d.whitespace_nowrap().text_ellipsis()).child(meta.to_string()))
                .when(status == "working", |d| d.child(crate::components::Meter::new(format!("cv-f-{i}-meter"), t("Progreso"), Some(progress)))),
        )
        .child(actions)
        .child(registry::overlay(Meta::new(id, Role::Region).label(format!("{name} · {meta}"))))
        .into_any_element()
}

/// «hace 5 min», «hace 3 h», «hace 2 d», «todavía no» (`ago`).
fn ago(ts: Option<f64>) -> String {
    let Some(ts) = ts.filter(|t| *t > 0.0) else { return t("todavía no").to_string() };
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(ts);
    let m = ((now - ts) / 60.0).round().max(0.0) as i64;
    if m < 60 {
        bakin_core::i18n::tr_vars("hace {n} min", &[("n", &m.to_string())])
    } else if m < 1440 {
        bakin_core::i18n::tr_vars("hace {n} h", &[("n", &((m as f64 / 60.0).round() as i64).to_string())])
    } else {
        bakin_core::i18n::tr_vars("hace {n} d", &[("n", &((m as f64 / 1440.0).round() as i64).to_string())])
    }
}

/// «Qué buscar» in «Buscar música».
pub const CATALOG_KINDS: [(&str, &str); 4] = [("songs", "Temas"), ("albums", "Álbumes"), ("artists", "Artistas"), ("playlists", "Playlists")];

fn arr(v: &Value, k: &str) -> Vec<Value> {
    v.get(k).and_then(Value::as_array).cloned().unwrap_or_default()
}

/// The web's `catKey`: `kind:id`.
fn cat_key(c: &Value) -> String {
    format!("{}:{}", c.get("kind").and_then(Value::as_str).unwrap_or("song"), c.get("id").and_then(Value::as_str).unwrap_or(""))
}

/// An album's or a playlist's tile: «Álbum · Artista · 2026 · 12 temas».
fn tile_line(c: &Value) -> String {
    let mut parts: Vec<String> = Vec::new();
    if let Some(ty) = c.get("type").and_then(Value::as_str).filter(|s| !s.is_empty()) {
        parts.push(t(ty).to_string());
    }
    for k in ["artist", "year"] {
        if let Some(s) = c.get(k).and_then(Value::as_str).filter(|s| !s.is_empty()) {
            parts.push(s.to_string());
        }
    }
    if let Some(n) = c.get("count").and_then(Value::as_i64).filter(|n| *n > 0) {
        parts.push(bakin_core::i18n::tr_vars("{n} temas", &[("n", &n.to_string())]));
    }
    parts.join(" · ")
}

/// The opened page's line (`#cat-page-sub`).
fn page_line(p: &Value) -> String {
    if p.get("kind").and_then(Value::as_str) == Some("artist") {
        return match p.get("subscribers").and_then(Value::as_str).filter(|s| !s.is_empty()) {
            Some(s) => format!("{s} suscriptores"),
            None => t("Artista").to_string(),
        };
    }
    let mut parts: Vec<String> = Vec::new();
    match p.get("type").and_then(Value::as_str).filter(|s| !s.is_empty()) {
        Some(ty) => parts.push(t(ty).to_string()),
        None if p.get("kind").and_then(Value::as_str) == Some("playlist") => parts.push("Playlist".into()),
        None => {}
    }
    for k in ["artist", "year"] {
        if let Some(s) = p.get(k).and_then(Value::as_str).filter(|s| !s.is_empty()) {
            parts.push(s.to_string());
        }
    }
    parts.push(bakin_core::i18n::tr_vars("{n} temas", &[("n", &arr(p, "tracks").len().to_string())]));
    parts.join(" · ")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// C931: «Seguidos» empty names Wallhaven's menu item, in Spanish and in English.
    #[test]
    fn the_follow_hint_names_the_menu_item() {
        assert!(FOLLOW_HINT.contains("«Seguir esta búsqueda…» en el menú ⋯") && !FOLLOW_HINT.contains("desde su ⋯"));
        let en = bakin_core::i18n::tr_in(bakin_core::i18n::Lang::En, FOLLOW_HINT);
        assert!(en.contains("«Follow this search…»"), "{en}");
    }

    /// `@container (max-width: 760px)` on `.dl-card` (B13 final, C794): 720 and 980 stack the
    /// state under the title, 1280 keeps its column.
    #[test]
    fn rows_stack_when_the_card_is_760_or_less() {
        assert!(rows_stacked(Layout::for_width(720.0)));
        assert!(rows_stacked(Layout::for_width(980.0)));
        assert!(!rows_stacked(Layout::for_width(1280.0)));
    }

    #[test]
    fn links_in_what_was_pasted() {
        assert_eq!(links_in("https://a.com/x https://b.com/y"), vec!["https://a.com/x", "https://b.com/y"]);
        assert_eq!(links_in("https://a.com/xhttps://b.com/y"), vec!["https://a.com/x", "https://b.com/y"]);
        assert_eq!(links_in("esto no es un enlace"), Vec::<String>::new());
        assert_eq!(links_in("https://a.com/x, https://a.com/x"), vec!["https://a.com/x"]);
        assert!(is_wallhaven("https://wallhaven.cc/w/abc123"));
        assert!(is_wallhaven("whvn.cc/abc"));
        assert!(!is_wallhaven("https://www.youtube.com/watch?v=x"));
    }

    #[test]
    fn a_format_as_the_web_writes_it() {
        assert_eq!(format_label(&json!({"mode": "audio", "audio_format": "opus"})), "OPUS");
        assert_eq!(format_label(&json!({"mode": "video", "video_max_height": 1080})), "Video ≤1080p");
        assert_eq!(cv_label("webp"), "WebP");
    }
}
