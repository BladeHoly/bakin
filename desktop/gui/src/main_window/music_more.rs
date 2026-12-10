//! Música's last pieces of α4 (PLAN-1.0 §5.5, QA C250–C254): «Eliminadas» (`loadTrash`: restore,
//! «Quitar de la lista», «Volver a bajar» through the queue when this binary has one, else
//! disabled with its reason), ↻ «Volver a leer la biblioteca», mirror folders («Carpeta espejo…» /
//! «Espejo ✓» with its menu, `ask`s and `mirror_done` toasts) and keep-alive (`syncKeepAlive`).
//!
//! Everything goes through `Library::music_call` with the engine's method names; the sample
//! library answers in memory, the real one (`app/src/library.rs`) with the index and the music
//! core (a mirror sync runs on its own thread and is polled while it runs).

use std::rc::Rc;
use std::time::Duration;

use gpui::{div, prelude::*, px, AnyElement, Context, SharedString, Window};
use serde_json::{json, Value};

use super::data::Trashed;
use super::music::MusicMenu;
use super::music_dialogs::MusicDialog;
use super::music_view::TAB_LIST;
use super::{t, MainWindow};
use crate::bakin::icon;
use crate::components::{Check, CheckState, Chip, EmptyState, IconKind, Label};
use crate::registry::{self, Meta, Role};
use crate::{color, tokens};

/// `close` (ui-state.json): Configuración › General › «Al cerrar la ventana» (QA C1011). It
/// replaces α's «Seguir con la ventana cerrada» (`background`), which is no longer read: every
/// Bakin, new or not, starts on «Ir a la bandeja» (the user's call, 2026-12-09).
pub const PREF_CLOSE: &str = "close";

/// What the window's ✕ does (QA C1011).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CloseChoice {
    /// «Ir a la bandeja»: always (the default).
    Tray,
    /// «Solo si suena música»: α1.0.0·10's behaviour (a rotating wallpaper also keeps it).
    WhileMusic,
    /// «Cerrar Bakin»: always quits.
    Quit,
}

impl CloseChoice {
    pub const ALL: [CloseChoice; 3] = [CloseChoice::Tray, CloseChoice::WhileMusic, CloseChoice::Quit];
    /// The saved value; anything else (nothing saved, an old Bakin) is «Ir a la bandeja».
    pub fn parse(v: Option<&str>) -> CloseChoice {
        match v {
            Some("music") => CloseChoice::WhileMusic,
            Some("quit") => CloseChoice::Quit,
            _ => CloseChoice::Tray,
        }
    }
    pub fn key(self) -> &'static str {
        match self {
            CloseChoice::Tray => "tray",
            CloseChoice::WhileMusic => "music",
            CloseChoice::Quit => "quit",
        }
    }
    /// The option's text in Configuración (Spanish: the key of `t()`).
    pub fn label(self) -> &'static str {
        match self {
            CloseChoice::Tray => "Ir a la bandeja",
            CloseChoice::WhileMusic => "Solo si suena música",
            CloseChoice::Quit => "Cerrar Bakin",
        }
    }
}

/// What closing the window does now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OnClose {
    /// Hidden, Bakin in the tray.
    Tray,
    /// No tray icon (it couldn't be made): minimized instead, Bakin going.
    Minimize,
    /// Bakin ends.
    Quit,
}

/// The rule (tested apart from the window): the choice, whether music plays, whether a monitor
/// rotates its wallpaper and whether there is a tray icon.
pub fn on_close(choice: CloseChoice, playing: bool, rotating: bool, has_tray: bool) -> OnClose {
    let keep = match choice {
        CloseChoice::Tray => true,
        // C391: a rotating monitor also kept Bakin, but only in the tray
        CloseChoice::WhileMusic => playing || (rotating && has_tray),
        CloseChoice::Quit => false,
    };
    match (keep, has_tray) {
        (false, _) => OnClose::Quit,
        (true, true) => OnClose::Tray,
        (true, false) => OnClose::Minimize,
    }
}

/// What a [`MusicDialog::Ask`]'s «ok» does.
#[derive(Clone, Debug, PartialEq)]
pub enum AskThen {
    /// «Usarla»: take a folder that already has things in it as the playlist's mirror.
    MirrorAdopt { pid: SharedString, folder: String },
    /// «Sacarlos»: the mirror may remove what left the playlist (to the Recycle Bin).
    MirrorRemove { pid: SharedString },
    /// «Buscar»: turn on «Buscar letras en LRCLIB» and look for the song playing.
    EnableLyrics,
    /// «Vaciar» Eliminadas: these deleted for good (QA C1024).
    TrashEmpty { ids: Vec<String> },
}

