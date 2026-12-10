//! Música's dialogs (PLAN-1.0 α4 U10, PAR §5.6, §7.6, §7.7, §9 «Temporizador»), with the web's
//! texts: «Nueva playlist» / «Editar «…»» (normal or by rules, with the live count 350 ms after the
//! last change), «Agregar a playlist», «Etiquetar», «¿Eliminar?» (and «Deshacer» for 8 s),
//! «Limpiar títulos y artistas», «Duplicados», «Mejorar calidad» (through the engine) and
//! «Temporizador». All of them are [`Dialog`]s: the same top edge, Esc closes, toasts stay above.

use std::collections::HashSet;
use std::time::Duration;

use gpui::{div, prelude::*, px, AnyElement, Context, Entity, Focusable, SharedString, Task, Window};
use gpui_kit::component::input::{InputEvent, InputState};
use serde_json::{json, Value};

use super::music::{Kind, ToastAction};
use super::{t, Entry, MainWindow};
use crate::components::{Button, Check, CheckState, Chip, Dialog, Label, Select, TextField};
use crate::{color, tokens};

/// Dialogs' tab stops.
pub const TAB_DIALOG: isize = 5000;

/// `RULE_FIELDS`: (field, label, kind).
pub const RULE_FIELDS: [(&str, &str, &str); 11] = [
    ("artist", "Artista", "text"),
    ("title", "Título", "text"),
    ("album", "Álbum", "text"),
    ("name", "Nombre de archivo", "text"),
    ("codec", "Formato", "text"),
    ("plays", "Reproducciones", "number"),
    ("minutes", "Duración (minutos)", "number"),
    ("bitrate", "Bitrate (kbps)", "number"),
    ("added_days", "Agregada", "days"),
    ("played_days", "Escuchada", "days"),
    ("fav", "Favorita", "bool"),
];

pub fn rule_ops(kind: &str) -> &'static [(&'static str, &'static str)] {
    match kind {
        "text" => &[("contains", "contiene"), ("not_contains", "no contiene"), ("is", "es exactamente")],
        "number" => &[("gte", "al menos"), ("lte", "como mucho")],
        "days" => &[("within", "en los últimos … días"), ("not_within", "no en los últimos … días")],
        _ => &[("is", "es")],
    }
}

pub const RULE_SORTS: [(&str, &str); 6] = [
    ("new", "Agregadas más recientes"),
    ("plays", "Más escuchadas"),
    ("last_played", "Escuchadas hace poco"),
    ("title", "Título"),
    ("artist", "Artista"),
    ("random", "Al azar (cambia cada día)"),
];

pub struct RuleRow {
    pub field: SharedString,
    pub op: SharedString,
    pub value: Entity<InputState>,
    /// A «Favorita» rule's sí/no.
    pub yes: bool,
}

pub struct PlaylistForm {
    /// Editing this one (its kind can't change).
    pub id: Option<SharedString>,
    pub name: Entity<InputState>,
    pub smart: bool,
    pub any: bool,
    pub rules: Vec<RuleRow>,
    pub sort: SharedString,
    pub limit: Entity<InputState>,
    /// «{n} temas cumplen las reglas ahora.»
    pub preview: Option<usize>,
    pub preview_task: Option<Task<()>>,
}

pub struct CleanRow {
    pub id: SharedString,
    pub before: (SharedString, SharedString, SharedString),
    pub after: (SharedString, SharedString, SharedString),
    pub why: SharedString,
    pub review: bool,
    pub ticked: bool,
    /// MusicBrainz's year (written with the rest).
    pub year: Option<SharedString>,
    /// MusicBrainz's release, whose cover goes in with «Aplicar» (when the run found it).
    pub release: Option<SharedString>,
    pub cover: bool,
    /// MusicBrainz's matches for this song (best first) and the one shown.
    pub alts: Vec<super::music_lookups::Alt>,
    pub alt: usize,
    /// The file's modification time when the list was read (an edit from outside is caught).
    pub mtime: Option<f64>,
    /// MusicBrainz couldn't answer for this one.
    pub error: Option<SharedString>,
}

/// The clean-up dialog's MusicBrainz part.
#[derive(Default)]
pub struct CleanMb {
    pub running: bool,
    /// «MusicBrainz: 3 de 12…», «MusicBrainz: 9 de 12 encontrados.», or why it stopped.
    pub status: SharedString,
    /// The setting is off: what's sent, and «Prender y buscar» / «Ahora no».
    pub confirm: bool,
}

pub struct DupeGroup {
    pub title: SharedString,
    pub why: SharedString,
    pub items: Vec<DupeCopy>,
    pub keep: usize,
}

/// A copy as `music_dupes` lists it.
pub fn dupe_copy(i: &Value) -> DupeCopy {
    let s = |k: &str| i.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    let f = |k: &str| i.get(k).and_then(Value::as_f64);
    let mut bits: Vec<String> = vec![];
    if !s("folder").is_empty() {
        bits.push(s("folder"));
    }
    if let Some(d) = f("duration").filter(|d| *d > 0.0) {
        let d = d.round() as i64;
        bits.push(format!("{}:{:02}", d / 60, d % 60));
    }
    let mut q = s("codec").to_uppercase();
    if let Some(b) = f("bitrate").filter(|b| *b > 0.0) {
        q += &format!(" {} kbps", b.round() as i64);
    }
    if !q.trim().is_empty() {
        bits.push(q.trim().to_string());
    }
    if let Some(b) = f("size").filter(|b| *b > 0.0) {
        bits.push(if b >= 1_048_576.0 { format!("{:.1} MB", b / 1_048_576.0) } else { format!("{} KB", (b / 1024.0).round().max(1.0)) });
    }
    if let Some(d) = f("date").filter(|d| *d > 0.0) {
        bits.push(bakin_core::i18n::tr_vars("agregado el {date}", &[("date", &bakin_core::music::local_time(d, "%d/%m/%Y"))]));
    }
    let plays = i.get("plays").and_then(Value::as_i64).unwrap_or(0);
    if plays > 0 {
        bits.push(format!("{plays} {}", if plays == 1 { t("vez") } else { t("veces") }));
    }
    if i.get("fav").and_then(Value::as_bool).unwrap_or(false) {
        bits.push("♥".into());
    }
    let name = if s("name").is_empty() { s("title") } else { s("name") };
    DupeCopy { id: s("id").into(), name: name.into(), detail: bits.join(" · ").into() }
}

/// One copy in a group of duplicates, with what tells it from the others (C912).
pub struct DupeCopy {
    pub id: SharedString,
    /// The file's name.
    pub name: SharedString,
    /// «R:\Música · 3:45 · OPUS 130 kbps · 4,1 MB · agregado el 06/11/2026 · 3 veces · ♥»
    pub detail: SharedString,
}

