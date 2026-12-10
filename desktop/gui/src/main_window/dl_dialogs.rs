//! The «Descargar» dialogs the web has and the native window lacked (B13 area b, QA C730–C749;
//! docs/research/2026-11-13-b13-descargas.md «Quedan» 35–42), ported 1:1 from `desktop/ui`:
//!
//! * `#media-dialog` «Descargar música o video» («Elegir formato y preset…» of «Un enlace»): the
//!   links, the analysis (thumbnail, title, «Música» / «Video» and why, a playlist's songs to tick
//!   with «Todos / Solo nuevos / Ninguno»), «Solo un tramo», «Un archivo por capítulo»,
//!   «Subtítulos dentro del video», the preset (changing it for an analysed link makes that site
//!   start with it), «Solo audio / Video», the format, quality or resolution, and the line that
//!   says where it goes and with which cookies. Nothing is queued without «Descargar».
//! * `#follow-dialog` «Seguir»: the preset, «Revisar» every 6 h / 12 h / day / week, «Solo lo nuevo
//!   de ahora en adelante».
//! * `#preset-dialog` «Presets de música y video», the whole editor: the preset to edit, «Nuevo /
//!   Duplicar / Eliminar», every field in two columns (one under 900 px), cookies folded unless on,
//!   «Importar del script…», «Registrar lo que ya tengo», «Restaurar presets de Bakin», «Guardar».
//! * The smaller pieces: the links used lately under the empty link box (`bakin.recent`), and the
//!   web's «Bajando… [Ver]» toast when something is queued.
//!
//! Each is its own dialog over the window, as the web: picking a choice in the link box closes the
//! hub and opens the dialog (`#go`'s `gm-select`); Presets and Herramientas open over Configuración.

use std::collections::BTreeSet;

use gpui::{div, prelude::*, px, AnyElement, Context, Entity, SharedString, Window};
use gpui_kit::component::input::InputState;
use serde_json::{json, Map, Value};

use super::dl_kit::{chip_group, field, h3, hint};
use super::dl_view::format_label;
use super::{t, MainWindow};
use crate::bakin::disclosure::Disclosure;
use crate::components::{Badge, Check, CheckState, Chip, Dialog, FieldLabel, Label, Note, ScrollArea, Select, Tone, ToggleRow};
use crate::registry::{self, Meta, Role};
use crate::{color, tokens};

/// `DL_ICON.video`.
pub const ICON_VIDEO: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="5" width="18" height="14" rx="3"/><path d="m10 9 5 3-5 3z"/></svg>"##;

/// `#md-format`: value, label, title.
pub const MD_FORMATS: [(&str, &str); 7] = [("mp3", "MP3"), ("m4a", "M4A"), ("opus", "OPUS"), ("flac", "FLAC"), ("ogg", "OGG"), ("wav", "WAV"), ("best", "Original")];
/// `#md-quality`.
pub const MD_QUALITIES: [(&str, &str); 4] = [("0", "Máxima"), ("320", "320 kbps"), ("192", "192 kbps"), ("128", "128 kbps")];
/// `#md-height` and `#ps-height`.
pub const MD_HEIGHTS: [(&str, &str); 6] = [("0", "Máxima"), ("2160", "4K"), ("1440", "1440p"), ("1080", "1080p"), ("720", "720p"), ("480", "480p")];
/// `#fw-every`.
pub const FW_EVERY: [(&str, &str); 4] = [("6", "Cada 6 h"), ("12", "Cada 12 h"), ("24", "Cada día"), ("168", "Cada semana")];
/// `#ps-template`: the key in `MEDIA.templates`, its label.
pub const PS_TEMPLATES: [(&str, &str); 6] = [
    ("artist", "Artista - Título [ID]"),
    ("index", "01 - Título [ID] (orden de la playlist)"),
    ("title", "Título [ID]"),
    ("date", "AAAAMMDD - Título [ID]"),
    ("artist_folder", "Artista\\Título [ID] (carpeta por artista)"),
    ("custom", "Personalizado…"),
];
/// `#ps-sb`.
pub const PS_SPONSORBLOCK: [(&str, &str); 5] = [
    ("off", "Desactivado"),
    ("conservative", "Conservador: solo sponsors (recomendado)"),
    ("moderate", "Moderado: + autopromoción"),
    ("aggressive", "Agresivo: + intro y outro"),
    ("custom", "Personalizado…"),
];
/// `#ps-format`.
pub const PS_FORMATS: [(&str, &str); 7] = [("mp3", "MP3"), ("m4a", "M4A"), ("opus", "OPUS"), ("flac", "FLAC"), ("ogg", "OGG"), ("wav", "WAV"), ("best", "Original (sin reconvertir)")];
/// `#ps-quality`.
pub const PS_QUALITIES: [(&str, &str); 4] = [("0", "Máxima (VBR)"), ("320", "320 kbps"), ("192", "192 kbps"), ("128", "128 kbps")];
/// `#ps-cmode`, `#ps-csource`.
pub const PS_COOKIES: [(&str, &str); 3] = [("off", "No"), ("auto", "Solo si el sitio lo pide"), ("always", "Siempre")];
pub const PS_SOURCES: [(&str, &str); 3] = [("browser", "Del navegador"), ("file", "Archivo cookies.txt"), ("vault", "Guardadas en Bakin (cifradas)")];
/// The links «Un enlace» remembers (`bakin.recent`: the web's six).
pub const RECENT: &str = "recent";

/// `#media-dialog` while it's open.
pub struct MediaDialog {
    pub urls: Vec<String>,
    pub analyzing: bool,
    /// `media_analyze`'s answer (ok), or why it couldn't.
    pub info: Option<Value>,
    pub failed: Option<String>,
    pub preset: SharedString,
    /// The user chose the preset, or what to download, its format, quality or resolution, by hand:
    /// the analysis doesn't change them any more (QA C760).
    pub picked: bool,
    /// «Listo: los enlaces de {site} van a empezar con «{x}».»
    pub site_note: Option<String>,
    pub mode: SharedString,
    pub format: SharedString,
    pub quality: SharedString,
    pub height: SharedString,
    /// A playlist's songs ticked (their `index`).
    pub on: BTreeSet<i64>,
    pub clip: bool,
    pub from: Entity<InputState>,
    pub to: Entity<InputState>,
    pub chapters: bool,
    pub subs: bool,
    /// A video inside a real playlist: the whole list instead of the song (QA C951; the song by
    /// default).
    pub whole: bool,
    /// A list bigger than [`bakin_core::mediadl::PLAYLIST_CAP`]: all of it, asked for (C952).
    pub all_items: bool,
}

/// `#follow-dialog` while it's open.
pub struct FollowDialog {
    pub url: String,
    pub preset: SharedString,
    pub every: SharedString,
    pub only_new: bool,
    pub status: Option<String>,
    pub busy: bool,
    /// A Wallhaven search or collection («Seguir esta búsqueda…»): its job instead of a link.
    pub wh: Option<Value>,
}

/// `#preset-dialog`'s form: the preset as it came (`psCurrent`) and each field.
pub struct PresetForm {
    pub current: Value,
    pub name: Entity<InputState>,
    pub desc: Entity<InputState>,
    pub folder: Entity<InputState>,
    pub template_custom: Entity<InputState>,
    pub sb_custom: Entity<InputState>,
    pub smin: Entity<InputState>,
    pub smax: Entity<InputState>,
    pub pdelay: Entity<InputState>,
    pub rate: Entity<InputState>,
    pub items: Entity<InputState>,
    pub cprofile: Entity<InputState>,
    pub cfile: Entity<InputState>,
    pub mode: SharedString,
    pub format: SharedString,
    pub quality: SharedString,
    pub height: SharedString,
    pub template: SharedString,
    pub sb: SharedString,
    pub cmode: SharedString,
    pub csource: SharedString,
    pub cbrowser: SharedString,
    pub archive: bool,
    pub thumb: bool,
    pub meta: bool,
    pub cookies_open: bool,
    pub scanning: bool,
}

fn st(v: &Value, k: &str) -> String {
    match v.get(k) {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Number(n)) => n.to_string(),
        Some(Value::Bool(b)) => b.to_string(),
        _ => String::new(),
    }
}

/// [1,2,3,7,9,10] → "1:3,7,9:10" (yt-dlp's `--playlist-items`, the web's `itemSpec`).
pub fn item_spec(indexes: &[i64]) -> String {
    let mut out = Vec::new();
    let mut i = 0;
    while i < indexes.len() {
        let mut j = i;
        while j + 1 < indexes.len() && indexes[j + 1] == indexes[j] + 1 {
            j += 1;
        }
        out.push(if j > i { format!("{}:{}", indexes[i], indexes[j]) } else { indexes[i].to_string() });
        i = j + 1;
    }
    out.join(",")
}