/// `library_deleted`'s songs (`res.items` filtered to audio), as «Eliminadas» shows them.
pub fn trash_of(v: &Value) -> Vec<Trashed> {
    trash_where(v, true)
}

/// The same for Música (`music`) or for Imágenes (everything that isn't a song).
pub fn trash_where(v: &Value, music: bool) -> Vec<Trashed> {
    let items = v.get("items").and_then(Value::as_array).cloned().unwrap_or_default();
    items
        .iter()
        .filter(|d| (d.get("kind").and_then(Value::as_str) == Some("audio")) == music)
        .map(|d| {
            let s = |k: &str| d.get(k).and_then(Value::as_str).unwrap_or("").to_string();
            let in_bin = d.get("in_recycle_bin").and_then(Value::as_bool).unwrap_or(false);
            let when = iso_secs(&s("deleted_at")).map(when_text).unwrap_or_default();
            let size = d.get("size").and_then(Value::as_f64).filter(|b| *b > 0.0).map(|b| format!(" · {}", bytes_text(b))).unwrap_or_default();
            let gone = if in_bin { String::new() } else { t(" · ya no está en la Papelera de Windows").to_string() };
            Trashed {
                id: s("id").into(),
                name: s("name").into(),
                meta: format!("{} · {when}{size}{gone}", s("collection")).into(),
                in_bin,
                yt: !s("yt_id").is_empty(),
            }
        })
        .collect()
}

/// «2026-11-09T12:34:56Z» (or Python's «…+00:00», with fractions) → unix seconds.
pub fn iso_secs(s: &str) -> Option<f64> {
    let b = s.as_bytes();
    if b.len() < 19 || b[4] != b'-' || b[10] != b'T' {
        return None;
    }
    let n = |a: usize, z: usize| s.get(a..z)?.parse::<i64>().ok();
    let (y, m, d, hh, mm, ss) = (n(0, 4)?, n(5, 7)?, n(8, 10)?, n(11, 13)?, n(14, 16)?, n(17, 19)?);
    // days from civil (Howard Hinnant's algorithm)
    let y2 = if m <= 2 { y - 1 } else { y };
    let era = y2.div_euclid(400);
    let yoe = y2 - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    Some((days * 86_400 + hh * 3600 + mm * 60 + ss) as f64)
}

/// `toLocaleString(LOCALE, {dateStyle: 'medium', timeStyle: 'short'})`: «9 nov 2026, 14:05».
fn when_text(at: f64) -> String {
    format!("{}, {}", super::music::date_text(at), super::music::hhmm(at))
}

/// `fmtBytes`.
pub fn bytes_text(b: f64) -> String {
    if b >= 1_073_741_824.0 {
        format!("{:.1} GB", b / 1_073_741_824.0)
    } else if b >= 1_048_576.0 {
        format!("{:.1} MB", b / 1_048_576.0)
    } else {
        format!("{} KB", (b / 1024.0).round().max(1.0))
    }
}

impl MainWindow {
    // ------------------------------------------------------------------ Eliminadas

    pub fn load_trash(&mut self) {
        self.mus.trash = Rc::new(self.library.music_call("library_deleted", json!({})).map(|v| trash_of(&v)).unwrap_or_default());
        // item 0 is the hint, then a row per song (C917)
        let n = self.mus.trash.len();
        let top = self.mus.trash_list.logical_scroll_top();
        self.mus.trash_list.reset(if n == 0 { 0 } else { n + 1 });
        if top.item_ix <= n {
            self.mus.trash_list.scroll_to(top);
        }
    }

    pub fn trash_restore(&mut self, id: SharedString, window: &mut Window, cx: &mut Context<Self>) {
        self.trash_restore_many(vec![id.to_string()], window, cx);
    }