pub enum MusicDialog {
    Timer,
    Delete { ids: Vec<String>, text: SharedString },
    Tags { ids: Vec<String>, input: Entity<InputState>, existing: Vec<SharedString>, remove: HashSet<SharedString> },
    AddToPlaylist { ids: Vec<String>, input: Entity<InputState> },
    Playlist(Box<PlaylistForm>),
    /// `ids`: the selection it opened with (None: the whole library); `undo`: the last batch's size.
    Clean { rows: Vec<CleanRow>, total: usize, ids: Option<Vec<String>>, mb: CleanMb, undo: Option<usize> },
    Dupes { groups: Vec<DupeGroup> },
    Upgrade { ids: Vec<String>, eligible: usize, format: &'static str },
    /// The web's `ask(title, text, ok)`: Cancelar / `ok`, then `then`.
    Ask { id: &'static str, title: SharedString, text: SharedString, ok: SharedString, then: super::music_more::AskThen },
}

impl MusicDialog {
    pub fn id(&self) -> &'static str {
        match self {
            MusicDialog::Timer => "dlg-timer",
            MusicDialog::Delete { .. } => "dlg-delete",
            MusicDialog::Tags { .. } => "dlg-tags",
            MusicDialog::AddToPlaylist { .. } => "dlg-addpl",
            MusicDialog::Playlist(_) => "dlg-playlist",
            MusicDialog::Clean { .. } => "dlg-clean",
            MusicDialog::Dupes { .. } => "dlg-dupes",
            MusicDialog::Upgrade { .. } => "dlg-upgrade",
            MusicDialog::Ask { id, .. } => id,
        }
    }
}

pub(super) fn input(window: &mut Window, cx: &mut Context<MainWindow>, placeholder: &str, value: &str) -> Entity<InputState> {
    let ph = t(placeholder);
    let v = value.to_string();
    cx.new(|cx| {
        let mut s = InputState::new(window, cx).placeholder(ph);
        if !v.is_empty() {
            s.set_value(v, window, cx);
        }
        s
    })
}

impl MainWindow {
    pub fn open_dialog(&mut self, d: MusicDialog, _window: &mut Window, cx: &mut Context<Self>) {
        self.mus.menu = None;
        // the drawer it was opened from closes, like the web's (B13 final: «+» of Playlists at
        // 720 left the drawer open beside the dialog, C778)
        self.drawer_open = false;
        self.did(format!("abre {}", d.id()));
        self.dialog = Some(d);
        self.music_publish();
        cx.notify();
    }

    pub fn close_dialog(&mut self, cx: &mut Context<Self>) {
        self.dialog = None;
        self.music_publish();
        cx.notify();
    }

    // ------------------------------------------------------------------ opening them

    /// «¿Eliminar?»: ««{name}» se enviará a la Papelera de Windows.» or «{n} archivos…».
    pub fn ask_delete(&mut self, ids: Vec<String>, window: &mut Window, cx: &mut Context<Self>) {
        if ids.is_empty() {
            return;
        }
        let text: SharedString = if ids.len() == 1 {
            let name = self.mus.tracks.iter().find(|t| t.id.as_ref() == ids[0]).map(|t| t.name.clone()).unwrap_or_default();
            bakin_core::i18n::tr_vars("«{name}» se enviará a la Papelera de Windows.", &[("name", &name)]).into()
        } else {
            bakin_core::i18n::tr_vars("{n} archivos se enviarán a la Papelera de Windows.", &[("n", &ids.len())]).into()
        };
        self.open_dialog(MusicDialog::Delete { ids, text }, window, cx);
    }

    pub fn confirm_delete(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(MusicDialog::Delete { ids, .. }) = self.dialog.take() else { return };
        // Imágenes: photos and wallpapers at once, one «Deshacer» (photos.rs)
        if self.view == super::View::Photos {
            self.photos_delete(ids, window, cx);
            return;
        }
        match self.library.music_call("library_delete", json!({ "ids": ids })) {
            Ok(r) => {
                let msg = r.get("message").and_then(Value::as_str).unwrap_or("").to_string();
                let n = r.get("deleted").and_then(Value::as_u64).unwrap_or(0);
                let action = (n > 0).then(|| ("Deshacer", ToastAction::Restore(ids.clone())));
                self.exit_selecting(cx);
                self.after_change(window, cx);
                self.toast_for(t(&msg), action, Some(Duration::from_secs(8)), cx);
            }
            Err(e) => self.toast(t(&e), None, cx),
        }
        self.music_publish();
    }

    pub fn open_tags(&mut self, ids: Vec<String>, window: &mut Window, cx: &mut Context<Self>) {
        if ids.is_empty() {
            return;
        }
        let mut existing: Vec<SharedString> = vec![];
        for tr in self.mus.tracks.iter().filter(|t| ids.contains(&t.id.to_string())) {
            for tag in &tr.tags {
                if !existing.iter().any(|e| e.to_lowercase() == tag.to_lowercase()) {
                    existing.push(tag.clone());
                }
            }
        }
        let inp = input(window, cx, "Tags separados por coma", "");
        let focus = inp.read(cx).focus_handle(cx);
        window.defer(cx, move |w, cx| focus.focus(w, cx));
        self.open_dialog(MusicDialog::Tags { ids, input: inp, existing, remove: HashSet::new() }, window, cx);
    }

    pub fn apply_tags(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(MusicDialog::Tags { ids, input, remove, .. }) = self.dialog.take() else { return };
        let add: Vec<String> = input.read(cx).value().split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect();
        let remove: Vec<String> = remove.iter().map(|s| s.to_string()).collect();
        let photos = self.view == super::View::Photos;
        let r = if photos { self.library.photo_call("library_tag", json!({ "ids": ids, "add": add, "remove": remove })) } else { self.library.music_call("library_tag", json!({ "ids": ids, "add": add, "remove": remove })) };
        match r {
            Ok(_) if photos => {
                self.photos_reload(cx);
                self.toast(t("Tags actualizados."), None, cx);
            }
            Ok(_) => {
                self.after_change(window, cx);
                self.toast(t("Tags actualizados."), None, cx);
            }
            Err(e) => self.toast(t(&e), None, cx),
        }
    }

    pub fn open_add_to_playlist(&mut self, ids: Vec<String>, window: &mut Window, cx: &mut Context<Self>) {
        if ids.is_empty() {
            return;
        }
        let inp = input(window, cx, "Nueva playlist", "");
        self.open_dialog(MusicDialog::AddToPlaylist { ids, input: inp }, window, cx);
    }

    pub fn add_to_playlist(&mut self, pid: Option<SharedString>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(MusicDialog::AddToPlaylist { ids, input }) = self.dialog.take() else { return };
        let pid = match pid {
            Some(p) => p,
            None => {
                let name = input.read(cx).value().trim().to_string();
                match self.library.music_call("music_playlist_save", json!({ "name": name, "kind": "list" })) {
                    Ok(r) => r.get("id").and_then(Value::as_str).unwrap_or("").to_string().into(),
                    Err(e) => {
                        self.toast(t(&e), None, cx);
                        self.dialog = Some(MusicDialog::AddToPlaylist { ids, input });
                        return;
                    }
                }
            }
        };
        let name = self.library.playlists().into_iter().find(|p| p.id == pid).map(|p| p.name).unwrap_or_default();
        match self.library.music_call("music_playlist_add", json!({ "id": pid.as_ref(), "ids": ids })) {
            Ok(r) => {
                let added = r.get("added").and_then(Value::as_i64).unwrap_or(0);
                let msg: SharedString = if added == 0 {
                    bakin_core::i18n::tr_vars("Ya estaban en «{name}».", &[("name", &name)]).into()
                } else {
                    bakin_core::i18n::tn("{n} tema agregado a «{name}».", "{n} temas agregados a «{name}».", added, &[("name", &name)]).into()
                };
                self.exit_selecting(cx);
                self.after_change(window, cx);
                self.toast(msg, None, cx);
            }
            Err(e) => self.toast(t(&e), None, cx),
        }
    }