/// `fmtDur`: «3:21», «1:02:10».
pub fn dur(secs: f64) -> String {
    if !(secs > 0.0) {
        return String::new();
    }
    let s = secs.round() as u64;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s % 3600 / 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

/// `labelFor`: the link without its scheme and `www.`, 60 characters.
pub fn label_for(u: &str) -> String {
    let s = u.strip_prefix("https://").or_else(|| u.strip_prefix("http://")).unwrap_or(u);
    let s = s.strip_prefix("www.").unwrap_or(s);
    s.chars().take(60).collect()
}

/// The links used lately (`bakin.recent`, newest first, six at most) with one more in front.
pub fn remembered(raw: Option<&str>, kind: &str, value: &str) -> String {
    let mut list: Vec<Value> = raw.and_then(|r| serde_json::from_str::<Vec<Value>>(r).ok()).unwrap_or_default();
    list.retain(|r| !(r.get("kind").and_then(Value::as_str) == Some(kind) && r.get("value").and_then(Value::as_str) == Some(value)));
    list.insert(0, json!({"kind": kind, "value": value}));
    list.truncate(6);
    Value::Array(list).to_string()
}

/// `recents()`: the links of the web or Wallhaven remembered.
pub fn recents(raw: Option<&str>) -> Vec<String> {
    raw.and_then(|r| serde_json::from_str::<Vec<Value>>(r).ok())
        .unwrap_or_default()
        .into_iter()
        .filter(|r| matches!(r.get("kind").and_then(Value::as_str), Some("web" | "wallhaven")))
        .filter_map(|r| r.get("value").and_then(Value::as_str).map(str::to_string))
        .collect()
}

/// The toast a queued job gets (`startJob`): «Bajando…», or how many are ahead.
pub fn queued_text(waiting: u64) -> String {
    match waiting {
        0 => t("Bajando…").to_string(),
        1 => t("En cola: empieza cuando termine la actual.").to_string(),
        n => bakin_core::i18n::tr_vars("En cola: {n} por delante.", &[("n", &n.to_string())]),
    }
}

/// A lane's toast so far after one more job ended (QA C53): `(when the last one ended, new,
/// already there)`. Jobs ending under a minute apart add up in one toast; after a longer gap it
/// starts over.
pub fn lane_add(prev: Option<(std::time::Instant, u64, u64)>, now: std::time::Instant, count: u64, skipped: u64) -> (std::time::Instant, u64, u64) {
    let (_, c, s) = prev.filter(|p| now.duration_since(p.0) <= std::time::Duration::from_secs(60)).unwrap_or((now, 0, 0));
    (now, c + count, s + skipped)
}

/// What a job that ended says (the web's `finished` branch and `doneToast`): `(text, key,
/// action, seconds)`. `lane` is `(count, skipped)` so far in this lane's toast (one that grows
/// while jobs keep ending under a minute apart).
pub fn finished_text(f: &super::dl_data::Finished, lane: (u64, u64)) -> (String, Option<String>, Option<(&'static str, super::music::ToastAction)>, u64) {
    use super::music::ToastAction;
    let tn = |one: &str, many: &str, n: u64| bakin_core::i18n::tn(one, many, n as i64, &[]);
    let outcome = f.outcome.as_str();
    match outcome {
        "ok" if !f.lane.is_empty() => {
            let (count, skipped) = lane;
            let mut text = if count == 0 && skipped > 0 {
                t("Listo: nada nuevo").to_string()
            } else if f.lane == "wallhaven" {
                tn("Listo: {n} fondo nuevo", "Listo: {n} fondos nuevos", count)
            } else {
                tn("Listo: {n} descarga lista", "Listo: {n} descargas listas", count)
            };
            if skipped > 0 {
                text += &tn(" · {n} ya estaba", " · {n} ya estaban", skipped);
            }
            if count == 0 && skipped == 0 {
                text = t(&f.message).to_string();
            }
            let action = if f.lane == "wallhaven" && count > 0 {
                Some(("Ver", ToastAction::ShowPhotos))
            } else if f.dir {
                Some(("Abrir carpeta", ToastAction::OpenDownloadsFolder))
            } else {
                None
            };
            (text, Some(format!("done-{}", f.lane)), action, 7)
        }
        "ok" => (t(&f.message).to_string(), None, f.dir.then_some(("Abrir carpeta", ToastAction::OpenDownloadsFolder)), 7),
        "cancelled" => (t(&f.message).to_string(), None, None, 5),
        _ => {
            // the reason (it stays in «Con problemas»), not just «Ocurrió un error»
            // «Listo: 0 descargados, 1 con error. «X» no se pudo bajar: {reason}»: what failed and
            // why, in the interface's language (the engine's tally before it says nothing new)
            let first = f.message.lines().next().unwrap_or("");
            let why = match first.split_once(" no se pudo bajar: ") {
                Some((head, reason)) => {
                    let who = head.rsplit_once(". ").map(|(_, w)| w).unwrap_or(head);
                    bakin_core::i18n::tr_vars("{who} no se pudo bajar: {why}", &[("who", &who), ("why", &bakin_core::mediadl::errors::localized(reason))])
                }
                None => bakin_core::mediadl::errors::localized(first),
            };
            let text = if outcome == "stopped" {
                t("El sitio pidió parar").to_string()
            } else if why.is_empty() {
                t("Ocurrió un error").to_string()
            } else if why.chars().count() > 220 {
                format!("Error: {}…", why.chars().take(220).collect::<String>())
            } else {
                format!("Error: {why}")
            };
            (text, None, Some(("Ver", ToastAction::ShowDownloads)), 9)
        }
    }
}

/// `syncMediaDialog`'s line: where it's saved, with which cookies, SponsorBlock, the archive.
pub fn media_summary(p: &Value, root: &str) -> String {
    let folder = st(p, "folder");
    let absolute = folder.len() > 2 && folder.as_bytes()[1] == b':' || folder.starts_with("\\\\");
    let r#where = if absolute { folder } else { format!("{root}\\{folder}") };
    let from = match st(p, "cookies_source").as_str() {
        "file" => "cookies.txt".to_string(),
        "vault" => t("Bakin (cifradas)").to_string(),
        _ => st(p, "cookies_browser"),
    };
    let cookies = match st(p, "cookies_mode").as_str() {
        "auto" => bakin_core::i18n::tr_vars("cookies de {from} solo si el sitio las pide", &[("from", &from)]),
        "always" => bakin_core::i18n::tr_vars("con cookies de {from}", &[("from", &from)]),
        _ => t("sin cookies").to_string(),
    };
    let mut s = bakin_core::i18n::tr_vars("Se guarda en {where} · {cookies}", &[("where", &r#where), ("cookies", &cookies)]);
    let sb = st(p, "sponsorblock");
    if !sb.is_empty() {
        s.push_str(&format!(" · SponsorBlock: {sb}"));
    }
    if p.get("archive").and_then(Value::as_bool) == Some(true) {
        s.push_str(&t(" · lo ya bajado se saltea"));
    }
    s.push('.');
    s
}

/// A `.gm-field`: its `.gm-label` (and the muted note after it) over the control.
fn gm_field(label: &str, note: Option<&str>, control: impl IntoElement) -> AnyElement {
    // `.preset-grid .gm-label > span`: the note inline, 4 px after the label, 12 px, muted (B13 final, C803)
    let l = div()
        .flex()
        .flex_wrap()
        .items_baseline()
        .gap(px(tokens::SP_4))
        .child(FieldLabel::new(t(label)))
        .children(note.map(|n| div().text_size(px(tokens::FS_12)).text_color(color(tokens::GM_INK_MUTED)).child(t(n).to_string())));
    div().flex().flex_col().gap(px(tokens::SP_4)).min_w(px(0.)).child(l).child(control).into_any_element()
}

/// `.dialog-actions`: right-aligned, 8 px apart, 4 px over them.
fn actions(children: Vec<AnyElement>) -> AnyElement {
    div().flex().flex_wrap().items_center().justify_end().gap(px(tokens::SP_8)).mt(px(tokens::SP_4)).children(children).into_any_element()
}

/// A dialog's body that scrolls when the window is too low for it (the web's panel never grows
/// past the window).
fn scrolling(id: &'static str, window: &Window, body: impl IntoElement) -> AnyElement {
    let vp = window.viewport_size();
    let top = (f32::from(vp.height) * 0.08).clamp(tokens::SP_16, 72.0);
    let max = (f32::from(vp.height) - 2.0 * top - 84.0).max(200.0);
    ScrollArea::new(id).max_h(px(max)).child(div().pr(px(tokens::SP_4)).child(body)).into_any_element()
}

impl MainWindow {
    fn input(&self, value: &str, placeholder: &str, window: &mut Window, cx: &mut Context<Self>) -> Entity<InputState> {
        let (v, ph) = (value.to_string(), t(placeholder));
        cx.new(|cx| {
            let mut s = InputState::new(window, cx).placeholder(ph);
            s.set_value(v, window, cx);
            s
        })
    }

    fn preset_by_id(&self, id: &str) -> Option<Value> {
        self.hub.as_ref()?.media.get("presets").and_then(Value::as_array)?.iter().find(|p| p.get("id").and_then(Value::as_str) == Some(id)).cloned()
    }

    /// A select of the presets (`fillPresetSelect`: «{name} · {format}»).
    fn preset_select(&self, id: &str, tab: isize, value: &SharedString) -> Select {
        let mut sel = Select::new(id.to_string(), tab, t("Preset")).value(value.clone());
        if let Some(h) = self.hub.as_ref() {
            for p in h.media.get("presets").and_then(Value::as_array).into_iter().flatten() {
                let line = format_label(p);
                let name = st(p, "name");
                sel = sel.option(st(p, "id"), if line.is_empty() { name } else { format!("{name} · {line}") });
            }
        }
        sel
    }

    // ------------------------------------------------------------------ the toast of a queued job

    /// A job that ended since the last look: the web's toast for it (`finished`: «Listo: {n}
    /// descarga lista» with «Abrir carpeta», adding up per lane; «Error: …» with «Ver»).
    pub fn job_finished_toast(&mut self, cx: &mut Context<Self>) {
        let Some(f) = self.dl.snapshot().finished else { return };
        if f.seq <= self.dlx.finished_seen {
            return;
        }
        self.dlx.finished_seen = f.seq;
        let now = std::time::Instant::now();
        let lane = if f.outcome == "ok" && !f.lane.is_empty() {
            let e = lane_add(self.dlx.done_lanes.get(&f.lane).copied(), now, f.count, f.skipped);
            self.dlx.done_lanes.insert(f.lane.clone(), e);
            (e.1, e.2)
        } else {
            (0, 0)
        };
        let (text, key, action, secs) = finished_text(&f, lane);
        self.toast_keyed(text, key.as_deref(), action, Some(std::time::Duration::from_secs(secs)), cx);
    }

    /// `startJob`'s toast: «Bajando…» / «En cola…» with «Ver» (Descargas), or what went wrong; a
    /// missing tool opens Herramientas. True when it's in.
    pub fn job_toast(&mut self, r: &Result<Value, String>, cx: &mut Context<Self>) -> bool {
        match r {
            Ok(v) if v.get("ok").and_then(Value::as_bool) == Some(true) => {
                let text = queued_text(v.get("waiting").and_then(Value::as_u64).unwrap_or(0));
                let label = t("Ver").to_string();
                let (id, generation) = self.mus.toasts.show(text, Some("job-start"), Some(&label), None);
                self.mus.toast_actions.insert(id, super::music::ToastAction::ShowDownloads);
                let wait = self.mus.toasts.items().iter().find(|x| x.id == id).map(|x| x.duration).unwrap_or(std::time::Duration::from_secs(5));
                cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(wait).await;
                    let _ = this.update(cx, |m, cx| {
                        m.mus.toasts.expire(id, generation);
                        if !m.mus.toasts.items().iter().any(|x| x.id == id) {
                            m.mus.toast_actions.remove(&id);
                        }
                        cx.notify();
                    });
                })
                .detach();
                self.did("toast de descarga en cola".to_string());
                cx.notify();
                true
            }
            Ok(v) => {
                let e = v.get("error").and_then(Value::as_str).unwrap_or("No se pudo.").to_string();
                self.show_toast(t(&e).to_string(), cx);
                if v.get("field").and_then(Value::as_str) == Some("tools") {
                    self.open_tools(cx);
                }
                false
            }
            Err(e) => {
                self.show_toast(e.clone(), cx);
                false
            }
        }
    }

    /// Herramientas on its own (a download that needs a tool): over what's open.
    pub fn open_tools(&mut self, cx: &mut Context<Self>) {
        if self.hub.is_none() {
            self.open_pending(super::Pending::Hub { section: "link".into(), text: None }, cx);
        }
        self.hub_panel(Some("tools"), cx);
    }

    /// One link to the queue (the link box's «Descargar …», a recent link, the dialog): remembered,
    /// queued with `options`, the toast; the dialog closes when it's in.
    pub fn queue_link(&mut self, url: String, options: Value, cx: &mut Context<Self>) {
        self.remember_link(&url);
        self.dl_do("start", json!({"mode": "download", "url": url, "options": options}), |m, r, cx| {
            if m.job_toast(&r, cx) {
                m.hub_close(cx);
            }
        }, cx);
    }

    /// `remember`: the link goes first in `bakin.recent`.
    pub fn remember_link(&mut self, url: &str) {
        let kind = if super::dl_view::is_wallhaven(url) { "wallhaven" } else { "web" };
        let raw = self.prefs.get(RECENT);
        self.prefs.set(RECENT, &remembered(raw.as_deref(), kind, url));
    }

    pub fn recent_links(&self) -> Vec<String> {
        recents(self.prefs.get(RECENT).as_deref())
    }

    // ------------------------------------------------------------------ «Listas · hoy»

    /// A file of «Listas · hoy»: `play` (a song: from the library), `view` (its program), `open`
    /// (Explorer with it selected).
    pub fn dl_done_action(&mut self, key: u64, what: &str, cx: &mut Context<Self>) {
        let Some(d) = self.dl.snapshot().done.into_iter().find(|d| d.key == key) else { return };
        match what {
            "play" => {
                let norm = |p: &str| p.replace('/', "\\").to_lowercase();
                let want = norm(&d.path);
                let all = self.library.music_list(&super::music_data::MusicQuery::of("songs"));
                match all.into_iter().find(|tk| norm(&tk.path) == want) {
                    Some(tk) => {
                        self.did(format!("reproduce lo bajado: {}", tk.title));
                        self.playback.post(json!({"cmd": "load", "tracks": [tk.to_player()], "start": 0, "play": true, "source": t("Descargas").to_string()}));
                    }
                    None => self.show_toast(t("Todavía no está en la biblioteca: prueba en un momento."), cx),
                }
            }
            "view" => {
                self.did(format!("abre lo bajado: {}", d.title));
                self.dl_do("dl_open", json!({"path": d.path}), |m, r, cx| m.dl_toast(&r, None, cx), cx);
            }
            _ => {
                self.did(format!("muestra lo bajado: {}", d.title));
                self.dl_do("dl_open", json!({"path": d.path, "reveal": true}), |m, r, cx| m.dl_toast(&r, None, cx), cx);
            }
        }
        cx.notify();
    }

    // ------------------------------------------------------------------ Convertir

    /// × on a file of Convertir: off the list.
    pub fn cv_remove(&mut self, src: String, cx: &mut Context<Self>) {
        self.did("quita un archivo de Convertir".to_string());
        self.dl_do("convert_remove", json!({"src": src}), |_, _, cx| cx.notify(), cx);
    }

    /// «Abrir» / «Mostrar» a converted file.
    pub fn cv_open(&mut self, out: String, reveal: bool, cx: &mut Context<Self>) {
        self.did(format!("{} lo convertido", if reveal { "muestra" } else { "abre" }));
        self.dl_do("convert_open", json!({"path": out, "reveal": reveal}), |m, r, cx| m.dl_toast(&r, None, cx), cx);
    }

    // ------------------------------------------------------------------ #media-dialog

    /// «Elegir formato y preset…»: the hub gives way to `#media-dialog` with these links
    /// (`openMediaDialog`); one link is analysed at once (nothing is downloaded).
    pub fn media_open(&mut self, urls: Vec<String>, window: &mut Window, cx: &mut Context<Self>) {
        if urls.is_empty() {
            return;
        }
        for u in &urls {
            self.remember_link(u);
        }
        let from = self.input("", "Desde (ej. 1:02:10)", window, cx);
        let to = self.input("", "Hasta (vacío = hasta el final)", window, cx);
        let Some(h) = self.hub.as_mut() else { return };
        let def = h.media.get("default_preset").and_then(Value::as_str).unwrap_or("").to_string();
        h.md = Some(MediaDialog {
            urls: urls.clone(),
            analyzing: urls.len() == 1,
            info: None,
            failed: None,
            preset: def.clone().into(),
            picked: false,
            site_note: None,
            mode: "audio".into(),
            format: "mp3".into(),
            quality: "0".into(),
            height: "0".into(),
            on: BTreeSet::new(),
            clip: false,
            from,
            to,
            chapters: false,
            subs: false,
            whole: false,
            all_items: false,
        });
        self.md_apply_preset(&def);
        self.did(format!("elige formato ({} enlaces)", urls.len()));
        self.hub_panel(Some("media"), cx);
        if let Some(h) = self.hub.as_mut() {
            h.focus = true;
        }
        if urls.len() == 1 {
            let url = urls[0].clone();
            self.dl_do("media_analyze", json!({"url": url, "preset_id": def}), move |m, r, cx| m.md_analyzed(&url, r, cx), cx);
        }
    }

    /// `applyPresetToDialog`.
    fn md_apply_preset(&mut self, id: &str) {
        let Some(p) = self.preset_by_id(id) else { return };
        let Some(md) = self.hub.as_mut().and_then(|h| h.md.as_mut()) else { return };
        md.preset = id.to_string().into();
        md.mode = if st(&p, "mode") == "video" { "video".into() } else { "audio".into() };
        let f = st(&p, "audio_format");
        md.format = if f.is_empty() { "mp3".into() } else { f.into() };
        let q = st(&p, "audio_quality");
        md.quality = if q.is_empty() { "0".into() } else { q.into() };
        let hh = st(&p, "video_max_height");
        md.height = if hh.is_empty() { "0".into() } else { hh.into() };
    }

    /// `media_analyze`'s answer for `url` (public for layer 1: an answer that arrives late).
    #[doc(hidden)]
    pub fn md_analyzed(&mut self, url: &str, r: Result<Value, String>, cx: &mut Context<Self>) {
        let Some(md) = self.hub.as_mut().and_then(|h| h.md.as_mut()) else { return };
        if md.urls.first().map(String::as_str) != Some(url) {
            return; // the dialog moved on
        }
        md.analyzing = false;
        let v = match r {
            Ok(v) if v.get("ok").and_then(Value::as_bool) == Some(true) => v,
            Ok(v) => {
                md.failed = Some(v.get("error").and_then(Value::as_str).unwrap_or("").to_string());
                return cx.notify();
            }
            Err(e) => {
                md.failed = Some(e);
                return cx.notify();
            }
        };
        if v.get("type").and_then(Value::as_str) == Some("playlist") {
            md.on = v.get("entries").and_then(Value::as_array).into_iter().flatten().filter_map(|e| e.get("index").and_then(Value::as_i64)).collect();
        }
        // `showDetected`: the preset for what was detected (or the site's), unless one was picked
        let suggested = v.get("suggested").and_then(|s| s.get("preset")).and_then(Value::as_str).map(str::to_string);
        let picked = md.picked;
        let mut thumbs: Vec<String> = v.get("thumbnail").and_then(Value::as_str).map(|s| vec![s.to_string()]).unwrap_or_default();
        thumbs.extend(v.get("entries").and_then(Value::as_array).into_iter().flatten().take(60).filter_map(|e| e.get("thumb").and_then(Value::as_str).map(str::to_string)));
        md.info = Some(v);
        if let Some(p) = suggested.filter(|p| !picked && self.preset_by_id(p).is_some()) {
            self.md_apply_preset(&p);
        }
        self.hub_thumbs(thumbs, cx);
        cx.notify();
    }

    /// «¿Solo este tema o toda la playlist?» (C951): the link is analysed again for that choice.
    pub fn md_set_whole(&mut self, whole: bool, cx: &mut Context<Self>) {
        let Some(md) = self.hub.as_mut().and_then(|h| h.md.as_mut()) else { return };
        if md.whole == whole || md.urls.len() != 1 {
            return;
        }
        md.whole = whole;
        md.analyzing = true;
        md.info = None;
        md.failed = None;
        md.on.clear();
        let (url, preset) = (md.urls[0].clone(), md.preset.to_string());
        self.dl_do("media_analyze", json!({"url": url, "preset_id": preset, "whole_list": whole}), move |m, r, cx| m.md_analyzed(&url, r, cx), cx);
        cx.notify();
    }

    /// The preset changed by hand: the dialog takes it, and for an analysed link its site starts
    /// with it from now on (`rememberSitePreset`).
    fn md_pick_preset(&mut self, id: SharedString, cx: &mut Context<Self>) {
        self.md_apply_preset(&id);
        let Some(md) = self.hub.as_mut().and_then(|h| h.md.as_mut()) else { return };
        md.picked = true;
        let url = md.info.as_ref().and_then(|i| i.get("url").and_then(Value::as_str).map(str::to_string)).or_else(|| (md.urls.len() == 1).then(|| md.urls[0].clone()));
        let (Some(url), true) = (url, md.info.is_some()) else { return cx.notify() };
        let name = self.preset_by_id(&id).map(|p| st(&p, "name")).unwrap_or_else(|| id.to_string());
        let pid = id.to_string();
        self.dl_do("media_set_site_pref", json!({"url": url, "preset_id": pid}), move |m, r, cx| {
            let Ok(v) = r else { return };
            if v.get("ok").and_then(Value::as_bool) != Some(true) {
                return;
            }
            let site = v.get("site").and_then(Value::as_str).unwrap_or("").to_string();
            if let Some(h) = m.hub.as_mut() {
                if !h.media.get("site_prefs").is_some_and(Value::is_object) {
                    h.media["site_prefs"] = json!({});
                }
                h.media["site_prefs"][site.as_str()] = json!(pid);
                if let Some(md) = h.md.as_mut() {
                    md.site_note = Some(bakin_core::i18n::tr_vars("Listo: los enlaces de {site} van a empezar con «{x}».", &[("site", &site), ("x", &name)]));
                }
            }
            cx.notify();
        }, cx);
        cx.notify();
    }

    /// «Descargar» (`submitMediaDialog`): the preset and the choices for this time only.
    fn md_submit(&mut self, cx: &mut Context<Self>) {
        let Some(md) = self.hub.as_ref().and_then(|h| h.md.as_ref()) else { return };
        let mut o = Map::new();
        if md.mode.as_ref() == "video" {
            o.insert("mode".into(), json!("video"));
            o.insert("video_max_height".into(), json!(md.height.parse::<i64>().unwrap_or(0)));
        } else {
            o.insert("mode".into(), json!("audio"));
            o.insert("audio_format".into(), json!(md.format.to_string()));
            o.insert("audio_quality".into(), json!(md.quality.to_string()));
        }
        let kind = md.info.as_ref().and_then(|i| i.get("type")).and_then(Value::as_str).unwrap_or("");
        if kind == "playlist" {
            let all = md.info.as_ref().and_then(|i| i.get("entries")).and_then(Value::as_array).map(Vec::len).unwrap_or(0);
            let on: Vec<i64> = md.on.iter().copied().collect();
            if on.len() < all {
                o.insert("playlist_items".into(), json!(item_spec(&on)));
            }
        } else if kind == "video" {
            if md.clip {
                let (from, to) = (md.from.read(cx).value().trim().to_string(), md.to.read(cx).value().trim().to_string());
                if from.is_empty() && to.is_empty() {
                    self.show_toast(t("Indica desde y/o hasta dónde."), cx);
                    return;
                }
                o.insert("section".into(), json!(format!("{}-{to}", if from.is_empty() { "0" } else { &from })));
            }
            if md.chapters {
                o.insert("split_chapters".into(), json!(true));
            }
            if md.subs && md.mode.as_ref() == "video" {
                o.insert("subtitles".into(), json!("es.*,en.*"));
            }
        }
        let options = json!({"preset": md.preset.to_string(), "override": Value::Object(o), "whole_list": md.whole, "all_items": md.all_items});
        let urls = md.urls.clone();
        self.did(format!("descarga con formato elegido ({} enlaces)", urls.len()));
        if urls.len() == 1 {
            self.queue_link(urls[0].clone(), options, cx);
            return;
        }
        // `startMany`: one toast for all
        let (mut ok, mut skipped) = (0, 0);
        for u in &urls {
            match self.dl.call("start", json!({"mode": "download", "url": u, "options": options})) {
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
    }

    pub(super) fn render_media_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let h = self.hub.as_ref().unwrap();
        let Some(md) = h.md.as_ref() else { return div().into_any_element() };
        let root = h.media.get("root").and_then(Value::as_str).unwrap_or("").to_string();
        let thumbs = h.thumbs.clone();
        let (urls_all, analyzing, failed, info_opt, site_note, md_preset) = (md.urls.clone(), md.analyzing, md.failed.clone(), md.info.clone(), md.site_note.clone(), md.preset.clone());
        let preset = self.preset_by_id(&md_preset).unwrap_or(Value::Null);
        let mut col = div().flex().flex_col().gap(px(tokens::SP_16)).min_w(px(0.)).text_color(color(tokens::GM_INK));
        // `.media-urls`: the links, mono, at most 8 and «… y n más»
        let mut urls = div()
            .id("md-urls")
            .flex()
            .flex_col()
            .gap(px(tokens::SP_4))
            .px(px(tokens::SP_12))
            .py(px(tokens::SP_8))
            .rounded(px(tokens::R_16))
            .bg(color(tokens::C_FILL_2))
            .font(crate::components::mono_font())
            .text_size(px(tokens::FS_13))
            .text_color(color(tokens::GM_INK));
        for u in urls_all.iter().take(8) {
            urls = urls.child(div().min_w(px(0.)).child(u.clone()));
        }
        if urls_all.len() > 8 {
            urls = urls.child(div().child(bakin_core::i18n::tr_vars("… y {x} más", &[("x", &(urls_all.len() - 8).to_string())])));
        }
        col = col.child(urls.child(registry::overlay(Meta::new("md-urls", Role::Region).label(urls_all.join(" ")))));
        if analyzing {
            col = col.child(hint("md-analyzing", t("Analizando el enlace… (no se descarga nada)")));
        }
        // `.md-info`: the thumbnail (128 px, 16:9), the title and what it is
        if let Some(e) = &failed {
            col = col.child(
                div()
                    .id("md-info")
                    .flex()
                    .flex_col()
                    .gap(px(tokens::SP_4))
                    .child(Label::new("md-title", t("No se pudo analizar")).size(tokens::FS_16).weight(gpui::FontWeight::SEMIBOLD))
                    .child(Label::new("md-meta", bakin_core::i18n::tr_vars("{error} Igual puedes descargarlo.", &[("error", &t(e))])).muted().size(tokens::FS_13)),
            );
        }
        let info = info_opt.clone().unwrap_or(Value::Null);
        let kind = st(&info, "type");
        if info_opt.is_some() {
            let entries = info.get("entries").and_then(Value::as_array).cloned().unwrap_or_default();
            let meta = if kind == "playlist" {
                let have = entries.iter().filter(|e| e.get("have").and_then(Value::as_bool) == Some(true)).count();
                let count = info.get("count").and_then(Value::as_i64).unwrap_or(entries.len() as i64).to_string();
                let up = st(&info, "uploader");
                let mut s = if up.is_empty() {
                    bakin_core::i18n::tr_vars("Playlist · {count} temas", &[("count", &count)])
                } else {
                    bakin_core::i18n::tr_vars("Playlist de {uploader} · {count} temas", &[("uploader", &up), ("count", &count)])
                };
                if have > 0 {
                    s.push_str(&bakin_core::i18n::tr_vars(" · {have} ya los tienes", &[("have", &have.to_string())]));
                }
                s
            } else {
                let h = info.get("max_height").and_then(Value::as_i64).filter(|h| *h > 0).map(|h| bakin_core::i18n::tr_vars("hasta {h}p", &[("h", &h.to_string())])).unwrap_or_default();
                let age = if info.get("age_limit").and_then(Value::as_i64).unwrap_or(0) >= 18 { t("+18 (usa cookies)").to_string() } else { String::new() };
                let live = if info.get("is_live").and_then(Value::as_bool) == Some(true) { t("en vivo").to_string() } else { String::new() };
                [st(&info, "uploader"), dur(info.get("duration").and_then(Value::as_f64).unwrap_or(0.0)), h, st(&info, "audio"), age, live].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · ")
            };
            let pic = (kind != "playlist").then(|| info.get("thumbnail").and_then(Value::as_str).and_then(|u| thumbs.get(u)).cloned()).flatten();
            let mut row = div().id("md-info").flex().items_center().gap(px(tokens::SP_12)).min_w(px(0.));
            if let Some(k) = pic {
                row = row.child(div().flex_none().w(px(128.)).h(px(72.)).rounded(px(tokens::R_12)).overflow_hidden().bg(color(tokens::C_FILL_2)).child(crate::images::thumb(&k, 128.0, 72.0, window, cx)));
            }
            row = row.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(tokens::SP_4))
                    .flex_1()
                    .min_w(px(0.))
                    .child(Label::new("md-title", st(&info, "title")).size(tokens::FS_16).weight(gpui::FontWeight::SEMIBOLD))
                    .child(Label::new("md-meta", meta).muted().size(tokens::FS_13)),
            );
            col = col.child(row);
            // the link's list (C950–C952): a radio is only its song; a video in a playlist asks
            // which, the song by default; a list bigger than the cap asks for all of it
            match st(&info, "list_kind").as_str() {
                "radio" => col = col.child(hint("md-radio", t("Es una radio o mix de YouTube, que no termina: se baja solo este tema."))),
                "mixed" => {
                    let me = cx.entity();
                    let cur: SharedString = if self.hub.as_ref().and_then(|h| h.md.as_ref()).is_some_and(|md| md.whole) { "all".into() } else { "song".into() };
                    col = col.child(chip_group(
                        "md-whole",
                        158,
                        t("¿Solo este tema o toda la playlist?"),
                        [("song", t("Solo este tema")), ("all", t("Toda la playlist"))].into_iter().map(|(v, n)| (SharedString::from(v), n)),
                        &cur,
                        false,
                        window,
                        cx,
                        move |v: &SharedString, _: &mut Window, cx: &mut gpui::App| {
                            let whole = v.as_ref() == "all";
                            me.update(cx, |m, cx| m.md_set_whole(whole, cx))
                        },
                    ));
                }
                _ => {}
            }
            let cap = info.get("cap").and_then(Value::as_u64).unwrap_or(bakin_core::mediadl::PLAYLIST_CAP as u64) as usize;
            if kind == "playlist" && entries.len() > cap {
                let all = self.hub.as_ref().and_then(|h| h.md.as_ref()).is_some_and(|md| md.all_items);
                let me = cx.entity();
                col = col
                    .child(hint("md-cap", bakin_core::i18n::tr_vars("Es una lista de {n}: sin elegir, se bajan las primeras {cap}.", &[("n", &entries.len().to_string()), ("cap", &cap.to_string())])))
                    .child(div().flex().child(Chip::new("md-all-items", 159, bakin_core::i18n::tr_vars("Bajar las {n}", &[("n", &entries.len().to_string())])).plain(!all).selected(all).on_click(move |_, _, cx| {
                        me.update(cx, |m, cx| {
                            if let Some(md) = m.hub.as_mut().and_then(|h| h.md.as_mut()) {
                                md.all_items = !md.all_items;
                            }
                            cx.notify()
                        })
                    })));
            }
            // `.md-detected`: «Música» / «Video» / «Lista» and why, or the site's preset remembered
            let d = info.get("detected").cloned().unwrap_or(Value::Null);
            let s = info.get("suggested").cloned().unwrap_or(Value::Null);
            let dk = st(&d, "kind");
            if !dk.is_empty() && !(dk == "unknown" && st(&s, "preset").is_empty()) {
                let sp = self.preset_by_id(&st(&s, "preset"));
                let why = match &site_note {
                    Some(n) => n.clone(),
                    None => {
                        let w = if st(&s, "why").is_empty() { st(&d, "why") } else { st(&s, "why") };
                        [t(&w).to_string(), sp.as_ref().map(|p| bakin_core::i18n::tr_vars("se baja con «{name}»", &[("name", &st(p, "name"))])).unwrap_or_default()].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join(" · ")
                    }
                };
                let (badge, tone) = match dk.as_str() {
                    "audio" => (t("Música"), Tone::Success),
                    "video" => ("Video".into(), Tone::Info),
                    _ => (t("Lista"), Tone::Info),
                };
                col = col.child(
                    div()
                        .id("md-detected")
                        .flex()
                        .items_center()
                        .gap(px(tokens::SP_8))
                        .text_size(px(tokens::FS_13))
                        .text_color(color(tokens::GM_INK_MUTED))
                        .child(div().flex_none().child(Badge::new("md-detected-kind", badge).tone(tone)))
                        .child(Label::new("md-detected-why", why).muted().size(tokens::FS_13)),
                );
            }
            if kind == "playlist" {
                col = col.child(self.md_playlist(&entries, &thumbs, window, cx));
            } else {
                col = col.child(self.md_extras(&info, window, cx));
            }
        }
        // the preset (`.row`: the label at the left, the select at the right)
        let me = cx.entity();
        let sel = self.preset_select("md-preset", 160, &md_preset).on_change(move |v, _, cx| {
            let v = v.clone();
            me.update(cx, |m, cx| m.md_pick_preset(v, cx))
        });
        col = col.child(div().flex().items_center().justify_between().gap(px(tokens::SP_12)).child(FieldLabel::new(t("Preset"))).child(div().flex_none().max_w(px(360.)).child(sel)));
        let set = |f: fn(&mut MediaDialog, SharedString), cx: &mut Context<Self>| {
            let me = cx.entity();
            move |v: &SharedString, _: &mut Window, cx: &mut gpui::App| {
                let v = v.clone();
                me.update(cx, |m, cx| {
                    if let Some(md) = m.hub.as_mut().and_then(|h| h.md.as_mut()) {
                        f(md, v);
                        // chosen by hand: the analysis that ends later never undoes it (QA C760)
                        md.picked = true;
                    }
                    cx.notify();
                })
            }
        };
        let (on_mode, on_height, on_format, on_quality) = (set(|m, v| m.mode = v, cx), set(|m, v| m.height = v, cx), set(|m, v| m.format = v, cx), set(|m, v| m.quality = v, cx));
        let md = self.hub.as_ref().unwrap().md.as_ref().unwrap();
        let (mode, height, format, quality, none_on) = (md.mode.clone(), md.height.clone(), md.format.clone(), md.quality.clone(), md.on.is_empty());
        col = col.child(chip_group("md-mode", 161, t("Qué bajar"), [("audio", t("Solo audio")), ("video", "Video".into())].into_iter().map(|(v, n)| (SharedString::from(v), n)), &mode, false, window, cx, on_mode));
        if mode.as_ref() == "video" {
            col = col.child(
                div()
                    .id("md-video")
                    .flex()
                    .flex_col()
                    .gap(px(tokens::SP_6))
                    .child(h3("md-height-title", &t("Resolución máxima")))
                    .child(chip_group("md-height", 170, t("Resolución máxima"), MD_HEIGHTS.iter().map(|(v, n)| (SharedString::from(*v), t(n))), &height, true, window, cx, on_height)),
            );
        } else {
            let mut audio = div()
                .id("md-audio")
                .flex()
                .flex_col()
                .gap(px(tokens::SP_6))
                .child(h3("md-format-title", &t("Formato")))
                .child(chip_group("md-format", 170, t("Formato de audio"), MD_FORMATS.iter().map(|(v, n)| (SharedString::from(*v), t(n))), &format, true, window, cx, on_format));
            if !matches!(format.as_ref(), "flac" | "wav" | "best") {
                audio = audio
                    .child(div().h(px(tokens::SP_6)))
                    .child(h3("md-quality-title", &t("Calidad")))
                    .child(chip_group("md-quality", 180, t("Calidad de audio"), MD_QUALITIES.iter().map(|(v, n)| (SharedString::from(*v), t(n))), &quality, false, window, cx, on_quality));
            }
            col = col.child(audio);
        }
        if !preset.is_null() {
            col = col.child(hint("md-summary", media_summary(&preset, &root)));
        }
        let none = kind == "playlist" && none_on;
        let (me, me2) = (cx.entity(), cx.entity());
        col = col.child(actions(vec![
            Chip::new("md-cancel", 190, t("Cancelar")).plain(true).font(tokens::FS_16).on_click(move |_, _, cx| me.update(cx, |m, cx| m.hub_close(cx))).into_any_element(),
            Chip::new("md-go", 191, t("Descargar")).primary(true).font(tokens::FS_16).disabled(none).on_click(move |_, _, cx| me2.update(cx, |m, cx| m.md_submit(cx))).into_any_element(),
        ]));
        let title = if urls_all.len() > 1 {
            bakin_core::i18n::tr_vars("Descargar {urls} enlaces", &[("urls", &urls_all.len().to_string())])
        } else {
            t("Descargar música o video").to_string()
        };
        let cancel = cx.entity();
        Dialog::new("media-dialog", title)
            .width(576.0)
            .body(scrolling("md-scroll", window, col))
            .on_cancel(move |_, cx| cancel.update(cx, |m, cx| m.hub_close(cx)))
            .into_any_element()
    }

    /// `.md-pl`: how many are ticked, «Todos / Solo nuevos / Ninguno», and each song.
    fn md_playlist(&mut self, entries: &[Value], thumbs: &std::collections::HashMap<String, SharedString>, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let on = self.hub.as_ref().and_then(|h| h.md.as_ref()).map(|m| m.on.clone()).unwrap_or_default();
        let pick = |which: &'static str, cx: &mut Context<Self>| {
            let me = cx.entity();
            let all: Vec<(i64, bool)> = entries.iter().filter_map(|e| Some((e.get("index")?.as_i64()?, e.get("have").and_then(Value::as_bool) == Some(true)))).collect();
            move |_: &gpui::ClickEvent, _: &mut Window, cx: &mut gpui::App| {
                let all = all.clone();
                me.update(cx, |m, cx| {
                    if let Some(md) = m.hub.as_mut().and_then(|h| h.md.as_mut()) {
                        md.on = all.iter().filter(|(_, have)| match which {
                            "all" => true,
                            "new" => !have,
                            _ => false,
                        }).map(|(i, _)| *i).collect();
                    }
                    cx.notify();
                })
            }
        };
        let compact = |c: crate::components::Pressable| c.plain(true).font(tokens::FS_13).min_height(30.4).pad_x(tokens::SP_10);
        let head = div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(tokens::SP_12))
            .child(hint("md-pl-count", bakin_core::i18n::tr_vars("{on} de {all} seleccionados", &[("on", &on.len().to_string()), ("all", &entries.len().to_string())])))
            .child(
                div()
                    .flex()
                    .gap(px(tokens::SP_4))
                    .child(compact(Chip::new("md-pl-all", 150, t("Todos"))).on_click(pick("all", cx)))
                    .child(compact(Chip::new("md-pl-new", 151, t("Solo nuevos"))).on_click(pick("new", cx)))
                    .child(compact(Chip::new("md-pl-none", 152, t("Ninguno"))).on_click(pick("none", cx))),
            );
        let mut list = div().flex().flex_col();
        for e in entries {
            let Some(i) = e.get("index").and_then(Value::as_i64) else { continue };
            let have = e.get("have").and_then(Value::as_bool) == Some(true);
            let title = Some(st(e, "title")).filter(|s| !s.is_empty()).unwrap_or_else(|| st(e, "id"));
            let me = cx.entity();
            let toggle = move |cx: &mut gpui::App| {
                me.update(cx, |m, cx| {
                    if let Some(md) = m.hub.as_mut().and_then(|h| h.md.as_mut()) {
                        if !md.on.remove(&i) {
                            md.on.insert(i);
                        }
                    }
                    cx.notify();
                })
            };
            let t2 = toggle.clone();
            let pic = e.get("thumb").and_then(Value::as_str).and_then(|u| thumbs.get(u)).cloned();
            let small = format!("{}{}", if have { t("ya lo tienes · ").to_string() } else { String::new() }, dur(e.get("duration").and_then(Value::as_f64).unwrap_or(0.0)));
            let rid: SharedString = format!("md-pl-{i}").into();
            list = list.child(
                div()
                    .id(rid.clone())
                    .flex()
                    .items_center()
                    .gap(px(tokens::SP_8))
                    .px(px(tokens::SP_6))
                    .py(px(tokens::SP_4))
                    .rounded(px(tokens::R_8))
                    .text_size(px(tokens::FS_13))
                    .cursor_pointer()
                    .hover(|s| s.bg(color(tokens::C_FILL_2)))
                    .on_click(move |_, _, cx| toggle(cx))
                    .child(Check::new(format!("md-pl-{i}-check"), 153 + i as isize, title.clone(), if on.contains(&i) { CheckState::On } else { CheckState::Off }).on_change(move |_, _, cx| {
                        // the row toggles it too: only once
                        cx.stop_propagation();
                        t2(cx)
                    }))
                    .child(div().flex_none().w(px(41.6)).text_right().text_color(color(tokens::GM_INK_MUTED)).child(i.to_string()))
                    .child(div().flex_none().w(px(57.6)).h(px(32.4)).rounded(px(tokens::R_8)).overflow_hidden().bg(color(tokens::C_FILL_2)).children(pic.map(|k| crate::images::thumb(&k, 57.6, 32.4, window, cx))))
                    .child(div().flex_1().min_w(px(0.)).overflow_hidden().whitespace_nowrap().text_ellipsis().child(title.clone()))
                    .child(div().flex_none().whitespace_nowrap().text_color(color(tokens::GM_INK_MUTED)).child(small))
                    .child(registry::overlay(Meta::new(rid, Role::Region).label(title))),
            );
        }
        let list = ScrollArea::new("md-pl-list").max_h(px(240.)).p(px(tokens::SP_4)).rounded(px(tokens::R_16)).bg(color(tokens::C_FILL_1)).child(list);
        div().id("md-pl").flex().flex_col().gap(px(tokens::SP_6)).child(head).child(list).into_any_element()
    }

    /// `.md-extras`: «Solo un tramo» (from / to), «Un archivo por capítulo», «Subtítulos dentro del video».
    fn md_extras(&mut self, info: &Value, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let md = self.hub.as_ref().and_then(|h| h.md.as_ref()).unwrap();
        let flip = |f: fn(&mut MediaDialog, bool), cx: &mut Context<Self>| {
            let me = cx.entity();
            move |on: bool, _: &mut Window, cx: &mut gpui::App| {
                me.update(cx, |m, cx| {
                    if let Some(md) = m.hub.as_mut().and_then(|h| h.md.as_mut()) {
                        f(md, on);
                    }
                    cx.notify();
                })
            }
        };
        let mut col = div().id("md-extras").flex().flex_col().gap(px(tokens::SP_8));
        col = col.child(ToggleRow::new("md-clip", 140, t("Solo un tramo"), md.clip).hint(t("Por ejemplo de 1:02:10 a 1:15:00.")).on_toggle(flip(|m, on| m.clip = on, cx)));
        if md.clip {
            let (from, to) = (md.from.clone(), md.to.clone());
            col = col.child(div().id("md-clip-row").flex().gap(px(tokens::SP_6)).child(div().flex_1().min_w(px(0.)).child(field("md-from", 141, t("Desde"), &from, window, cx))).child(div().flex_1().min_w(px(0.)).child(field("md-to", 142, t("Hasta"), &to, window, cx))));
        }
        let chapters = info.get("chapters").and_then(Value::as_array).cloned().unwrap_or_default();
        if !chapters.is_empty() {
            let names: Vec<String> = chapters.iter().take(3).map(|c| st(c, "title")).collect();
            let n = bakin_core::i18n::tr_vars("{chapters} capítulos: {chapters2}{x}", &[("chapters", &chapters.len().to_string()), ("chapters2", &names.join(", ")), ("x", &(if chapters.len() > 3 { "…" } else { "" }).to_string())]);
            col = col.child(ToggleRow::new("md-chapters", 143, t("Un archivo por capítulo"), md.chapters).hint(n).on_toggle(flip(|m, on| m.chapters = on, cx)));
        }
        let subs: Vec<String> = info.get("subtitles").and_then(Value::as_array).into_iter().flatten().take(8).filter_map(|s| s.as_str().map(str::to_string)).collect();
        let auto = info.get("auto_subtitles").and_then(Value::as_bool) == Some(true);
        if !subs.is_empty() || auto {
            let langs = if subs.is_empty() { t("automáticos").to_string() } else { subs.join(", ") };
            col = col.child(
                ToggleRow::new("md-subs", 144, t("Subtítulos dentro del video"), md.subs)
                    .hint(bakin_core::i18n::tr_vars("Disponibles: {langs}. Se incrustan español e inglés si hay (solo en modo video).", &[("langs", &langs)]))
                    .on_toggle(flip(|m, on| m.subs = on, cx)),
            );
        }
        col.into_any_element()
    }

    // ------------------------------------------------------------------ #follow-dialog

    /// «Seguir…»: `#follow-dialog` for the link (`openFollow`).
    pub fn follow_open(&mut self, url: String, cx: &mut Context<Self>) {
        let Some(h) = self.hub.as_mut() else { return };
        let def = h.media.get("default_preset").and_then(Value::as_str).unwrap_or("").to_string();
        h.fw = Some(FollowDialog { url, preset: def.into(), every: "24".into(), only_new: true, status: None, busy: false, wh: None });
        self.did("abre Seguir".to_string());
        self.hub_panel(Some("follow"), cx);
        if let Some(h) = self.hub.as_mut() {
            h.focus = true;
        }
    }

    /// «Seguir» (`submitFollow`): reading what's there to mark it seen can take a moment.
    fn follow_submit(&mut self, cx: &mut Context<Self>) {
        let Some(fw) = self.hub.as_mut().and_then(|h| h.fw.as_mut()) else { return };
        fw.busy = true;
        // Wallhaven (`submitFollow`'s first branch): the search or collection, every few hours
        if let Some(job) = fw.wh.clone() {
            let every = fw.every.parse::<i64>().unwrap_or(24);
            cx.notify();
            self.dl_do("wallhaven_follow", json!({"job": job, "every_hours": every}), move |m, r, cx| {
                let res = match r {
                    Ok(v) if v.get("ok").and_then(Value::as_bool) == Some(true) => Ok(v),
                    Ok(v) => Err(t(v.get("error").and_then(Value::as_str).unwrap_or("No se pudo.")).to_string()),
                    Err(e) => Err(e),
                };
                match res {
                    Ok(v) => {
                        let label = v.pointer("/follow/job/label").and_then(Value::as_str).unwrap_or("Wallhaven").to_string();
                        m.hub_close(cx);
                        m.show_toast(bakin_core::i18n::tr_vars("Siguiendo «{label}»: lo nuevo va a Imágenes › Wallhaven › {label}.", &[("label", &label)]), cx);
                        m.follows_load(cx);
                    }
                    Err(e) => {
                        if let Some(fw) = m.hub.as_mut().and_then(|h| h.fw.as_mut()) {
                            fw.busy = false;
                            fw.status = Some(e);
                        }
                    }
                }
                cx.notify();
            }, cx);
            return;
        }
        if fw.only_new {
            fw.status = Some(t("Leyendo lo que ya publicó para marcarlo como visto…").to_string());
        }
        let params = json!({"url": fw.url, "preset_id": fw.preset.to_string(), "every_hours": fw.every.parse::<i64>().unwrap_or(24), "only_new": fw.only_new});
        let title = label_for(&fw.url);
        cx.notify();
        self.dl_do("follow_add", params, move |m, r, cx| {
            let res = match r {
                Ok(v) if v.get("ok").and_then(Value::as_bool) == Some(true) => Ok(v),
                Ok(v) => Err(t(v.get("error").and_then(Value::as_str).unwrap_or("No se pudo.")).to_string()),
                Err(e) => Err(e),
            };
            match res {
                Ok(v) => {
                    let seen = v.get("seen").and_then(Value::as_i64).unwrap_or(0);
                    let text = if seen > 0 {
                        bakin_core::i18n::tr_vars("Siguiendo {title} · {seen} publicaciones marcadas como vistas.", &[("title", &title), ("seen", &seen.to_string())])
                    } else {
                        bakin_core::i18n::tr_vars("Siguiendo {title}.", &[("title", &title)])
                    };
                    m.hub_close(cx);
                    let label = t("Ver").to_string();
                    let (id, generation) = m.mus.toasts.show(text, None, Some(&label), Some(std::time::Duration::from_secs(7)));
                    m.mus.toast_actions.insert(id, super::music::ToastAction::ShowDownloads);
                    cx.spawn(async move |this, cx| {
                        cx.background_executor().timer(std::time::Duration::from_secs(7)).await;
                        let _ = this.update(cx, |m, cx| {
                            m.mus.toasts.expire(id, generation);
                            m.mus.toast_actions.remove(&id);
                            cx.notify();
                        });
                    })
                    .detach();
                    m.follows_load(cx);
                }
                Err(e) => {
                    if let Some(fw) = m.hub.as_mut().and_then(|h| h.fw.as_mut()) {
                        fw.busy = false;
                        fw.status = Some(e);
                    }
                }
            }
            cx.notify();
        }, cx);
    }

    pub(super) fn render_follow_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let Some(fw) = self.hub.as_ref().and_then(|h| h.fw.as_ref()) else { return div().into_any_element() };
        let me = cx.entity();
        let sel = self.preset_select("fw-preset", 170, &fw.preset).on_change(move |v, _, cx| {
            let v = v.clone();
            me.update(cx, |m, cx| {
                if let Some(fw) = m.hub.as_mut().and_then(|h| h.fw.as_mut()) {
                    fw.preset = v;
                }
                cx.notify();
            })
        });
        let me = cx.entity();
        let every = chip_group("fw-every", 171, t("Cada cuánto"), FW_EVERY.iter().map(|(v, n)| (SharedString::from(*v), t(n))), &fw.every, false, window, cx, move |v, _, cx| {
            let v = v.clone();
            me.update(cx, |m, cx| {
                if let Some(fw) = m.hub.as_mut().and_then(|h| h.fw.as_mut()) {
                    fw.every = v;
                }
                cx.notify();
            })
        });
        let me = cx.entity();
        let only_new = ToggleRow::new("fw-new", 175, t("Solo lo nuevo de ahora en adelante"), fw.only_new).hint(t("Lo que ya publicó se marca como visto y no se baja (se lee la lista una vez).")).on_toggle(move |on, _, cx| {
            me.update(cx, |m, cx| {
                if let Some(fw) = m.hub.as_mut().and_then(|h| h.fw.as_mut()) {
                    fw.only_new = on;
                }
                cx.notify();
            })
        });
        let wh_label = fw.wh.as_ref().map(|j| j.get("label").and_then(Value::as_str).unwrap_or("Wallhaven").to_string());
        let lead = match &wh_label {
            Some(l) => bakin_core::i18n::tr_vars("Seguir «{t}» en Wallhaven: Bakin la revisa sola y baja los fondos nuevos a Imágenes › Wallhaven.", &[("t", l)]),
            None => bakin_core::i18n::tr_vars("Seguir {t}: Bakin lo revisa solo y baja lo que se publique.", &[("t", &label_for(&fw.url))]),
        };
        let web = wh_label.is_none();
        let (me, me2) = (cx.entity(), cx.entity());
        let col = div()
            .flex()
            .flex_col()
            .gap(px(tokens::SP_16))
            .text_color(color(tokens::GM_INK))
            // B13 final (C804): the lead wraps (`p.lead`), the select is as wide as its text, and the
            // empty `#fw-status` keeps its place (one more gap over the buttons, as the web)
            .child(super::dl_kit::para("fw-lead", lead, tokens::FS_14, false))
            // a Wallhaven search has no preset and no «already published» (`#fw-preset-row`, `#fw-new-row` hidden)
            .when(web, |d| d.child(div().id("fw-preset-row").flex().items_center().justify_between().gap(px(tokens::SP_12)).child(FieldLabel::new(t("Preset"))).child(div().flex_none().max_w(px(300.)).child(sel))))
            // `.dialog-form h3` is its own grid row: its 6 px margin plus the form's 16 px gap
            .child(div().flex().flex_col().gap(px(tokens::SP_6 + tokens::SP_16)).child(h3("fw-every-title", &t("Revisar"))).child(every))
            .when(web, |d| d.child(only_new))
            .child(fw.status.clone().map(|s| hint("fw-status", s)).unwrap_or_else(|| div().into_any_element()))
            .child(actions(vec![
                Chip::new("fw-cancel", 178, t("Cancelar")).plain(true).font(tokens::FS_16).on_click(move |_, _, cx| me.update(cx, |m, cx| m.hub_close(cx))).into_any_element(),
                Chip::new("fw-go", 179, t("Seguir")).primary(true).font(tokens::FS_16).disabled(fw.busy).on_click(move |_, _, cx| me2.update(cx, |m, cx| m.follow_submit(cx))).into_any_element(),
            ]));
        let cancel = cx.entity();
        Dialog::new("follow-dialog", t("Seguir")).width(512.0).body(col).on_cancel(move |_, cx| cancel.update(cx, |m, cx| m.hub_close(cx))).into_any_element()
    }

    // ------------------------------------------------------------------ #preset-dialog

    /// The form for `p` (`loadPresetForm`).
    pub fn preset_form(&mut self, p: &Value, window: &mut Window, cx: &mut Context<Self>) {
        let media = self.hub.as_ref().map(|h| h.media.clone()).unwrap_or(Value::Null);
        let key_of = |table: &str, v: &str| media.get(table).and_then(Value::as_object).and_then(|o| o.iter().find(|(_, x)| x.as_str() == Some(v)).map(|(k, _)| k.clone())).unwrap_or_else(|| "custom".into());
        let template = key_of("templates", &st(p, "template"));
        let sb = key_of("sponsorblock", &st(p, "sponsorblock"));
        let on = |k: &str| p.get(k).and_then(Value::as_bool).unwrap_or(false);
        let or = |k: &str, d: &str| Some(st(p, k)).filter(|s| !s.is_empty()).unwrap_or_else(|| d.to_string());
        let form = PresetForm {
            current: p.clone(),
            name: self.input(&st(p, "name"), "", window, cx),
            desc: self.input(&st(p, "description"), "", window, cx),
            folder: self.input(&st(p, "folder"), "", window, cx),
            template_custom: self.input(&st(p, "template"), "%(title)s [%(id)s].%(ext)s", window, cx),
            sb_custom: self.input(&st(p, "sponsorblock"), "sponsor,selfpromo,interaction", window, cx),
            smin: self.input(&st(p, "sleep_min"), "", window, cx),
            smax: self.input(&st(p, "sleep_max"), "", window, cx),
            pdelay: self.input(&st(p, "playlist_delay"), "", window, cx),
            rate: self.input(&st(p, "rate_limit"), "", window, cx),
            items: self.input(&st(p, "playlist_items"), "", window, cx),
            cprofile: self.input(&st(p, "cookies_profile"), "", window, cx),
            cfile: self.input(&st(p, "cookies_file"), "", window, cx),
            mode: or("mode", "audio").into(),
            format: or("audio_format", "mp3").into(),
            quality: or("audio_quality", "0").into(),
            height: or("video_max_height", "0").into(),
            template: template.into(),
            sb: sb.into(),
            cmode: or("cookies_mode", "off").into(),
            csource: or("cookies_source", "browser").into(),
            cbrowser: or("cookies_browser", "brave").into(),
            archive: on("archive"),
            thumb: on("embed_thumbnail"),
            meta: on("embed_metadata"),
            cookies_open: or("cookies_mode", "off") != "off",
            scanning: false,
        };
        if let Some(h) = self.hub.as_mut() {
            h.ps = Some(form);
        }
        cx.notify();
    }

    /// Presets (`openPresets`): `media_settings` again, the form for `id` (or the default).
    pub fn presets_open(&mut self, id: Option<String>, cx: &mut Context<Self>) {
        self.dl_do("media_settings", json!({}), move |m, r, cx| {
            let Ok(v) = r else { return };
            let Some(h) = m.hub.as_mut() else { return };
            h.presets = v.get("presets").and_then(Value::as_array).into_iter().flatten().map(|p| (SharedString::from(st(p, "id")), SharedString::from(st(p, "name")))).collect();
            h.settings = Some(v.clone());
            h.media = v.clone();
            let want = id.clone().filter(|i| m.preset_by_id(i).is_some()).or_else(|| v.get("default_preset").and_then(Value::as_str).map(str::to_string)).unwrap_or_default();
            if let Some(p) = m.preset_by_id(&want).or_else(|| v.get("presets").and_then(Value::as_array).and_then(|a| a.first()).cloned()) {
                // the inputs need the window: made on the next draw
                if let Some(h) = m.hub.as_mut() {
                    h.ps_pending = Some(p);
                }
            }
            cx.notify();
        }, cx);
    }

    /// `readPresetForm`.
    fn preset_read(&self, cx: &gpui::App) -> Option<Value> {
        let f = self.hub.as_ref()?.ps.as_ref()?;
        let media = &self.hub.as_ref()?.media;
        let val = |e: &Entity<InputState>| e.read(cx).value().trim().to_string();
        let num = |e: &Entity<InputState>| val(e).parse::<f64>().map(|n| json!(n as i64)).unwrap_or(json!(0));
        let mut p = f.current.as_object().cloned().unwrap_or_default();
        let name = val(&f.name);
        p.insert("name".into(), json!(if name.is_empty() { "Preset".to_string() } else { name }));
        p.insert("description".into(), json!(val(&f.desc)));
        p.insert("folder".into(), json!(val(&f.folder)));
        p.insert("mode".into(), json!(f.mode.to_string()));
        p.insert("audio_format".into(), json!(f.format.to_string()));
        p.insert("audio_quality".into(), json!(f.quality.to_string()));
        p.insert("video_max_height".into(), json!(f.height.parse::<i64>().unwrap_or(0)));
        let table = |name: &str, key: &str| media.get(name).and_then(|o| o.get(key)).and_then(Value::as_str).unwrap_or("").to_string();
        p.insert("template".into(), json!(if f.template.as_ref() == "custom" { val(&f.template_custom) } else { table("templates", &f.template) }));
        p.insert("sponsorblock".into(), json!(if f.sb.as_ref() == "custom" { val(&f.sb_custom) } else { table("sponsorblock", &f.sb) }));
        p.insert("sleep_min".into(), num(&f.smin));
        p.insert("sleep_max".into(), num(&f.smax));
        p.insert("playlist_delay".into(), num(&f.pdelay));
        p.insert("rate_limit".into(), json!(val(&f.rate)));
        p.insert("playlist_items".into(), json!(val(&f.items)));
        p.insert("archive".into(), json!(f.archive));
        p.insert("embed_thumbnail".into(), json!(f.thumb));
        p.insert("embed_metadata".into(), json!(f.meta));
        p.insert("cookies_mode".into(), json!(f.cmode.to_string()));
        p.insert("cookies_source".into(), json!(f.csource.to_string()));
        p.insert("cookies_browser".into(), json!(f.cbrowser.to_string()));
        p.insert("cookies_profile".into(), json!(val(&f.cprofile)));
        p.insert("cookies_file".into(), json!(val(&f.cfile)));
        Some(Value::Object(p))
    }

    /// `savePreset`: saved, the list read again and the form on what was saved; `then` with it.
    fn preset_save_as(&mut self, p: Value, then: impl FnOnce(&mut MainWindow, Value, &mut Context<Self>) + 'static, cx: &mut Context<Self>) {
        self.dl_do("media_save_preset", json!({"preset": p}), move |m, r, cx| {
            let saved = match r {
                Ok(v) if v.get("ok").and_then(Value::as_bool) != Some(false) => v.get("preset").cloned().unwrap_or(Value::Null),
                other => return m.dl_toast(&other, None, cx),
            };
            let id = st(&saved, "id");
            m.presets_open(Some(id), cx);
            then(m, saved, cx);
        }, cx);
    }

    pub(super) fn render_preset_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        if let Some(p) = self.hub.as_mut().and_then(|h| h.ps_pending.take()) {
            self.preset_form(&p, window, cx);
            // the picker gets the focus once it's drawn (`showModal`, B13 final, C797)
            if let Some(h) = self.hub.as_mut() {
                h.focus = true;
            }
            cx.notify();
        }
        self.ps_apply_path(window, cx);
        let cancel = cx.entity();
        let d = Dialog::new("preset-dialog", t("Presets de música y video")).width(736.0).on_cancel(move |_, cx| cancel.update(cx, |m, cx| m.hub_close(cx)));
        let Some(f) = self.hub.as_ref().and_then(|h| h.ps.as_ref()) else { return d.body(hint("ps-loading", t("Cargando…"))).into_any_element() };
        let current = f.current.clone();
        let cur_id = st(&current, "id");
        let narrow = f32::from(window.viewport_size().width) <= 900.0;
        let me = cx.entity();
        // the preset to edit, «Nuevo», «Duplicar», «Eliminar»
        let pick = self.preset_select("ps-pick", 200, &SharedString::from(cur_id.clone())).on_change(move |v, _, cx| {
            let v = v.to_string();
            me.update(cx, |m, cx| {
                if let Some(p) = m.preset_by_id(&v) {
                    if let Some(h) = m.hub.as_mut() {
                        h.ps_pending = Some(p);
                    }
                }
                cx.notify();
            })
        });
        let compact = |c: crate::components::Pressable| c.plain(true).font(tokens::FS_13).min_height(30.4).pad_x(tokens::SP_10);
        let (m1, m2, m3) = (cx.entity(), cx.entity(), cx.entity());
        let head = div()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap(px(tokens::SP_12))
            .child(div().flex_none().min_w(px(0.)).max_w(px(420.)).child(pick))
            .child(
                div()
                    .flex()
                    .gap(px(tokens::SP_4))
                    .child(compact(Chip::new("ps-new", 201, t("Nuevo"))).on_click(move |_, _, cx| {
                        m1.update(cx, |m, cx| {
                            let def = m.hub.as_ref().and_then(|h| h.media.get("default_preset").and_then(Value::as_str).map(str::to_string)).unwrap_or_default();
                            let Some(mut base) = m.preset_by_id(&def) else { return };
                            base["id"] = json!("");
                            base["name"] = json!(t("Preset nuevo").to_string());
                            base["description"] = json!("");
                            base["builtin"] = json!(false);
                            m.did("preset nuevo".to_string());
                            m.preset_save_as(base, |_, _, _| {}, cx);
                        })
                    }))
                    .child(compact(Chip::new("ps-dup", 202, t("Duplicar"))).on_click(move |_, _, cx| {
                        m2.update(cx, |m, cx| {
                            let Some(mut p) = m.preset_read(cx) else { return };
                            let name = st(&p, "name");
                            p["id"] = json!("");
                            p["builtin"] = json!(false);
                            p["name"] = json!(format!("{name} (copia)"));
                            m.preset_save_as(p, |_, _, _| {}, cx);
                        })
                    }))
                    .child(compact(Chip::new("ps-del", 203, t("Eliminar")).danger(true)).on_click(move |_, _, cx| {
                        m3.update(cx, |m, cx| {
                            let id = m.hub.as_ref().and_then(|h| h.ps.as_ref()).map(|f| st(&f.current, "id")).unwrap_or_default();
                            m.dl_do("media_delete_preset", json!({"preset_id": id}), |m, r, cx| {
                                if matches!(&r, Ok(v) if v.get("ok").and_then(Value::as_bool) == Some(true)) {
                                    m.presets_open(None, cx);
                                } else {
                                    m.dl_toast(&r, None, cx);
                                }
                            }, cx);
                        })
                    })),
            );
        let mut col = div().flex().flex_col().gap(px(tokens::SP_16)).min_w(px(0.)).text_color(color(tokens::GM_INK)).child(head);
        if current.get("builtin").and_then(Value::as_bool) == Some(true) {
            col = col.child(Note::new("ps-builtin-note", bakin_core::i18n::tr_vars("Preset de Bakin. {x} Puedes cambiarlo: tus cambios se conservan.", &[("x", &st(&current, "description"))])).tone(Tone::Info));
        }
        // `.preset-grid`: two columns (one under 900 px), the wide ones across
        let mut cells: Vec<(bool, AnyElement)> = Vec::new();
        let sel = |id: &'static str, tab: isize, label: &str, opts: &[(&str, &str)], value: &SharedString, f: fn(&mut PresetForm, SharedString), cx: &mut Context<Self>| {
            let mut s = Select::new(id, tab, t(label)).value(value.clone());
            for (v, n) in opts {
                s = s.option(*v, t(n));
            }
            let me = cx.entity();
            s.on_change(move |v, _, cx| {
                let v = v.clone();
                me.update(cx, |m, cx| {
                    if let Some(f2) = m.hub.as_mut().and_then(|h| h.ps.as_mut()) {
                        f(f2, v);
                    }
                    cx.notify();
                })
            })
        };
        let flip = |f: fn(&mut PresetForm, bool), cx: &mut Context<Self>| {
            let me = cx.entity();
            move |on: bool, _: &mut Window, cx: &mut gpui::App| {
                me.update(cx, |m, cx| {
                    if let Some(p) = m.hub.as_mut().and_then(|h| h.ps.as_mut()) {
                        f(p, on);
                    }
                    cx.notify();
                })
            }
        };
        cells.push((false, gm_field("Nombre", None, field("ps-name", 210, t("Nombre"), &f.name, window, cx))));
        cells.push((false, gm_field("Descripción", None, field("ps-desc", 211, t("Descripción"), &f.desc, window, cx))));
        let me = cx.entity();
        // `.gm-input-group`: the folder button inside the box (B13 final, C803)
        let folder = super::dl_kit::field_with_button("ps-folder", 212, t("Carpeta"), &f.folder, ("ps-folder-pick", super::dl_kit::ICON_FOLDER, t("Elegir carpeta").into()), window, cx, move |_, cx| {
            me.update(cx, |m, cx| m.ps_pick("folder", cx))
        });
        cells.push((true, gm_field("Carpeta", Some("dentro de la carpeta de descargas, o una ruta completa"), folder)));
        cells.push((false, gm_field("Modo", None, sel("ps-mode", 214, "Modo", &[("audio", "Solo audio"), ("video", "Video (MP4)")], &f.mode, |p, v| p.mode = v, cx))));
        if f.mode.as_ref() == "audio" {
            cells.push((false, gm_field("Formato de audio", None, sel("ps-format", 215, "Formato de audio", &PS_FORMATS, &f.format, |p, v| p.format = v, cx))));
            if !matches!(f.format.as_ref(), "flac" | "wav" | "best") {
                cells.push((false, gm_field("Calidad de audio", None, sel("ps-quality", 216, "Calidad de audio", &PS_QUALITIES, &f.quality, |p, v| p.quality = v, cx))));
            }
        } else {
            cells.push((false, gm_field("Resolución máx. de video", None, sel("ps-height", 217, "Resolución máx. de video", &MD_HEIGHTS, &f.height, |p, v| p.height = v, cx))));
        }
        let mut tpl = div().flex().flex_col().gap(px(tokens::SP_4)).child(sel("ps-template", 218, "Nombre de archivo", &PS_TEMPLATES, &f.template, |p, v| p.template = v, cx));
        if f.template.as_ref() == "custom" {
            tpl = tpl.child(field("ps-template-custom", 219, t("Nombre de archivo"), &f.template_custom, window, cx));
        }
        cells.push((true, gm_field("Nombre de archivo", None, tpl)));
        let mut sb = div().flex().flex_col().gap(px(tokens::SP_4)).child(sel("ps-sb", 220, "SponsorBlock", &PS_SPONSORBLOCK, &f.sb, |p, v| p.sb = v, cx));
        if f.sb.as_ref() == "custom" {
            sb = sb.child(field("ps-sb-custom", 221, t("SponsorBlock"), &f.sb_custom, window, cx));
        }
        cells.push((false, gm_field("SponsorBlock", None, sb)));
        cells.push((false, gm_field("Pausa entre videos", Some("segundos, mín–máx"), div().flex().gap(px(tokens::SP_6)).child(div().flex_1().min_w(px(0.)).child(field("ps-smin", 222, t("Pausa mínima"), &f.smin, window, cx))).child(div().flex_1().min_w(px(0.)).child(field("ps-smax", 223, t("Pausa máxima"), &f.smax, window, cx))))));
        cells.push((false, gm_field("Pausa entre enlaces", Some("segundos"), field("ps-pdelay", 224, t("Pausa entre enlaces"), &f.pdelay, window, cx))));
        cells.push((false, gm_field("Límite de velocidad", Some("ej. 2M, 500K; vacío = sin límite"), field("ps-rate", 225, t("Límite de velocidad"), &f.rate, window, cx))));
        cells.push((false, gm_field("Rango de playlist", Some("ej. 1:10, -10:, 1,3,5"), field("ps-items", 226, t("Rango de playlist"), &f.items, window, cx))));
        cells.push((true, ToggleRow::new("ps-archive", 227, t("Registro anti-duplicados"), f.archive).hint(t("archive.txt en la carpeta: lo ya bajado se saltea.")).on_toggle(flip(|p, on| p.archive = on, cx)).into_any_element()));
        cells.push((false, ToggleRow::new("ps-thumb", 228, t("Miniatura incrustada"), f.thumb).on_toggle(flip(|p, on| p.thumb = on, cx)).into_any_element()));
        cells.push((false, ToggleRow::new("ps-meta", 229, t("Metadatos incrustados"), f.meta).on_toggle(flip(|p, on| p.meta = on, cx)).into_any_element()));
        col = col.child(grid("ps-grid", cells, narrow));
        // «Cookies (opcional)» (`details.advanced`): open when they're on
        let browsers: Vec<(String, String)> = self.hub.as_ref().and_then(|h| h.media.get("browsers")).and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).map(|b| {
            let mut c = b.chars();
            (b.to_string(), c.next().map(|x| x.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default())
        }).collect();
        let f = self.hub.as_ref().and_then(|h| h.ps.as_ref()).unwrap();
        let mut ck: Vec<(bool, AnyElement)> = Vec::new();
        let me = cx.entity();
        let cmode = {
            let mut s = Select::new("ps-cmode", 231, t("Usar cookies")).value(f.cmode.clone());
            for (v, n) in PS_COOKIES {
                s = s.option(v, t(n));
            }
            s.on_change(move |v, _, cx| {
                let v = v.clone();
                me.update(cx, |m, cx| {
                    if let Some(p) = m.hub.as_mut().and_then(|h| h.ps.as_mut()) {
                        p.cookies_open |= v.as_ref() != "off";
                        p.cmode = v;
                    }
                    cx.notify();
                })
            })
        };
        ck.push((false, gm_field("Usar cookies", None, cmode)));
        ck.push((false, gm_field("De dónde", None, sel("ps-csource", 232, "De dónde", &PS_SOURCES, &f.csource, |p, v| p.csource = v, cx))));
        match f.csource.as_ref() {
            "browser" => {
                let mut b = Select::new("ps-cbrowser", 233, t("Navegador")).value(f.cbrowser.clone());
                for (v, n) in &browsers {
                    b = b.option(v.clone(), n.clone());
                }
                let me = cx.entity();
                let b = b.on_change(move |v, _, cx| {
                    let v = v.clone();
                    me.update(cx, |m, cx| {
                        if let Some(p) = m.hub.as_mut().and_then(|h| h.ps.as_mut()) {
                            p.cbrowser = v;
                        }
                        cx.notify();
                    })
                });
                ck.push((false, gm_field("Navegador", None, b)));
                ck.push((false, gm_field("Perfil", Some("vacío = el principal; ej. Profile 1"), field("ps-cprofile", 234, t("Perfil"), &f.cprofile, window, cx))));
            }
            "file" => {
                let me = cx.entity();
                let pick = Chip::new("ps-cfile-pick", 236, t("Elegir…")).plain(true).on_click(move |_, _, cx| me.update(cx, |m, cx| m.ps_pick("cookies", cx)));
                ck.push((true, gm_field("Archivo cookies.txt", None, div().flex().items_center().gap(px(tokens::SP_4)).child(div().flex_1().min_w(px(0.)).child(field("ps-cfile", 235, t("Archivo cookies.txt"), &f.cfile, window, cx))).child(pick))));
            }
            _ => {}
        }
        let me = cx.entity();
        let cookies = Disclosure::new("ps-cookies-box", 230, t("Cookies (opcional)"), f.cookies_open)
            .on_toggle(move |on, _, cx| {
                me.update(cx, |m, cx| {
                    if let Some(p) = m.hub.as_mut().and_then(|h| h.ps.as_mut()) {
                        p.cookies_open = on;
                    }
                    cx.notify();
                })
            })
            .child(div().flex().flex_col().gap(px(tokens::SP_12)).child(grid("ps-cookies-grid", ck, narrow)).child(hint("ps-cookies-hint", t("Solo hacen falta para contenido con restricción de edad, privado o de miembros. En Windows, yt-dlp no puede leer las cookies de Brave, Chrome ni Edge (el navegador las cifra): usa un archivo cookies.txt o Firefox. Para YouTube lo más estable es un cookies.txt exportado desde una ventana privada (ver la guía de yt-dlp). Usar tu cuenta puede hacer que YouTube la suspenda: úsalas solo cuando sea necesario. Bakin no copia ni guarda tus cookies."))));
        col = col.child(cookies);
        // `.dialog-actions.spread`: the tools at the left, «Cerrar» and «Guardar» at the right
        let scanning = f.scanning;
        let (m1, m2, m3, m4, m5) = (cx.entity(), cx.entity(), cx.entity(), cx.entity(), cx.entity());
        let left = div()
            .flex()
            .flex_wrap()
            .gap(px(tokens::SP_4))
            .child(compact(Chip::new("ps-import", 240, t("Importar del script…"))).title(t("yt-dlp-presets.json o yt-dlp-config.json de YT-Download.ps1")).on_click(move |_, _, cx| m1.update(cx, |m, cx| m.ps_pick("import", cx))))
            .child(compact(Chip::new("ps-scan", 241, t("Registrar lo que ya tengo"))).title(t("Anota en archive.txt lo que ya está en la carpeta, para no bajarlo de nuevo")).disabled(scanning).on_click(move |_, _, cx| m2.update(cx, |m, cx| m.ps_scan(cx))))
            .child(compact(Chip::new("ps-restore", 242, t("Restaurar presets de Bakin"))).title(t("Vuelve a agregar los presets de Bakin que borraste (los que editaste no se tocan)")).on_click(move |_, _, cx| {
                m3.update(cx, |m, cx| {
                    let keep = m.hub.as_ref().and_then(|h| h.ps.as_ref()).map(|f| st(&f.current, "id"));
                    m.dl_do("media_restore_builtins", json!({}), move |m, r, cx| {
                        let n = r.as_ref().ok().and_then(|v| v.get("restored")).and_then(Value::as_i64).unwrap_or(0);
                        m.show_toast(if n > 0 { bakin_core::i18n::tn("{n} preset de Bakin restaurado.", "{n} presets de Bakin restaurados.", n, &[]) } else { t("Ya tienes todos los presets de Bakin.").to_string() }, cx);
                        m.presets_open(keep, cx);
                    }, cx);
                })
            }));
        let right = div()
            .flex()
            .gap(px(tokens::SP_4))
            .child(compact(Chip::new("ps-close", 243, t("Cerrar"))).on_click(move |_, _, cx| m4.update(cx, |m, cx| m.hub_close(cx))))
            .child(Chip::new("ps-save", 244, t("Guardar")).primary(true).font(tokens::FS_13).min_height(30.4).pad_x(tokens::SP_10).on_click(move |_, _, cx| {
                m5.update(cx, |m, cx| {
                    let Some(p) = m.preset_read(cx) else { return };
                    m.did("guarda el preset".to_string());
                    m.preset_save_as(p, |m, _, cx| m.show_toast(t("Preset guardado."), cx), cx);
                })
            }));
        col = col.child(div().flex().flex_wrap().items_center().justify_between().gap(px(tokens::SP_8)).mt(px(tokens::SP_4)).child(left).child(right));
        d.body(scrolling("ps-scroll", window, col)).into_any_element()
    }

    /// Windows' pickers for the preset's folder, its cookies.txt and «Importar del script…»
    /// (`BAKIN_FAKE_PICK` in a test copy).
    fn ps_pick(&mut self, what: &'static str, cx: &mut Context<Self>) {
        let fake = std::env::var_os("BAKIN_HOME").and(std::env::var_os("BAKIN_FAKE_PICK")).map(|p| std::path::PathBuf::from(p).display().to_string());
        let done = move |m: &mut MainWindow, path: String, cx: &mut Context<MainWindow>| match what {
            "import" => m.dl_do("media_import_presets", json!({"path": path}), |m, r, cx| {
                match &r {
                    Ok(v) if v.get("ok").and_then(Value::as_bool) == Some(true) => {
                        let n = v.get("imported").and_then(Value::as_i64).unwrap_or(0);
                        m.show_toast(bakin_core::i18n::tn("{n} preset importado.", "{n} presets importados.", n, &[]), cx);
                        m.presets_open(None, cx);
                    }
                    _ => m.dl_toast(&r, None, cx),
                }
            }, cx),
            _ => m.ps_set_path(what, path, cx),
        };
        if let Some(p) = fake {
            done(self, p, cx);
            return;
        }
        let dirs = what == "folder";
        let prompt = match what {
            "folder" => t("Carpeta del preset"),
            "cookies" => t("Archivo cookies.txt"),
            _ => t("Presets de YT-Download.ps1"),
        };
        let rx = cx.prompt_for_paths(gpui::PathPromptOptions { files: !dirs, directories: dirs, multiple: false, prompt: Some(prompt.into()) });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await {
                if let Some(p) = paths.first() {
                    let p = p.display().to_string();
                    let _ = this.update(cx, |m, cx| done(m, p, cx));
                }
            }
        })
        .detach();
    }

    /// A folder or file picked: into its box on the next draw (setting it needs the window).
    fn ps_set_path(&mut self, what: &str, path: String, cx: &mut Context<Self>) {
        if let Some(h) = self.hub.as_mut() {
            h.ps_path = Some((what.to_string(), path));
        }
        cx.notify();
    }

    /// «Registrar lo que ya tengo»: saved first, then the folder read into archive.txt.
    fn ps_scan(&mut self, cx: &mut Context<Self>) {
        let Some(p) = self.preset_read(cx) else { return };
        if let Some(f) = self.hub.as_mut().and_then(|h| h.ps.as_mut()) {
            f.scanning = true;
        }
        self.preset_save_as(p, |m, saved, cx| {
            let id = st(&saved, "id");
            m.dl_do("media_scan_folder", json!({"preset_id": id}), |m, r, cx| {
                if let Some(f) = m.hub.as_mut().and_then(|h| h.ps.as_mut()) {
                    f.scanning = false;
                }
                match &r {
                    Ok(v) if v.get("ok").and_then(Value::as_bool) == Some(true) => {
                        let n = |k: &str| v.get(k).and_then(Value::as_i64).unwrap_or(0).to_string();
                        let no_id = v.get("no_id").and_then(Value::as_array).map(Vec::len).unwrap_or(0);
                        let mut msg = bakin_core::i18n::tr_vars("{files} archivos de audio: {registered} registrados ahora, {already} ya estaban", &[("files", &n("files")), ("registered", &n("registered")), ("already", &n("already"))]);
                        if no_id > 0 {
                            msg.push_str(&bakin_core::i18n::tr_vars(", {no_id} sin ID (no se pueden registrar)", &[("no_id", &no_id.to_string())]));
                        }
                        msg.push('.');
                        m.show_toast(msg, cx);
                    }
                    _ => m.dl_toast(&r, None, cx),
                }
            }, cx);
        }, cx);
    }

    /// Puts a picked folder or file in its box (needs the window): called on the dialog's draw.
    pub(super) fn ps_apply_path(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((what, path)) = self.hub.as_mut().and_then(|h| h.ps_path.take()) else { return };
        let Some(f) = self.hub.as_ref().and_then(|h| h.ps.as_ref()) else { return };
        let e = if what == "folder" { f.folder.clone() } else { f.cfile.clone() };
        e.update(cx, |s, cx| s.set_value(path, window, cx));
    }
}