    /// «Restaurar»: these back from the Recycle Bin (one, or the ones selected).
    pub fn trash_restore_many(&mut self, ids: Vec<String>, window: &mut Window, cx: &mut Context<Self>) {
        let n = ids.len();
        match self.library.music_call("library_restore", json!({ "ids": ids })) {
            Ok(r) => {
                let msg = r.get("message").and_then(Value::as_str).unwrap_or("").to_string();
                self.mus.selected.clear();
                self.mus.selecting = false;
                self.did(if n == 1 { format!("restaura {}", ids[0]) } else { format!("restaura {n}") });
                self.after_change(window, cx);
                if !msg.is_empty() {
                    self.toast_for(t(&msg), None, Some(Duration::from_secs(6)), cx);
                }
            }
            Err(e) => self.toast(t(&e), None, cx),
        }
    }

    /// «Quitar de la lista»: out of «Eliminadas» (the file stays where it is).
    pub fn trash_forget(&mut self, id: SharedString, window: &mut Window, cx: &mut Context<Self>) {
        self.trash_forget_many(vec![id.to_string()], window, cx);
    }

    /// «Quitar de la lista» for one or for the ones selected (QA C1024: they used to go one by one).
    pub fn trash_forget_many(&mut self, ids: Vec<String>, window: &mut Window, cx: &mut Context<Self>) {
        let n = ids.len();
        match self.library.music_call("library_forget", json!({ "ids": ids, "redownload": false })) {
            Ok(_) => {
                self.mus.selected.clear();
                self.mus.selecting = false;
                self.did(if n == 1 { format!("olvida {}", ids[0]) } else { format!("olvida {n}") });
                self.after_change(window, cx);
            }
            Err(e) => self.toast(t(&e), None, cx),
        }
    }

    /// The trash's row tick: in or out of the selection.
    pub fn trash_toggle(&mut self, id: SharedString, cx: &mut Context<Self>) {
        if !self.mus.selected.remove(&id) {
            self.mus.selected.insert(id);
        }
        self.mus.selecting = !self.mus.selected.is_empty();
        self.music_publish();
        cx.notify();
    }

    /// «Vaciar» (QA C1024): asks first, saying how many and that it can't be undone.
    pub fn ask_trash_empty(&mut self, cx: &mut Context<Self>) {
        let ids: Vec<String> = self.mus.trash.iter().map(|d| d.id.to_string()).collect();
        if ids.is_empty() {
            return;
        }
        let n = ids.len() as i64;
        let text = bakin_core::i18n::tn(
            "El tema que queda en la Papelera de Windows se borra para siempre. No se puede deshacer.",
            "Los {n} temas que quedan en la Papelera de Windows se borran para siempre. No se puede deshacer.",
            n,
            &[],
        );
        self.ask("dlg-trash-empty", t("¿Vaciar Eliminadas?"), text.into(), t("Vaciar"), AskThen::TrashEmpty { ids }, cx);
    }

    /// «Vaciar»'s «ok»: out of the Recycle Bin for good, and out of the list.
    fn trash_empty(&mut self, ids: Vec<String>, window: &mut Window, cx: &mut Context<Self>) {
        match self.library.music_call("library_purge", json!({ "ids": ids })) {
            Ok(r) => {
                let n = r.get("purged").and_then(Value::as_i64).unwrap_or(0);
                self.mus.selected.clear();
                self.mus.selecting = false;
                self.did(format!("vacía Eliminadas ({n})"));
                self.after_change(window, cx);
                let failed = r.get("failed").and_then(Value::as_array).map(|a| a.len()).unwrap_or(0);
                let mut msg = bakin_core::i18n::tn("1 tema borrado para siempre.", "{n} temas borrados para siempre.", n, &[]);
                if failed > 0 {
                    msg = format!("{msg} {}", bakin_core::i18n::tn("1 no se pudo borrar.", "{n} no se pudieron borrar.", failed as i64, &[]));
                }
                self.toast_for(SharedString::from(msg), None, Some(Duration::from_secs(6)), cx);
            }
            Err(e) => self.toast(t(&e), None, cx),
        }
    }

    /// «Volver a bajar»: queued (only where this binary has the queue).
    pub fn trash_redownload(&mut self, id: SharedString, window: &mut Window, cx: &mut Context<Self>) {
        match self.library.music_call("library_redownload", json!({ "ids": [id.as_ref()] })) {
            Ok(r) if r.get("ok").and_then(Value::as_bool) == Some(false) => {
                let e = r.get("error").and_then(Value::as_str).unwrap_or("").to_string();
                self.toast_for(t(&e), None, Some(Duration::from_secs(6)), cx);
            }
            Ok(r) => {
                let refused = r.get("refused").and_then(Value::as_array).and_then(|a| a.first()).and_then(Value::as_str).map(str::to_string);
                match refused {
                    Some(why) => self.toast_for(t(&why), None, Some(Duration::from_secs(7)), cx),
                    None => self.toast_for(t("En cola para bajar de nuevo."), None, Some(Duration::from_secs(6)), cx),
                }
                self.after_change(window, cx);
            }
            Err(e) => self.toast(t(&e), None, cx),
        }
    }