    /// «Nueva playlist» (or «Editar «{name}»» with its id).
    pub fn open_playlist_form(&mut self, id: Option<SharedString>, window: &mut Window, cx: &mut Context<Self>) {
        let pl = id.as_ref().and_then(|id| self.library.music_call("music_playlist_get", json!({ "id": id.as_ref() })).ok());
        let s = |k: &str| pl.as_ref().and_then(|p| p.get(k)).and_then(Value::as_str).unwrap_or("").to_string();
        let smart = s("kind") == "smart";
        let rules = pl.as_ref().and_then(|p| p.get("rules")).cloned().unwrap_or(Value::Null);
        let name = input(window, cx, "", &s("name"));
        let limit_v = rules.get("limit").and_then(Value::as_u64).unwrap_or(0).to_string();
        let limit = input(window, cx, "", &limit_v);
        let mut rows = vec![];
        for r in rules.get("rules").and_then(Value::as_array).cloned().unwrap_or_default() {
            let field = r.get("field").and_then(Value::as_str).unwrap_or("artist").to_string();
            let op = r.get("op").and_then(Value::as_str).unwrap_or("contains").to_string();
            let v = r.get("value").cloned().unwrap_or(Value::Null);
            let text = match &v {
                Value::String(s) => s.clone(),
                Value::Number(n) => n.to_string(),
                _ => String::new(),
            };
            let value = input(window, cx, "", &text);
            rows.push(RuleRow { field: field.into(), op: op.into(), value, yes: v.as_bool().unwrap_or(true) });
        }
        if rows.is_empty() {
            rows.push(RuleRow { field: "artist".into(), op: "contains".into(), value: input(window, cx, "", ""), yes: true });
        }
        let sort = rules.get("sort").and_then(Value::as_str).unwrap_or("new").to_string();
        let focus = name.read(cx).focus_handle(cx);
        window.defer(cx, move |w, cx| focus.focus(w, cx));
        let form = PlaylistForm { id, name, smart, any: rules.get("match").and_then(Value::as_str) == Some("any"), rules: rows, sort: sort.into(), limit, preview: None, preview_task: None };
        for e in std::iter::once(form.limit.clone()).chain(form.rules.iter().map(|r| r.value.clone())) {
            self.watch_input(&e, window, cx);
        }
        self.open_dialog(MusicDialog::Playlist(Box::new(form)), window, cx);
        self.schedule_preview(cx);
    }

    fn watch_input(&mut self, e: &Entity<InputState>, window: &mut Window, cx: &mut Context<Self>) {
        let sub = cx.subscribe_in(e, window, |this: &mut Self, _, ev: &InputEvent, _, cx| {
            if let InputEvent::Change = ev {
                this.schedule_preview(cx);
            }
        });
        self.dialog_subs.push(sub);
    }

    pub fn add_rule(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let value = input(window, cx, "", "");
        self.watch_input(&value, window, cx);
        if let Some(MusicDialog::Playlist(f)) = &mut self.dialog {
            f.rules.push(RuleRow { field: "artist".into(), op: "contains".into(), value, yes: true });
        }
        self.schedule_preview(cx);
    }

    /// The form's rules as `music_playlist_save` takes them (`pdRules`).
    pub fn form_rules(f: &PlaylistForm, cx: &gpui::App) -> Value {
        let rules: Vec<Value> = f
            .rules
            .iter()
            .map(|r| {
                let kind = RULE_FIELDS.iter().find(|x| x.0 == r.field.as_ref()).map(|x| x.2).unwrap_or("text");
                let raw = r.value.read(cx).value().to_string();
                let v = match kind {
                    "bool" => json!(r.yes),
                    "text" => json!(raw),
                    _ => json!(raw.trim().parse::<f64>().unwrap_or(0.0)),
                };
                json!({ "field": r.field.as_ref(), "op": r.op.as_ref(), "value": v })
            })
            .collect();
        let limit = f.limit.read(cx).value().trim().parse::<u64>().unwrap_or(0);
        json!({ "match": if f.any { "any" } else { "all" }, "rules": rules, "sort": f.sort.as_ref(), "limit": limit })
    }