/// `.preset-grid`: cells two to a row (`wide` ones across), 12 px between rows and 16 between
/// columns; one column when narrow.
fn grid(id: &'static str, cells: Vec<(bool, AnyElement)>, narrow: bool) -> AnyElement {
    let mut col = div().id(id).flex().flex_col().gap(px(tokens::SP_12)).min_w(px(0.));
    let mut row: Vec<AnyElement> = Vec::new();
    let flush = |row: &mut Vec<AnyElement>, col: gpui::Stateful<gpui::Div>| {
        if row.is_empty() {
            return col;
        }
        let mut r = div().flex().items_start().gap(px(tokens::SP_16)).min_w(px(0.));
        let n = row.len();
        for c in row.drain(..) {
            r = r.child(div().flex_1().flex_basis(px(0.)).min_w(px(0.)).child(c));
        }
        if n == 1 {
            r = r.child(div().flex_1().flex_basis(px(0.)));
        }
        col.child(r)
    };
    for (wide, c) in cells {
        if narrow || wide {
            col = flush(&mut row, col);
            col = col.child(div().min_w(px(0.)).child(c));
            continue;
        }
        row.push(c);
        if row.len() == 2 {
            col = flush(&mut row, col);
        }
    }
    flush(&mut row, col).into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn playlist_items_as_ranges() {
        assert_eq!(item_spec(&[1, 2, 3, 7, 9, 10]), "1:3,7,9:10");
        assert_eq!(item_spec(&[4]), "4");
        assert_eq!(item_spec(&[]), "");
    }

    #[test]
    fn recent_links_newest_first_six_at_most() {
        let mut raw: Option<String> = None;
        for i in 0..8 {
            raw = Some(remembered(raw.as_deref(), "web", &format!("https://x/{i}")));
        }
        raw = Some(remembered(raw.as_deref(), "web", "https://x/3"));
        let r = recents(raw.as_deref());
        assert_eq!(r, ["https://x/3", "https://x/7", "https://x/6", "https://x/5", "https://x/4", "https://x/2"]);
        // the web's own list (other kinds are left out)
        assert_eq!(recents(Some(r#"[{"kind":"spotify","value":"s"},{"kind":"wallhaven","value":"https://wallhaven.cc/w/abc"}]"#)), ["https://wallhaven.cc/w/abc"]);
        assert!(recents(Some("no es json")).is_empty());
    }

    #[test]
    fn the_summary_says_where_and_with_which_cookies() {
        let p = json!({"folder": "Música", "cookies_mode": "auto", "cookies_source": "browser", "cookies_browser": "firefox", "sponsorblock": "sponsor", "archive": true});
        assert_eq!(media_summary(&p, r"C:\D"), r"Se guarda en C:\D\Música · cookies de firefox solo si el sitio las pide · SponsorBlock: sponsor · lo ya bajado se saltea.");
        let p = json!({"folder": r"E:\Otra", "cookies_mode": "off"});
        assert_eq!(media_summary(&p, r"C:\D"), r"Se guarda en E:\Otra · sin cookies.");
    }

    #[test]
    fn queued_says_how_many_are_ahead() {
        assert_eq!(queued_text(0), "Bajando…");
        assert_eq!(queued_text(1), "En cola: empieza cuando termine la actual.");
        assert_eq!(queued_text(3), "En cola: 3 por delante.");
    }

    #[test]
    fn wallhaven_jobs_ending_close_together_add_up_in_one_toast() {
        // QA C53 (0.13 review): each small Wallhaven job showed its own «1 fondo nuevo», stacked
        use std::time::{Duration, Instant};
        let fin = |skipped: u64| crate::main_window::dl_data::Finished { seq: 1, lane: "wallhaven".into(), count: 1 - skipped, skipped, dir: false, message: "Listo: 1 fondo nuevo.".into(), outcome: "ok".into() };
        let mut toasts = crate::components::Toasts::default();
        let t0 = Instant::now();
        let mut lane = None;
        for (i, f) in [fin(0), fin(0), fin(1), fin(0)].iter().enumerate() {
            let e = lane_add(lane, t0 + Duration::from_secs(20 * i as u64), f.count, f.skipped);
            lane = Some(e);
            let (text, key, _, _) = finished_text(f, (e.1, e.2));
            toasts.show(text, key.as_deref(), None, None);
        }
        assert_eq!(toasts.items().len(), 1, "one toast per lane");
        assert_eq!(toasts.items()[0].text.as_ref(), "Listo: 3 fondos nuevos · 1 ya estaba");
        // more than a minute later: a new count
        let e = lane_add(lane, t0 + Duration::from_secs(60 + 61), 1, 0);
        assert_eq!((e.1, e.2), (1, 0));
        assert_eq!(finished_text(&fin(0), (e.1, e.2)).0, "Listo: 1 fondo nuevo");
    }
}