    /// Why «Volver a bajar» can't be used here, if it can't.
    pub fn redownload_blocked(&self) -> Option<SharedString> {
        (!self.library.queues("library_redownload")).then(|| t("El motor no está disponible."))
    }

    /// «Eliminadas» of Música: the hint, then a row per song with its chips, drawn virtually
    /// (only the rows on screen are built: C917).
    pub fn render_trash(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let items = self.mus.trash.clone();
        if items.is_empty() {
            return div()
                .flex_1()
                .child(EmptyState::new("lib-empty", t("No hay nada eliminado")).in_card().art(IconKind::Music).text(t("Lo que elimines desde la biblioteca aparecerá aquí para poder recuperarlo.")))
                .into_any_element();
        }
        let blocked = self.redownload_blocked();
        let me = cx.entity();
        let selected = Rc::new(self.mus.selected.clone());
        let _ = window;
        let el = gpui::list(self.mus.trash_list.clone(), move |ix, _window, _cx| {
            if ix == 0 {
                return div().pb(px(tokens::SP_12)).child(Label::new("trash-hint", t("Están en la Papelera de Windows.")).muted().size(tokens::FS_13)).into_any_element();
            }
            let i = ix - 1;
            let Some(d) = items.get(i) else { return div().into_any_element() };
            let rid: SharedString = format!("trash-{i}").into();
            let tab = TAB_LIST + 10 + 4 * i as isize;
            let (a, b, c, e) = (me.clone(), me.clone(), me.clone(), me.clone());
            let (i1, i2, i3, i4) = (d.id.clone(), d.id.clone(), d.id.clone(), d.id.clone());
            // the row's tick (QA C1024): several at once, «Restaurar» or «Quitar de la lista» above
            let on = selected.contains(&d.id);
            let tick = Check::new(format!("{rid}-check"), tab, bakin_core::i18n::tr_vars("Elegir {name}", &[("name", &d.name)]), if on { CheckState::On } else { CheckState::Off })
                .on_change(move |_, _, cx| {
                    let id = i4.clone();
                    e.update(cx, |m, cx| m.trash_toggle(id, cx))
                });
            let tab = tab + 1;
            let mut chips = div().flex().flex_none().gap(px(tokens::SP_6)).child(
                Chip::new(format!("{rid}-restore"), tab, t("Restaurar"))
                    .title(t("La devuelve a su lugar desde la Papelera de Windows"))
                    .disabled(!d.in_bin)
                    .on_click(move |_, w, cx| {
                        let id = i1.clone();
                        a.update(cx, |m, cx| m.trash_restore(id, w, cx))
                    }),
            );
            if d.yt {
                chips = chips.child(
                    Chip::new(format!("{rid}-redownload"), tab + 1, t("Volver a bajar"))
                        .title(blocked.clone().unwrap_or_else(|| t("La baja de nuevo de YouTube, a su carpeta y con su nombre")))
                        .disabled(blocked.is_some())
                        .plain(d.in_bin)
                        .on_click(move |_, w, cx| {
                            let id = i2.clone();
                            b.update(cx, |m, cx| m.trash_redownload(id, w, cx))
                        }),
                );
            }
            chips = chips.child(Chip::new(format!("{rid}-forget"), tab + 2, t("Quitar de la lista")).plain(true).title(t("Deja de mostrarla aquí")).on_click(move |_, w, cx| {
                let id = i3.clone();
                c.update(cx, |m, cx| m.trash_forget(id, w, cx))
            }));
            div().pb(px(tokens::SP_8)).child(
                div()
                    .id(rid.clone())
                    .flex()
                    .items_center()
                    .gap(px(tokens::SP_12))
                    .px(px(tokens::SP_12))
                    .py(px(tokens::SP_8))
                    .rounded(px(tokens::R_16))
                    .bg(color(if on { tokens::C_FILL_3 } else { tokens::C_FILL_2 }))
                    .child(div().flex().flex_none().child(tick))
                    .child(div().flex().flex_none().w(px(36.)).justify_center().child(icon(crate::bakin::icons::AUDIO, 26.0, tokens::GM_INK_MUTED)))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(tokens::SP_2))
                            .flex_1()
                            .min_w(px(0.))
                            .child(div().overflow_hidden().whitespace_nowrap().text_ellipsis().font_weight(gpui::FontWeight::SEMIBOLD).child(d.name.clone()))
                            .child(div().overflow_hidden().whitespace_nowrap().text_ellipsis().text_size(px(tokens::FS_12)).text_color(color(tokens::GM_INK_MUTED)).child(d.meta.clone())),
                    )
                    .child(chips)
                    .child(registry::overlay(Meta::new(rid, Role::Region).label(d.name.clone()))),
            )
            .into_any_element()
        })
        .size_full();
        div().id("trash").relative().flex_1().min_h(px(0.)).size_full().child(el).into_any_element()
    }

    // ------------------------------------------------------------------ ↻

    /// ↻ «Volver a leer la biblioteca» (`refreshLibrary(true)`): the index looks at the disk again.
    pub fn refresh_library(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Err(e) = self.library.music_call("library_refresh", json!({})) {
            self.toast(t(&e), None, cx);
        }
        self.library.changed();
        self.did("relee la biblioteca");
        self.music_load(false, window, cx);
    }

    // ------------------------------------------------------------------ mirror folders

    fn playlist_mirror(&self, pid: &SharedString) -> Option<(SharedString, SharedString)> {
        self.library.playlists().into_iter().find(|p| p.id == *pid).map(|p| (p.name, p.mirror))
    }

    /// «Carpeta espejo…» (choose a folder) or «Espejo ✓» (its menu).
    pub fn mirror_click(&mut self, pid: SharedString, cx: &mut Context<Self>) {
        let Some((name, mirror)) = self.playlist_mirror(&pid) else { return };
        if !mirror.is_empty() {
            self.mus.menu = if self.mus.menu == Some(MusicMenu::Mirror) { None } else { Some(MusicMenu::Mirror) };
            self.music_publish();
            cx.notify();
            return;
        }
        let title = bakin_core::i18n::tr_vars("Carpeta espejo de «{name}»", &[("name", &name)]);
        let rx = super::pick_folder(title, cx);
        cx.spawn(async move |this, cx| {
            if let Some(folder) = rx.await {
                let _ = this.update(cx, |m, cx| m.mirror_chosen(pid, folder.to_string_lossy().into_owned(), false, cx));
            }
        })
        .detach();
    }

    /// `music_mirror_set`, asking once when the folder already has things in it.
    pub fn mirror_chosen(&mut self, pid: SharedString, folder: String, adopt: bool, cx: &mut Context<Self>) {
        match self.library.music_call("music_mirror_set", json!({ "playlist_id": pid.as_ref(), "folder": folder, "adopt": adopt })) {
            Ok(r) if r.get("ok").and_then(Value::as_bool) == Some(true) => {
                let n = r.get("copy").and_then(Value::as_i64).unwrap_or(0);
                self.did(format!("espejo {folder}"));
                self.toast_for(
                    bakin_core::i18n::tn("Carpeta espejo lista: se copia 1 tema.", "Carpeta espejo lista: se copian {n} temas.", n, &[]),
                    None,
                    Some(Duration::from_secs(6)),
                    cx,
                );
                self.library.changed();
                self.watch_mirror(cx);
            }
            Ok(r) if r.get("needs_adopt").and_then(Value::as_bool) == Some(true) => self.ask(
                "dlg-mirror-adopt",
                t("Esa carpeta ya tiene cosas"),
                t("Bakin suma los temas de la playlist y nunca toca lo que ya estaba. ¿Usarla igual?"),
                t("Usarla"),
                AskThen::MirrorAdopt { pid, folder },
                cx,
            ),
            Ok(r) => {
                let e = r.get("error").and_then(Value::as_str).unwrap_or("").to_string();
                self.toast_for(t(&e), None, Some(Duration::from_secs(7)), cx);
            }
            Err(e) => self.toast(t(&e), None, cx),
        }
        cx.notify();
    }

    pub fn mirror_sync(&mut self, pid: SharedString, allow_remove: bool, cx: &mut Context<Self>) {
        self.mus.menu = None;
        match self.library.music_call("music_mirror_sync", json!({ "playlist_id": pid.as_ref(), "allow_remove": allow_remove })) {
            Ok(r) if r.get("ok").and_then(Value::as_bool) == Some(false) => {
                let e = r.get("error").and_then(Value::as_str).unwrap_or("").to_string();
                self.toast(t(&e), None, cx);
            }
            Ok(_) => {
                if !allow_remove {
                    self.toast(t("Sincronizando la carpeta espejo…"), None, cx);
                }
                self.watch_mirror(cx);
            }
            Err(e) => self.toast(t(&e), None, cx),
        }
    }

    pub fn mirror_open(&mut self, pid: SharedString, cx: &mut Context<Self>) {
        self.mus.menu = None;
        let r = self.library.music_call("music_mirror_open", json!({ "playlist_id": pid.as_ref() }));
        let err = match r {
            Ok(r) if r.get("ok").and_then(Value::as_bool) == Some(false) => r.get("error").and_then(Value::as_str).map(str::to_string),
            Ok(_) => None,
            Err(e) => Some(e),
        };
        if let Some(e) = err {
            self.toast(t(&e), None, cx);
        }
        cx.notify();
    }

    pub fn mirror_off(&mut self, pid: SharedString, cx: &mut Context<Self>) {
        self.mus.menu = None;
        let _ = self.library.music_call("music_mirror_off", json!({ "playlist_id": pid.as_ref() }));
        self.library.changed();
        self.did("espejo apagado");
        self.toast(t("Ya no se mantiene esa carpeta; lo que tiene se queda."), None, cx);
    }

    /// While a mirror sync runs: its `mirror_done` events, every 300 ms (nothing when idle).
    pub fn watch_mirror(&mut self, cx: &mut Context<Self>) {
        if self.mus.mirror_watch {
            return;
        }
        self.mus.mirror_watch = true;
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(Duration::from_millis(300)).await;
            let go = this
                .update(cx, |m, cx| {
                    let r = m.library.music_call("music_mirror_poll", json!({})).unwrap_or(Value::Null);
                    let events = r.get("events").and_then(Value::as_array).cloned().unwrap_or_default();
                    for ev in &events {
                        m.mirror_done(ev, cx);
                    }
                    let busy = r.get("busy").and_then(Value::as_bool).unwrap_or(false);
                    if !busy {
                        m.mus.mirror_watch = false;
                    }
                    busy
                })
                .unwrap_or(false);
            if !go {
                break;
            }
        })
        .detach();
    }

    /// `onMirrorDone`: what the sync did, and the one-time question about removing.
    pub fn mirror_done(&mut self, ev: &Value, cx: &mut Context<Self>) {
        let s = |k: &str| ev.get(k).and_then(Value::as_str).unwrap_or("").to_string();
        let n = |k: &str| ev.get(k).and_then(Value::as_i64).unwrap_or(0);
        let name = s("name");
        if ev.get("ok").and_then(Value::as_bool) != Some(true) {
            let e = t(&s("error"));
            self.toast_for(bakin_core::i18n::tr_vars("Carpeta espejo de «{name}»: {error}", &[("name", &name), ("error", &e)]), None, Some(Duration::from_secs(7)), cx);
            return;
        }
        let part = |k: i64, one: &str, many: &str| if k == 0 { String::new() } else { format!("{k} {}", if k == 1 { t(one) } else { t(many) }) };
        let failed = ev.get("failed").and_then(Value::as_array).cloned().unwrap_or_default();
        let bits: Vec<String> = [
            part(n("copied"), "copiado", "copiados"),
            part(n("updated"), "actualizado", "actualizados"),
            if n("removed") > 0 { bakin_core::i18n::tr_vars("{n} a la Papelera", &[("n", &n("removed"))]) } else { String::new() },
            if failed.is_empty() {
                String::new()
            } else {
                let x = failed[0].get("error").and_then(Value::as_str).unwrap_or("").to_string();
                bakin_core::i18n::tr_vars("{failed} con error ({x})", &[("failed", &failed.len()), ("x", &x)])
            },
        ]
        .into_iter()
        .filter(|b| !b.is_empty())
        .collect();
        if !bits.is_empty() {
            self.toast_for(
                bakin_core::i18n::tr_vars("Carpeta espejo de «{name}»: {bits}.", &[("name", &name), ("bits", &bits.join(", "))]),
                None,
                Some(Duration::from_secs(7)),
                cx,
            );
        }
        let ask = n("ask_remove");
        if ask > 0 {
            self.ask(
                "dlg-mirror-remove",
                bakin_core::i18n::tn("¿Sacar un tema de la carpeta espejo?", "¿Sacar {n} temas de la carpeta espejo?", ask, &[]).into(),
                bakin_core::i18n::tr_vars(
                    "Salieron de «{name}». Van a la Papelera; en un pendrive o el celular Windows no tiene Papelera y se quedan. No se vuelve a preguntar para esta playlist.",
                    &[("name", &name)],
                )
                .into(),
                t("Sacarlos"),
                AskThen::MirrorRemove { pid: s("playlist").into() },
                cx,
            );
        }
    }

    /// The web's `ask(title, text, ok)`.
    pub fn ask(&mut self, id: &'static str, title: SharedString, text: SharedString, ok: SharedString, then: AskThen, cx: &mut Context<Self>) {
        self.mus.menu = None;
        self.drawer_open = false;
        self.did(format!("abre {id}"));
        self.dialog = Some(MusicDialog::Ask { id, title, text, ok, then });
        self.music_publish();
        cx.notify();
    }

    /// The ask's «ok».
    pub fn ask_ok(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(MusicDialog::Ask { then, .. }) = self.dialog.take() else { return };
        match then {
            AskThen::MirrorAdopt { pid, folder } => self.mirror_chosen(pid, folder, true, cx),
            AskThen::MirrorRemove { pid } => self.mirror_sync(pid, true, cx),
            AskThen::EnableLyrics => match self.library.music_call("music_lookups_enable", json!({"what": "lyrics_online"})) {
                Ok(r) if r.get("ok").and_then(Value::as_bool) == Some(true) => self.fetch_lyrics(cx),
                Ok(r) => self.toast(t(r.get("error").and_then(Value::as_str).unwrap_or("")), None, cx),
                Err(e) => self.toast(t(&e), None, cx),
            },
            AskThen::TrashEmpty { ids } => self.trash_empty(ids, window, cx),
        }
        self.music_publish();
        cx.notify();
    }

    // ------------------------------------------------------------------ keep-alive

    /// Configuración › General › «Al cerrar la ventana» (QA C1011).
    pub fn close_choice(&self) -> CloseChoice {
        CloseChoice::parse(self.prefs.get(PREF_CLOSE).as_deref())
    }

    /// `syncKeepAlive`: whether closing the window now leaves Bakin going (with a tray icon and
    /// no wallpaper rotating): always with «Ir a la bandeja», while music plays with «Solo si
    /// suena música», never with «Cerrar Bakin».
    pub fn keep_alive(&self) -> bool {
        on_close(self.close_choice(), self.mus.play.playing, false, true) != OnClose::Quit
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// C1011: «Al cerrar la ventana», each choice with and without music, a rotating wallpaper
    /// and a tray icon.
    #[test]
    fn what_the_close_button_does() {
        use CloseChoice::*;
        // «Ir a la bandeja» (the default, and every Bakin that saved nothing or the old switch)
        for v in [None, Some(""), Some("tray"), Some("on"), Some("off"), Some("x")] {
            assert_eq!(CloseChoice::parse(v), Tray, "{v:?}");
        }
        for (playing, rotating) in [(false, false), (true, false), (false, true), (true, true)] {
            assert_eq!(on_close(Tray, playing, rotating, true), OnClose::Tray);
            assert_eq!(on_close(Tray, playing, rotating, false), OnClose::Minimize);
            assert_eq!(on_close(Quit, playing, rotating, true), OnClose::Quit);
            assert_eq!(on_close(Quit, playing, rotating, false), OnClose::Quit);
        }
        // «Solo si suena música»: α1.0.0·10's rule
        assert_eq!(on_close(WhileMusic, true, false, true), OnClose::Tray);
        assert_eq!(on_close(WhileMusic, false, false, true), OnClose::Quit);
        assert_eq!(on_close(WhileMusic, false, true, true), OnClose::Tray, "C391: a rotating wallpaper");
        assert_eq!(on_close(WhileMusic, false, true, false), OnClose::Quit);
        assert_eq!(on_close(WhileMusic, true, false, false), OnClose::Minimize);
        for c in CloseChoice::ALL {
            assert_eq!(CloseChoice::parse(Some(c.key())), c);
        }
    }
}