    /// The live count, 350 ms after the last change (`pdPreview`).
    pub fn schedule_preview(&mut self, cx: &mut Context<Self>) {
        let Some(MusicDialog::Playlist(f)) = &mut self.dialog else { return };
        if !f.smart {
            return;
        }
        f.preview_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(350)).await;
            let _ = this.update(cx, |m, cx| {
                let rules = match &m.dialog {
                    Some(MusicDialog::Playlist(f)) => Self::form_rules(f, cx),
                    _ => return,
                };
                let n = m.library.music_call("music_rules_preview", json!({ "rules": rules })).ok().and_then(|r| r.get("count").and_then(Value::as_u64));
                if let Some(MusicDialog::Playlist(f)) = &mut m.dialog {
                    f.preview = n.map(|n| n as usize);
                }
                cx.notify();
            });
        }));
    }

    pub fn save_playlist(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(MusicDialog::Playlist(f)) = &self.dialog else { return };
        let name = f.name.read(cx).value().trim().to_string();
        if name.is_empty() {
            self.toast(t("Ponle un nombre a la playlist."), None, cx);
            return;
        }
        let rules = if f.smart { Self::form_rules(f, cx) } else { Value::Null };
        let p = json!({ "id": f.id.as_ref().map(|s| s.to_string()).unwrap_or_default(), "name": name, "kind": if f.smart { "smart" } else { "list" }, "rules": rules });
        match self.library.music_call("music_playlist_save", p) {
            Ok(r) => {
                let id: SharedString = r.get("id").and_then(Value::as_str).unwrap_or("").to_string().into();
                self.dialog = None;
                self.dialog_subs.clear();
                self.library.changed();
                self.select(Entry::Playlist(id), window, cx);
                self.music_load(false, window, cx);
            }
            Err(e) => self.toast(t(&e), None, cx),
        }
    }

    /// «Borrar» (a playlist): gone, «Deshacer» for 9 s.
    pub fn delete_playlist(&mut self, id: SharedString, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.library.playlists().into_iter().find(|p| p.id == id).map(|p| p.name).unwrap_or_default();
        match self.library.music_call("music_playlist_delete", json!({ "id": id.as_ref() })) {
            Ok(r) => {
                self.library.changed();
                self.select(Entry::View("songs"), window, cx);
                let pl = r.get("playlist").cloned().unwrap_or(Value::Null);
                self.toast_for(
                    bakin_core::i18n::tr_vars("Se borró la playlist «{name}» (los temas siguen en tu biblioteca).", &[("name", &name)]),
                    Some(("Deshacer", ToastAction::RestorePlaylist(pl))),
                    Some(Duration::from_secs(9)),
                    cx,
                );
            }
            Err(e) => self.toast(t(&e), None, cx),
        }
    }

    /// «Quitar de la playlist» (a normal one).
    pub fn remove_from_playlist(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Entry::Playlist(pid) = self.music.entry.clone() else { return };
        let ids = self.selected_ids();
        match self.library.music_call("music_playlist_remove", json!({ "id": pid.as_ref(), "ids": ids })) {
            Ok(r) => {
                let n = r.get("removed").and_then(Value::as_i64).unwrap_or(0);
                self.exit_selecting(cx);
                self.after_change(window, cx);
                self.toast(bakin_core::i18n::tn("{n} tema fuera de la playlist.", "{n} temas fuera de la playlist.", n, &[]), None, cx);
            }
            Err(e) => self.toast(t(&e), None, cx),
        }
    }

    /// «Limpiar títulos y artistas…»: the selection's, or the whole library's.
    pub fn open_clean(&mut self, ids: Vec<String>, window: &mut Window, cx: &mut Context<Self>) {
        let r = match self.library.music_call("music_clean_preview", json!({ "ids": ids })) {
            Ok(r) => r,
            Err(e) => {
                self.toast(t(&e), None, cx);
                return;
            }
        };
        let s = |v: &Value, k: &str| SharedString::from(v.get(k).and_then(Value::as_str).unwrap_or("").to_string());
        let rows: Vec<CleanRow> = r
            .get("items")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
            .iter()
            .map(|x| {
                let b = x.get("before").cloned().unwrap_or(Value::Null);
                let a = x.get("after").cloned().unwrap_or(Value::Null);
                let review = x.get("confidence").and_then(Value::as_str) == Some("low");
                CleanRow {
                    id: s(x, "id"),
                    before: (s(&b, "title"), s(&b, "artist"), s(&b, "album")),
                    after: (s(&a, "title"), s(&a, "artist"), s(&a, "album")),
                    why: s(x, "why"),
                    review,
                    ticked: !review,
                    year: None,
                    release: None,
                    cover: false,
                    alts: Vec::new(),
                    alt: 0,
                    mtime: x.get("mtime").and_then(Value::as_f64),
                    error: None,
                }
            })
            .collect();
        let total = r.get("total").and_then(Value::as_u64).unwrap_or(0) as usize;
        let undo = r.get("undo").and_then(|u| u.get("count")).and_then(Value::as_u64).map(|n| n as usize);
        let ids = (!ids.is_empty()).then_some(ids);
        self.open_dialog(MusicDialog::Clean { rows, total, ids, mb: CleanMb::default(), undo }, window, cx);
    }

    pub fn apply_clean(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(MusicDialog::Clean { rows, mb, .. }) = self.dialog.take() else { return };
        if mb.running {
            let _ = self.library.music_call("music_mb_cancel", json!({}));
        }
        let playing = self.mus.play.track.as_ref().map(|t| t.id.to_string()).unwrap_or_default();
        // the song playing goes too: the app leaves it for later and says so
        let changes: Vec<Value> = rows
            .iter()
            .filter(|r| r.ticked)
            .map(|r| {
                json!({ "id": r.id.as_ref(), "title": r.after.0.as_ref(), "artist": r.after.1.as_ref(), "album": r.after.2.as_ref(),
                        "year": r.year.as_ref().map(|y| y.to_string()), "release": if r.cover { r.release.as_ref().map(|x| x.to_string()) } else { None },
                        "mtime": r.mtime })
            })
            .collect();
        match self.library.music_call("music_clean_apply", json!({ "changes": changes, "playing": playing })) {
            Ok(r) => {
                let msg = r.get("message").and_then(Value::as_str).unwrap_or("").to_string();
                let done = r.get("done").and_then(Value::as_array).is_some_and(|d| !d.is_empty());
                self.after_change(window, cx);
                self.toast_for(t(&msg), done.then_some(("Deshacer", ToastAction::UndoTags)), Some(Duration::from_secs(7)), cx);
            }
            Err(e) => self.toast(t(&e), None, cx),
        }
    }

    pub fn open_dupes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let r = match self.library.music_call("music_dupes", json!({})) {
            Ok(r) => r,
            Err(e) => {
                self.toast(t(&e), None, cx);
                return;
            }
        };
        let groups: Vec<DupeGroup> = r
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .map(|g| {
                let items: Vec<Value> = g.get("items").and_then(Value::as_array).cloned().unwrap_or_default();
                let first = items.first().cloned().unwrap_or(Value::Null);
                let s = |v: &Value, k: &str| v.get(k).and_then(Value::as_str).unwrap_or("").to_string();
                let title = format!("{} · {}", s(&first, "artist"), s(&first, "title"));
                let keep = g.get("keep").and_then(Value::as_u64).unwrap_or(0) as usize;
                DupeGroup {
                    title: title.into(),
                    why: s(g, "why").into(),
                    items: items.iter().map(dupe_copy).collect(),
                    keep: keep.min(items.len().saturating_sub(1)),
                }
            })
            .collect();
        self.open_dialog(MusicDialog::Dupes { groups }, window, cx);
    }

    pub fn resolve_dupes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(MusicDialog::Dupes { groups }) = self.dialog.take() else { return };
        let mut copies = 0;
        let mut gone: Vec<String> = vec![];
        for g in &groups {
            let keep = g.items.get(g.keep).map(|x| x.id.to_string()).unwrap_or_default();
            let drop: Vec<String> = g.items.iter().map(|x| x.id.to_string()).filter(|i| *i != keep).collect();
            if let Ok(r) = self.library.music_call("music_dupes_resolve", json!({ "keep": keep, "drop": drop })) {
                copies += r.get("deleted").and_then(Value::as_i64).unwrap_or(0);
                gone.extend(drop);
            }
        }
        self.after_change(window, cx);
        let msg = format!(
            "{}{}",
            bakin_core::i18n::tn("{n} grupo resuelto", "{n} grupos resueltos", groups.len() as i64, &[]),
            bakin_core::i18n::tn(": {n} copia a la Papelera.", ": {n} copias a la Papelera.", copies, &[])
        );
        self.toast_for(msg, Some(("Deshacer", ToastAction::Restore(gone))), Some(Duration::from_secs(8)), cx);
    }

    /// «Mejorar calidad…»: the songs with a YouTube id that aren't lossless.
    pub fn open_upgrade(&mut self, ids: Vec<String>, window: &mut Window, cx: &mut Context<Self>) {
        // it queues downloads: only where this binary has the queue (else the reason, as a toast)
        if !self.library.queues("library_upgrade_audio") {
            self.toast(t(&super::music_data::engine_unavailable("library_upgrade_audio")), None, cx);
            return;
        }
        let eligible = self.mus.tracks.iter().filter(|t| ids.contains(&t.id.to_string()) && t.yt && !t.lossless).count();
        self.open_dialog(MusicDialog::Upgrade { ids, eligible, format: "opus" }, window, cx);
    }

    pub fn run_upgrade(&mut self, cx: &mut Context<Self>) {
        let Some(MusicDialog::Upgrade { ids, format, .. }) = self.dialog.take() else { return };
        match self.library.music_call("music_upgrade", json!({ "ids": ids, "format": format })) {
            Ok(r) => {
                let msg = r.get("message").and_then(Value::as_str).unwrap_or("").to_string();
                self.toast(t(&msg), None, cx);
            }
            Err(e) => self.toast(t(&e), None, cx),
        }
        self.exit_selecting(cx);
    }

    // ------------------------------------------------------------------ drawing them

    pub fn render_music_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let d = self.dialog.as_ref()?;
        let me = cx.entity();
        let close = move |m: &Entity<MainWindow>| {
            let m = m.clone();
            move |_: &mut Window, cx: &mut gpui::App| m.update(cx, |m, cx| m.close_dialog(cx))
        };
        let cancel_btn = |id: &str, tab: isize| {
            let m = me.clone();
            // every «Cancelar» of the web is a `.gm-chip-plain` (B13 final, C843)
            Chip::new(SharedString::from(id.to_string()), tab, t("Cancelar")).plain(true).on_click(move |_, _, cx| m.update(cx, |m, cx| m.close_dialog(cx)))
        };
        let tab = TAB_DIALOG;
        let el = match d {
            MusicDialog::Timer => {
                let sleep = self.mus.play.sleep;
                // `.chips.group`: one pill track, the five sharing it (B13 final: five loose chips
                // that wrapped to a second line, C779)
                let mut chips = div()
                    .relative()
                    .flex()
                    .self_start()
                    .gap(px(tokens::SP_2))
                    .p(px(tokens::SP_2))
                    .rounded(px(tokens::R_PILL))
                    .bg(color(tokens::C_FILL_2))
                    .child(div().absolute().top_0().left_0().size_full().rounded(px(tokens::R_PILL)).border_1().border_color(color(0xffffff0d)));
                for (i, (v, label)) in [("off", "Apagado"), ("15", "15 min"), ("30", "30 min"), ("60", "1 hora"), ("end", "Al terminar el tema")].into_iter().enumerate() {
                    let on = match (v, sleep) {
                        ("off", super::player::Sleep::Off) => true,
                        ("end", super::player::Sleep::End) => true,
                        _ => false,
                    };
                    let m = me.clone();
                    chips = chips.child(Chip::new(format!("timer-{v}"), tab + i as isize, t(label)).plain(true).text_size(tokens::FS_13, 32.0).selected(on).on_click(move |_, _, cx| m.update(cx, |m, cx| m.set_sleep(v, cx))));
                }
                Dialog::new("dlg-timer", t("Temporizador"))
                    .body(Label::new("dlg-timer-lead", t("La música se detiene sola.")).wrap())
                    .body(chips)
                    .body(Label::new("dlg-timer-hint", t("Para repetir un tramo del tema: clic derecho en la barra de progreso.")).wrap().muted().size(tokens::FS_12))
                    .button(Button::new("dlg-timer-done", tab + 10, t("Listo")).on_click({
                        let m = me.clone();
                        move |_, _, cx| m.update(cx, |m, cx| m.close_dialog(cx))
                    }))
                    .on_cancel(close(&me))
                    .into_any_element()
            }
            MusicDialog::Delete { text, .. } => {
                let m = me.clone();
                // `#delete-dialog { --gm-dialog-width: 30rem }`; its `<p>` at the page's 16 px (C843)
                Dialog::new("dlg-delete", t("¿Eliminar?"))
                    .width(30.0 * 16.0)
                    .body(Label::new("dlg-delete-text", text.clone()).wrap().size(tokens::FS_16))
                    .body(Label::new("dlg-delete-hint", t("Van a la Papelera de Windows: puedes recuperarlas desde «Eliminadas» en Bakin o desde la Papelera.")).wrap().muted().size(tokens::FS_12))
                    // the web's red `.gm-chip-primary.danger` (B13 final, C843)
                    .button(cancel_btn("dlg-delete-cancel", tab))
                    .button(Chip::new("dlg-delete-ok", tab + 1, t("Enviar a la Papelera")).primary(true).danger(true).on_click(move |_, w, cx| m.update(cx, |m, cx| m.confirm_delete(w, cx))))
                    .on_cancel(close(&me))
                    .into_any_element()
            }
            MusicDialog::Tags { ids, input, existing, remove } => {
                let n = ids.len();
                let mut body = div().flex().flex_col().gap(px(tokens::SP_10));
                body = body.child(Label::new("dlg-tags-meta", bakin_core::i18n::tn("{n} archivo seleccionado.", "{n} archivos seleccionados.", n as i64, &[])).muted().size(tokens::FS_12));
                body = body.child(TextField::new("dlg-tags-input", tab, t("Tags para agregar"), input));
                if !existing.is_empty() {
                    let mut chips = div().flex().flex_wrap().gap(px(tokens::SP_6));
                    for (i, tag) in existing.iter().enumerate() {
                        let on = remove.contains(tag);
                        let m = me.clone();
                        let tg = tag.clone();
                        chips = chips.child(Chip::new(format!("dlg-tags-x{i}"), tab + 1 + i as isize, if on { format!("✕ {tag}") } else { tag.to_string() }).selected(on).on_click(move |_, _, cx| {
                            m.update(cx, |m, cx| {
                                if let Some(MusicDialog::Tags { remove, .. }) = &mut m.dialog {
                                    if !remove.remove(&tg) {
                                        remove.insert(tg.clone());
                                    }
                                }
                                cx.notify();
                            })
                        }));
                    }
                    body = body.child(Label::new("dlg-tags-existing", t("Quitar de la selección")).weight(gpui::FontWeight::SEMIBOLD)).child(chips);
                }
                let m = me.clone();
                Dialog::new("dlg-tags", t("Etiquetar"))
                    .width(30.0 * 16.0)
                    .body(body)
                    .button(cancel_btn("dlg-tags-cancel", tab + 50))
                    .button(Button::new("dlg-tags-ok", tab + 51, t("Agregar")).primary(true).on_click(move |_, w, cx| m.update(cx, |m, cx| m.apply_tags(w, cx))))
                    .on_cancel(close(&me))
                    .into_any_element()
            }
            MusicDialog::AddToPlaylist { ids, input } => {
                let n = ids.len();
                let mut body = div().flex().flex_col().gap(px(tokens::SP_8));
                body = body.child(Label::new("dlg-addpl-lead", bakin_core::i18n::tn("{n} tema: elige una playlist o crea una nueva.", "{n} temas: elige una playlist o crea una nueva.", n as i64, &[])).wrap());
                for (i, p) in self.library.playlists().into_iter().filter(|p| !p.smart).enumerate() {
                    let m = me.clone();
                    let id = p.id.clone();
                    body = body.child(Chip::new(format!("dlg-addpl-{}", p.id), tab + i as isize, format!("{} · {}", p.name, p.count)).on_click(move |_, w, cx| {
                        let id = id.clone();
                        m.update(cx, |m, cx| m.add_to_playlist(Some(id), w, cx))
                    }));
                }
                let m = me.clone();
                body = body.child(
                    div()
                        .flex()
                        .gap(px(tokens::SP_8))
                        .items_center()
                        .child(div().flex_1().child(TextField::new("dlg-addpl-new", tab + 40, t("Nombre de la nueva playlist"), input)))
                        .child(Chip::new("dlg-addpl-create", tab + 41, t("Crear y agregar")).primary(true).on_click(move |_, w, cx| m.update(cx, |m, cx| m.add_to_playlist(None, w, cx)))),
                );
                Dialog::new("dlg-addpl", t("Agregar a playlist")).body(body).button(cancel_btn("dlg-addpl-cancel", tab + 50)).on_cancel(close(&me)).into_any_element()
            }
            MusicDialog::Playlist(f) => self.render_playlist_form(f, &me, window, cx),
            MusicDialog::Clean { rows, total, mb, undo, .. } => {
                let ticked = rows.iter().filter(|r| r.ticked).count();
                let mut body = div().flex().flex_col().gap(px(tokens::SP_8));
                body = body.child(Label::new("dlg-clean-lead", t("Bakin propone, tú eliges: nada cambia hasta «Aplicar». Las marcadas «revisar» no están tildadas.")).wrap().muted().size(tokens::FS_12));
                if rows.is_empty() {
                    let text = if mb.running || !mb.status.is_empty() { t("Nada que limpiar a ojo. Puedes probar «Buscar en MusicBrainz» con los temas seleccionados.") } else { t("Nada que limpiar: los títulos y artistas ya están bien.") };
                    body = body.child(Label::new("dlg-clean-empty", text).wrap());
                } else {
                    body = body.child(Label::new("dlg-clean-count", bakin_core::i18n::tr_vars("{n} de {total} tildadas", &[("n", &ticked), ("total", &rows.len())])).size(tokens::FS_12));
                    let mut list = div().id("dlg-clean-list").flex().flex_col().gap(px(tokens::SP_4)).max_h(px(320.)).overflow_y_scroll();
                    for (i, r) in rows.iter().enumerate().take(700) {
                        let m = me.clone();
                        let mut after = format!("{} — {}", r.after.1, r.after.0);
                        if !r.after.2.is_empty() && r.after.2 != r.before.2 {
                            after += &format!(" · {}", r.after.2);
                        }
                        if let Some(y) = &r.year {
                            after += &format!(" · {y}");
                        }
                        let before = format!("{} — {}", r.before.1, r.before.0);
                        let line = format!("{before}  →  {after}");
                        // «antes → después» on two lines that wrap: the result is what's decided
                        // here, and one line was cut on the right (C913)
                        let check = Check::new(format!("dlg-clean-{i}"), tab + i as isize, line, if r.ticked { CheckState::On } else { CheckState::Off }).on_change(move |st, _, cx| {
                            m.update(cx, |m, cx| {
                                if let Some(MusicDialog::Clean { rows, .. }) = &mut m.dialog {
                                    rows[i].ticked = st == CheckState::On;
                                }
                                m.music_publish();
                                cx.notify();
                            })
                        });
                        let text = div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w(px(0.))
                            .gap(px(tokens::SP_2))
                            .child(Label::new(format!("dlg-clean-{i}-before"), before).wrap().muted().size(tokens::FS_12))
                            .child(Label::new(format!("dlg-clean-{i}-after"), format!("→ {after}")).wrap().size(tokens::FS_13));
                        let mut row = div().flex().flex_wrap().items_center().gap(px(tokens::SP_8));
                        if !r.alts.is_empty() {
                            row = row.child(Label::new(format!("dlg-clean-mb{i}"), if r.cover { t("MusicBrainz · con la portada oficial") } else { SharedString::from("MusicBrainz") }).muted().size(tokens::FS_12));
                        }
                        if r.alts.len() > 1 {
                            let m = me.clone();
                            row = row.child(
                                Chip::new(format!("dlg-clean-alt{i}"), tab + 1000 + i as isize, bakin_core::i18n::tr_vars("Otra opción ({n} de {total})", &[("n", &(r.alt + 1)), ("total", &r.alts.len())]))
                                    .on_click(move |_, _, cx| m.update(cx, |m, cx| m.clean_next_alt(i, cx))),
                            );
                        }
                        if r.review {
                            row = row.child(Label::new(format!("dlg-clean-rev{i}"), t("revisar")).size(tokens::FS_12));
                        }
                        if let Some(e) = &r.error {
                            row = row.child(Label::new(format!("dlg-clean-err{i}"), t(e)).muted().size(tokens::FS_12));
                        }
                        // «revisar» and MusicBrainz's chips under their own row
                        list = list.child(
                            div()
                                .flex()
                                .items_start()
                                .gap(px(tokens::SP_8))
                                .py(px(tokens::SP_4))
                                .child(div().pt(px(2.)).child(check))
                                .child(div().flex().flex_col().flex_1().min_w(px(0.)).gap(px(tokens::SP_4)).child(text).child(row)),
                        );
                    }
                    body = body.child(list);
                }
                body = body.child(self.render_clean_mb(mb, &me, tab + 710));
                let _ = total;
                let m = me.clone();
                let mut dlg = Dialog::new("dlg-clean", t("Limpiar títulos y artistas"))
                    .body(body)
                    .button(Button::new("dlg-clean-close", tab + 700, t("Cerrar")).on_click({
                        let m = me.clone();
                        move |_, _, cx| m.update(cx, |m, cx| m.close_clean(cx))
                    }));
                if let Some(n) = undo {
                    let m = me.clone();
                    dlg = dlg.button(Button::new("dlg-clean-undo", tab + 702, bakin_core::i18n::tr_vars("Deshacer lo último ({count})", &[("count", n)])).on_click(move |_, w, cx| m.update(cx, |m, cx| m.clean_undo(w, cx))));
                }
                dlg
                    .button(
                        Button::new("dlg-clean-apply", tab + 701, bakin_core::i18n::tr_vars("Aplicar ({n})", &[("n", &ticked)]))
                            .primary(true)
                            .disabled(ticked == 0)
                            .on_click(move |_, w, cx| m.update(cx, |m, cx| m.apply_clean(w, cx))),
                    )
                    .on_cancel({
                        let m = me.clone();
                        move |_, cx| m.update(cx, |m, cx| m.close_clean(cx))
                    })
                    .into_any_element()
            }
            MusicDialog::Dupes { groups } => {
                let mut body = div().flex().flex_col().gap(px(tokens::SP_8));
                let lead: SharedString = if groups.is_empty() {
                    t("No hay temas repetidos.")
                } else {
                    bakin_core::i18n::tn(
                        "{n} grupo de temas repetidos. En cada uno queda el marcado (el de mejor calidad, y entre iguales el de la carpeta de Bakin); los demás van a la Papelera, y sus reproducciones, favorita y playlists pasan al que queda. Se puede deshacer.",
                        "{n} grupos de temas repetidos, todos en la lista de abajo. En cada uno queda el marcado (el de mejor calidad, y entre iguales el de la carpeta de Bakin); los demás van a la Papelera, y sus reproducciones, favorita y playlists pasan al que queda. Se puede deshacer.",
                        groups.len() as i64,
                        &[],
                    )
                    .into()
                };
                body = body.child(Label::new("dlg-dupes-lead", lead).wrap().muted().size(tokens::FS_12));
                // every group, numbered, each copy with what tells it apart and whether it stays (C912)
                let n = groups.len();
                let mut list = div().id("dlg-dupes-list").flex().flex_col().gap(px(tokens::SP_12)).max_h(px(420.)).overflow_y_scroll();
                let mut k = 0;
                for (gi, g) in groups.iter().enumerate() {
                    let head = format!("{} · {}", bakin_core::i18n::tr_vars("{i} de {n}", &[("i", &(gi + 1)), ("n", &n)]), g.title);
                    let mut col = div().flex().flex_col().gap(px(tokens::SP_4)).child(Label::new(format!("dlg-dupes-g{gi}"), head).weight(gpui::FontWeight::SEMIBOLD));
                    for (ii, c) in g.items.iter().enumerate() {
                        let m = me.clone();
                        let stays = g.keep == ii;
                        let check = Check::new(format!("dlg-dupes-{gi}-{ii}"), tab + k, c.name.clone(), if stays { CheckState::On } else { CheckState::Off }).on_change(move |_, _, cx| {
                            m.update(cx, |m, cx| {
                                if let Some(MusicDialog::Dupes { groups }) = &mut m.dialog {
                                    groups[gi].keep = ii;
                                }
                                cx.notify();
                            })
                        });
                        let fate = if stays { t("Queda") } else { t("A la Papelera") };
                        col = col.child(
                            div()
                                .flex()
                                .items_start()
                                .gap(px(tokens::SP_8))
                                .child(div().pt(px(2.)).child(check))
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .flex_1()
                                        .min_w(px(0.))
                                        .child(Label::new(format!("dlg-dupes-{gi}-{ii}-name"), c.name.clone()).wrap().size(tokens::FS_13))
                                        .child(Label::new(format!("dlg-dupes-{gi}-{ii}-info"), format!("{fate} · {}", c.detail)).wrap().muted().size(tokens::FS_12)),
                                ),
                        );
                        k += 1;
                    }
                    list = list.child(col);
                }
                body = body.child(list);
                let m = me.clone();
                Dialog::new("dlg-dupes", t("Duplicados"))
                    .body(body)
                    .button(Button::new("dlg-dupes-close", tab + 900, t("Cerrar")).on_click({
                        let m = me.clone();
                        move |_, _, cx| m.update(cx, |m, cx| m.close_dialog(cx))
                    }))
                    .button(Button::new("dlg-dupes-apply", tab + 901, t("Dejar uno de cada grupo")).primary(true).disabled(groups.is_empty()).on_click(move |_, w, cx| m.update(cx, |m, cx| m.resolve_dupes(w, cx))))
                    .on_cancel(close(&me))
                    .into_any_element()
            }
            MusicDialog::Upgrade { ids, eligible, format } => {
                let lead = format!(
                    "{}{}{}",
                    bakin_core::i18n::tn("{n} seleccionado", "{n} seleccionados", ids.len() as i64, &[]),
                    bakin_core::i18n::tn("; {n} tiene su ID de YouTube", "; {n} tienen su ID de YouTube", *eligible as i64, &[]),
                    if *eligible < ids.len() { t(" (los demás se saltean: sin ID o ya sin pérdida).") } else { ".".into() }
                );
                let mut chips = div().flex().gap(px(tokens::SP_8));
                for (i, (v, label)) in [("opus", "OPUS"), ("best", "Original"), ("m4a", "M4A"), ("mp3", "MP3")].into_iter().enumerate() {
                    let m = me.clone();
                    chips = chips.child(Chip::new(format!("dlg-upgrade-{v}"), tab + i as isize, t(label)).selected(*format == v).on_click(move |_, _, cx| {
                        m.update(cx, |m, cx| {
                            if let Some(MusicDialog::Upgrade { format, .. }) = &mut m.dialog {
                                *format = v;
                            }
                            cx.notify();
                        })
                    }));
                }
                let m = me.clone();
                Dialog::new("dlg-upgrade", t("Mejorar calidad"))
                    .body(Label::new("dlg-upgrade-lead", lead).wrap())
                    .body(Label::new("dlg-upgrade-as", t("Bajar de nuevo como")).weight(gpui::FontWeight::SEMIBOLD))
                    .body(chips)
                    .body(Label::new("dlg-upgrade-hint", t("Cada tema se baja otra vez desde su video de YouTube (el ID está en el nombre o en sus etiquetas), con el mismo nombre y en la misma carpeta. Recién cuando el nuevo está guardado, el anterior va a la Papelera de Windows (aparece en «Eliminadas»); si el video ya no existe, tu archivo se queda como está. Favoritas y tags pasan al archivo nuevo.")).wrap().muted().size(tokens::FS_12))
                    .button(cancel_btn("dlg-upgrade-cancel", tab + 10))
                    .button(Button::new("dlg-upgrade-go", tab + 11, t("Mejorar")).primary(true).on_click(move |_, _, cx| m.update(cx, |m, cx| m.run_upgrade(cx))))
                    .on_cancel(close(&me))
                    .into_any_element()
            }
            MusicDialog::Ask { id, title, text, ok, then } => {
                let m = me.clone();
                let cancel_id = format!("{id}-cancel");
                // what can't be undone says so in red («Vaciar», QA C1024)
                let danger = matches!(then, super::music_more::AskThen::TrashEmpty { .. });
                Dialog::new(*id, title.clone())
                    .body(if danger { Label::new(SharedString::from(format!("{id}-text")), text.clone()).wrap() } else { Label::new(SharedString::from(format!("{id}-text")), text.clone()) })
                    .button(cancel_btn(&cancel_id, tab))
                    .button(Button::new(SharedString::from(format!("{id}-ok")), tab + 1, ok.clone()).primary(true).danger(danger).on_click(move |_, w, cx| m.update(cx, |m, cx| m.ask_ok(w, cx))))
                    .on_cancel(close(&me))
                    .into_any_element()
            }
        };
        Some(el)
    }

    fn render_playlist_form(&self, f: &PlaylistForm, me: &Entity<MainWindow>, _window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let tab = TAB_DIALOG;
        let title: SharedString = match &f.id {
            Some(_) => bakin_core::i18n::tr_vars("Editar «{name}»", &[("name", &f.name.read(cx).value())]).into(),
            None => t("Nueva playlist"),
        };
        let editing = f.id.is_some();
        let mut body = div().flex().flex_col().gap(px(tokens::SP_10));
        body = body.child(Label::new("pd-name-label", t("Nombre")).size(tokens::FS_12)).child(TextField::new("pd-name", tab, t("Nombre"), &f.name));
        let kind = |smart: bool, id: &'static str, label: &str, i: isize| {
            let m = me.clone();
            Chip::new(id, tab + i, t(label)).plain(true).grow(true).text_size(tokens::FS_13, 32.0).selected(f.smart == smart).disabled(editing).on_click(move |_, _, cx| {
                m.update(cx, |m, cx| {
                    if let Some(MusicDialog::Playlist(f)) = &mut m.dialog {
                        f.smart = smart;
                    }
                    m.schedule_preview(cx);
                    cx.notify();
                })
            })
        };
        // `#pd-kind.chips.group`: one pill track across the dialog, the two kinds sharing it (B13 final)
        let track = div()
            .relative()
            .flex()
            .gap(px(tokens::SP_2))
            .p(px(tokens::SP_2))
            .rounded(px(tokens::R_PILL))
            .bg(color(tokens::C_FILL_2))
            .child(div().absolute().top_0().left_0().size_full().rounded(px(tokens::R_PILL)).border_1().border_color(color(0xffffff0d)));
        body = body.child(track.child(kind(false, "pd-kind-list", "Normal", 1)).child(kind(true, "pd-kind-smart", "Inteligente (por reglas)", 2)));
        if !f.smart {
            body = body.child(Label::new("pd-list-hint", t("Guarda los temas que le agregues, en ese orden: selecciona temas en la biblioteca y usa «Agregar a playlist…».")).wrap().muted().size(tokens::FS_12));
        } else {
            let matcher = |any: bool, id: &'static str, label: &str, i: isize| {
                let m = me.clone();
                Chip::new(id, tab + i, t(label)).selected(f.any == any).on_click(move |_, _, cx| {
                    m.update(cx, |m, cx| {
                        if let Some(MusicDialog::Playlist(f)) = &mut m.dialog {
                            f.any = any;
                        }
                        m.schedule_preview(cx);
                        cx.notify();
                    })
                })
            };
            body = body.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(tokens::SP_8))
                    .child(Label::new("pd-sentence-a", t("Temas que cumplan")))
                    .child(matcher(false, "pd-match-all", "todas", 3))
                    .child(matcher(true, "pd-match-any", "alguna", 4))
                    .child(Label::new("pd-sentence-b", t("las reglas"))),
            );
            for (i, r) in f.rules.iter().enumerate() {
                let base = tab + 10 + i as isize * 5;
                let kind = RULE_FIELDS.iter().find(|x| x.0 == r.field.as_ref()).map(|x| x.2).unwrap_or("text");
                let mut fs = Select::new(format!("pd-rule{i}-field"), base, t("Campo")).value(r.field.clone());
                for (k, label, _) in RULE_FIELDS {
                    fs = fs.option(k, t(label));
                }
                let m = me.clone();
                let fs = fs.on_change(move |v, _, cx| {
                    let v = v.clone();
                    m.update(cx, |m, cx| {
                        if let Some(MusicDialog::Playlist(f)) = &mut m.dialog {
                            let kind = RULE_FIELDS.iter().find(|x| x.0 == v.as_ref()).map(|x| x.2).unwrap_or("text");
                            f.rules[i].field = v;
                            f.rules[i].op = rule_ops(kind)[0].0.into();
                        }
                        m.schedule_preview(cx);
                        cx.notify();
                    })
                });
                let mut os = Select::new(format!("pd-rule{i}-op"), base + 1, t("Condición")).value(r.op.clone());
                for (k, label) in rule_ops(kind) {
                    os = os.option(*k, t(label));
                }
                let m = me.clone();
                let os = os.on_change(move |v, _, cx| {
                    let v = v.clone();
                    m.update(cx, |m, cx| {
                        if let Some(MusicDialog::Playlist(f)) = &mut m.dialog {
                            f.rules[i].op = v;
                        }
                        m.schedule_preview(cx);
                        cx.notify();
                    })
                });
                let value: AnyElement = if kind == "bool" {
                    let m = me.clone();
                    Select::new(format!("pd-rule{i}-value"), base + 2, t("Valor"))
                        .option("true", t("sí"))
                        .option("false", t("no"))
                        .value(if r.yes { "true" } else { "false" })
                        .on_change(move |v, _, cx| {
                            let yes = v.as_ref() == "true";
                            m.update(cx, |m, cx| {
                                if let Some(MusicDialog::Playlist(f)) = &mut m.dialog {
                                    f.rules[i].yes = yes;
                                }
                                m.schedule_preview(cx);
                                cx.notify();
                            })
                        })
                        .into_any_element()
                } else {
                    TextField::new(format!("pd-rule{i}-value"), base + 2, t("Valor"), &r.value).into_any_element()
                };
                let m = me.clone();
                let drop = Chip::new(format!("pd-rule{i}-drop"), base + 3, "✕").on_click(move |_, _, cx| {
                    m.update(cx, |m, cx| {
                        if let Some(MusicDialog::Playlist(f)) = &mut m.dialog {
                            if i < f.rules.len() {
                                f.rules.remove(i);
                            }
                        }
                        m.schedule_preview(cx);
                        cx.notify();
                    })
                });
                body = body.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(tokens::SP_6))
                        .child(div().w(px(150.)).child(fs))
                        .child(div().w(px(150.)).child(os))
                        .child(div().flex_1().min_w(px(60.)).child(value))
                        .child(drop),
                );
            }
            let m = me.clone();
            body = body.child(Chip::new("pd-add-rule", tab + 200, t("+ Agregar regla")).on_click(move |_, w, cx| m.update(cx, |m, cx| m.add_rule(w, cx))));
            let mut sort = Select::new("pd-sort", tab + 201, t("Orden")).value(f.sort.clone());
            for (k, label) in RULE_SORTS {
                sort = sort.option(k, t(label));
            }
            let m = me.clone();
            let sort = sort.on_change(move |v, _, cx| {
                let v = v.clone();
                m.update(cx, |m, cx| {
                    if let Some(MusicDialog::Playlist(f)) = &mut m.dialog {
                        f.sort = v;
                    }
                    m.schedule_preview(cx);
                    cx.notify();
                })
            });
            body = body.child(
                div()
                    .flex()
                    .gap(px(tokens::SP_12))
                    .child(div().flex_1().flex().flex_col().gap(px(tokens::SP_4)).child(Label::new("pd-sort-label", t("Orden")).size(tokens::FS_12)).child(sort))
                    .child(
                        div()
                            .flex_1()
                            .flex()
                            .flex_col()
                            .gap(px(tokens::SP_4))
                            .child(Label::new("pd-limit-label", format!("{} {}", t("Máximo de temas"), t("0 = todos"))).size(tokens::FS_12))
                            .child(TextField::new("pd-limit", tab + 202, t("Máximo de temas"), &f.limit)),
                    ),
            );
            if let Some(n) = f.preview {
                body = body.child(
                    Label::new("pd-preview", bakin_core::i18n::tn("{n} tema cumple las reglas ahora.", "{n} temas cumplen las reglas ahora.", n as i64, &[]))
                        .muted()
                        .size(tokens::FS_12),
                );
            }
        }
        let m = me.clone();
        let c = me.clone();
        // `#playlist-dialog { --gm-dialog-width: 40rem; }`: the rules need the room (B13 final, C777)
        Dialog::new("dlg-playlist", title)
            .width(40.0 * 16.0)
            .body(div().id("dlg-playlist-body").max_h(px(520.)).overflow_y_scroll().text_color(color(tokens::GM_INK)).child(body))
            .button(Button::new("pd-cancel", tab + 300, t("Cancelar")).on_click(move |_, _, cx| c.update(cx, |m, cx| m.close_dialog(cx))))
            .button(Button::new("pd-save", tab + 301, t("Guardar")).primary(true).on_click(move |_, w, cx| m.update(cx, |m, cx| m.save_playlist(w, cx))))
            .on_cancel({
                let m = me.clone();
                move |_, cx| m.update(cx, |m, cx| m.close_dialog(cx))
            })
            .into_any_element()
    }

    /// Esc and the screen's keys know a dialog is open.
    pub fn music_dialog_open(&self) -> bool {
        self.dialog.is_some()
    }

    /// Kind of the list (for the dialogs that only make sense on songs).
    pub fn songs_on_screen(&self) -> bool {
        self.music_kind() == Kind::Songs
    }
}
