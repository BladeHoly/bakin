//! The online lookups on the Música screen (PLAN-1.0 β part 7): «Buscar en MusicBrainz» inside
//! «Limpiar títulos y artistas» and LRCLIB's answers for the lyrics panel. The app does the
//! network on its own threads (`app/src/lookups.rs`); this side starts, polls
//! (`music_lookups_poll`) and shows.
//!
//! What the user gets, from general to specific:
//! * Nothing leaves the PC while the setting is off: the button says what would be sent and asks
//!   («Prender y buscar» / «Ahora no»), it never just refuses.
//! * A match never replaces the user's own tags unseen: it comes ticked only when it fills in
//!   empty tags, says the same, or replaces YouTube's raw ones; otherwise «revisar», unticked.
//! * Several matches: «Otra opción (2 de 3)» goes through them; the cover only for the one found
//!   with it.
//! * Many songs: one a second with its progress, «Detener» any time; closing the dialog stops it.
//! * Undo: the toast's «Deshacer» and «Deshacer lo último (n)» here (the tags and the cover).
//! * Edited outside Bakin since the list was read: that song is left alone and the toast says so.
//! * No internet, the site down or busy (503/429): the run stops at once with the reason.

use std::time::Duration;

use gpui::{div, prelude::*, px, AnyElement, Context, Entity, SharedString, Window};
use serde_json::{json, Value};

use super::music_dialogs::{CleanMb, CleanRow, MusicDialog};
use super::{t, MainWindow};
use crate::components::{Button, Chip, Label};
use crate::tokens;

/// One MusicBrainz match for a song.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Alt {
    pub title: SharedString,
    pub artist: SharedString,
    pub album: SharedString,
    pub year: Option<SharedString>,
    pub release: Option<SharedString>,
    pub cover: bool,
}

impl Alt {
    pub fn from_json(v: &Value) -> Alt {
        let s = |k: &str| SharedString::from(v.get(k).and_then(Value::as_str).unwrap_or("").to_string());
        Alt {
            title: s("title"),
            artist: s("artist"),
            album: s("album"),
            year: v.get("year").and_then(Value::as_i64).map(|y| y.to_string().into()),
            release: v.get("release").and_then(Value::as_str).map(|r| r.to_string().into()),
            cover: v.get("cover").and_then(Value::as_bool).unwrap_or(false),
        }
    }
}

/// Shows match `i` of a row.
fn show_alt(r: &mut CleanRow, i: usize) {
    let Some(a) = r.alts.get(i).cloned() else { return };
    r.alt = i;
    r.after = (a.title, a.artist, if a.album.is_empty() { r.before.2.clone() } else { a.album });
    r.year = a.year;
    r.release = a.release;
    r.cover = a.cover;
}

/// A `mb_result` into the dialog's rows: the song's row (a new one at the top when Bakin had no
/// proposal of its own), ticked only when the match is safe.
pub fn mb_result_into(rows: &mut Vec<CleanRow>, ev: &Value) {
    let id = ev.get("id").and_then(Value::as_str).unwrap_or("").to_string();
    let at = rows.iter().position(|r| r.id.as_ref() == id);
    if let Some(e) = ev.get("error").and_then(Value::as_str) {
        if let Some(i) = at {
            rows[i].error = Some(e.to_string().into());
        }
        return;
    }
    let alts: Vec<Alt> = ev.get("candidates").and_then(Value::as_array).map(|a| a.iter().map(Alt::from_json).collect()).unwrap_or_default();
    if alts.is_empty() {
        return;
    }
    let safe = ev.get("safe").and_then(Value::as_bool).unwrap_or(false);
    let i = match at {
        Some(i) => i,
        None => {
            let b = ev.get("before").cloned().unwrap_or(Value::Null);
            let s = |k: &str| SharedString::from(b.get(k).and_then(Value::as_str).unwrap_or("").to_string());
            rows.insert(
                0,
                CleanRow {
                    id: id.into(),
                    before: (s("title"), s("artist"), s("album")),
                    after: (s("title"), s("artist"), s("album")),
                    why: SharedString::default(),
                    review: false,
                    ticked: false,
                    year: None,
                    release: None,
                    cover: false,
                    alts: Vec::new(),
                    alt: 0,
                    mtime: ev.get("mtime").and_then(Value::as_f64),
                    error: None,
                },
            );
            0
        }
    };
    let r = &mut rows[i];
    r.alts = alts;
    r.error = None;
    show_alt(r, 0);
    r.review = !safe;
    r.ticked = safe;
}

impl MainWindow {
    /// The dialog's MusicBrainz line: the button (or «Detener»), its status, and while the
    /// setting is off what would be sent with «Prender y buscar» / «Ahora no».
    pub(super) fn render_clean_mb(&self, mb: &CleanMb, me: &Entity<MainWindow>, tab: isize) -> AnyElement {
        let mut col = div().flex().flex_col().gap(px(tokens::SP_4));
        if mb.confirm {
            let (a, b) = (me.clone(), me.clone());
            col = col
                .child(Label::new("dlg-clean-mb-ask", t("Para buscar en MusicBrainz, Bakin le manda el título, el artista y la duración de cada tema (uno por segundo); nada más. Las portadas vienen del Cover Art Archive. Queda prendido en Configuración › Música › «Consultar MusicBrainz».")).size(tokens::FS_12))
                .child(
                    div()
                        .flex()
                        .gap(px(tokens::SP_8))
                        .child(Button::new("dlg-clean-mb-yes", tab, t("Prender y buscar")).primary(true).on_click(move |_, _, cx| a.update(cx, |m, cx| m.clean_mb_enable(cx))))
                        .child(Button::new("dlg-clean-mb-no", tab + 1, t("Ahora no")).on_click(move |_, _, cx| {
                            b.update(cx, |m, cx| {
                                if let Some(MusicDialog::Clean { mb, .. }) = &mut m.dialog {
                                    mb.confirm = false;
                                }
                                cx.notify();
                            })
                        })),
                );
        } else {
            let m = me.clone();
            let label = if mb.running { t("Detener") } else { t("Buscar en MusicBrainz") };
            let mut row = div().flex().flex_wrap().items_center().gap(px(tokens::SP_8)).child(Chip::new("dlg-clean-mb", tab, label).on_click(move |_, _, cx| m.update(cx, |m, cx| m.clean_mb(cx))));
            if !mb.status.is_empty() {
                row = row.child(Label::new("dlg-clean-mb-status", mb.status.clone()).muted().size(tokens::FS_12));
            }
            col = col.child(row);
        }
        col.into_any_element()
    }

    /// «Cerrar» / Esc: a MusicBrainz run stops with the dialog.
    pub fn close_clean(&mut self, cx: &mut Context<Self>) {
        if matches!(&self.dialog, Some(MusicDialog::Clean { mb, .. }) if mb.running) {
            let _ = self.library.music_call("music_mb_cancel", json!({}));
        }
        self.close_dialog(cx);
    }

    /// «Buscar en MusicBrainz» (or «Detener» while it runs): the selection it opened with, else
    /// the ticked rows, else every row. Off: asks first (nothing is sent).
    pub fn clean_mb(&mut self, cx: &mut Context<Self>) {
        let (running, pick) = match &self.dialog {
            Some(MusicDialog::Clean { rows, ids, mb, .. }) => {
                let mut pick: Vec<String> = ids.clone().unwrap_or_else(|| rows.iter().filter(|r| r.ticked).map(|r| r.id.to_string()).collect());
                if pick.is_empty() {
                    pick = rows.iter().map(|r| r.id.to_string()).collect();
                }
                (mb.running, pick)
            }
            _ => return,
        };
        if running {
            let _ = self.library.music_call("music_mb_cancel", json!({}));
            if let Some(MusicDialog::Clean { mb, .. }) = &mut self.dialog {
                mb.status = t("Deteniendo…");
            }
            cx.notify();
            return;
        }
        // nothing proposed and nothing selected: the library (the app takes the first 300)
        let all = pick.is_empty();
        let r = self.library.music_call("music_mb_start", json!({ "ids": pick, "all": all }));
        let Some(MusicDialog::Clean { mb, .. }) = &mut self.dialog else { return };
        match r {
            Ok(r) if r.get("off").and_then(Value::as_bool) == Some(true) => mb.confirm = true,
            Ok(r) if r.get("ok").and_then(Value::as_bool) == Some(true) => {
                let n = r.get("count").and_then(Value::as_u64).unwrap_or(0);
                mb.running = true;
                mb.status = bakin_core::i18n::tr_vars("MusicBrainz: 0 de {count} (uno por segundo)…", &[("count", &n)]).into();
                self.did("musicbrainz empieza");
                self.watch_lookups(cx);
            }
            Ok(r) => {
                let e = r.get("error").and_then(Value::as_str).unwrap_or("").to_string();
                self.toast_for(t(&e), None, Some(Duration::from_secs(6)), cx);
            }
            Err(e) => self.toast(t(&e), None, cx),
        }
        self.music_publish();
        cx.notify();
    }

    /// «Prender y buscar»: the same switch as Configuración, then the search.
    pub fn clean_mb_enable(&mut self, cx: &mut Context<Self>) {
        match self.library.music_call("music_lookups_enable", json!({"what": "musicbrainz"})) {
            Ok(r) if r.get("ok").and_then(Value::as_bool) == Some(true) => {
                if let Some(MusicDialog::Clean { mb, .. }) = &mut self.dialog {
                    mb.confirm = false;
                }
                self.clean_mb(cx);
            }
            Ok(r) => self.toast(t(r.get("error").and_then(Value::as_str).unwrap_or("")), None, cx),
            Err(e) => self.toast(t(&e), None, cx),
        }
    }

    /// «Otra opción»: the row's next MusicBrainz match.
    pub fn clean_next_alt(&mut self, i: usize, cx: &mut Context<Self>) {
        if let Some(MusicDialog::Clean { rows, .. }) = &mut self.dialog {
            if let Some(r) = rows.get_mut(i) {
                let next = (r.alt + 1) % r.alts.len().max(1);
                show_alt(r, next);
            }
        }
        self.music_publish();
        cx.notify();
    }

    /// «Deshacer lo último (n)»: the last batch's tags and covers back.
    pub fn clean_undo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close_clean(cx);
        match self.library.music_call("music_tags_undo", json!({})) {
            Ok(r) => {
                let n = r.get("done").and_then(Value::as_array).map(|d| d.len()).unwrap_or(0) as i64;
                self.after_change(window, cx);
                self.toast(bakin_core::i18n::tn("{n} tema como estaba.", "{n} temas como estaban.", n, &[]), None, cx);
            }
            Err(e) => self.toast(t(&e), None, cx),
        }
    }

    /// Polls the app's lookups while something runs.
    pub fn watch_lookups(&mut self, cx: &mut Context<Self>) {
        if self.mus.lookups_watch {
            return;
        }
        self.mus.lookups_watch = true;
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(Duration::from_millis(250)).await;
            let go = this
                .update(cx, |m, cx| {
                    let r = m.library.music_call("music_lookups_poll", json!({})).unwrap_or(Value::Null);
                    for ev in r.get("events").and_then(Value::as_array).cloned().unwrap_or_default() {
                        m.lookup_event(&ev, cx);
                    }
                    let busy = r.get("busy").and_then(Value::as_bool).unwrap_or(false);
                    if !busy {
                        m.mus.lookups_watch = false;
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

    /// One event from the app's lookups.
    pub fn lookup_event(&mut self, ev: &Value, cx: &mut Context<Self>) {
        let n = |k: &str| ev.get(k).and_then(Value::as_u64).unwrap_or(0);
        match ev.get("kind").and_then(Value::as_str) {
            Some("lyrics") => self.lyrics_event(ev, cx),
            Some("mb_result") => {
                if let Some(MusicDialog::Clean { rows, mb, .. }) = &mut self.dialog {
                    mb_result_into(rows, ev);
                    mb.status = bakin_core::i18n::tr_vars("MusicBrainz: {index} de {count}…", &[("index", &n("index")), ("count", &n("count"))]).into();
                }
            }
            Some("mb_done") => {
                if let Some(MusicDialog::Clean { mb, .. }) = &mut self.dialog {
                    mb.running = false;
                    let note = ev.get("note").and_then(Value::as_str).unwrap_or("");
                    mb.status = if note.is_empty() { bakin_core::i18n::tr_vars("MusicBrainz: {found} de {count} encontrados.", &[("found", &n("found")), ("count", &n("count"))]).into() } else { t(note) };
                }
                self.did("musicbrainz terminó");
            }
            _ => {}
        }
        self.music_publish();
        cx.notify();
    }

    /// The clean-up dialog for the probe: its rows and its MusicBrainz line.
    pub fn clean_state(&self) -> Value {
        match &self.dialog {
            Some(MusicDialog::Clean { rows, mb, undo, .. }) => json!({
                "rows": rows.iter().map(|r| json!({"id": r.id.as_ref(), "ticked": r.ticked, "review": r.review, "after": [r.after.0.as_ref(), r.after.1.as_ref(), r.after.2.as_ref()],
                    "year": r.year.as_ref().map(|y| y.to_string()), "cover": r.cover, "alts": r.alts.len(), "alt": r.alt, "error": r.error.as_ref().map(|e| e.to_string())})).collect::<Vec<_>>(),
                "running": mb.running, "status": mb.status.as_ref(), "confirm": mb.confirm, "undo": undo,
            }),
            _ => Value::Null,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(id: &str, before: (&str, &str, &str)) -> CleanRow {
        CleanRow {
            id: id.to_string().into(),
            before: (before.0.to_string().into(), before.1.to_string().into(), before.2.to_string().into()),
            after: (before.0.to_string().into(), before.1.to_string().into(), before.2.to_string().into()),
            why: "".into(),
            review: false,
            ticked: true,
            year: None,
            release: None,
            cover: false,
            alts: vec![],
            alt: 0,
            mtime: Some(5.0),
            error: None,
        }
    }

    fn ev(id: &str, safe: bool, cands: Value) -> Value {
        json!({"kind": "mb_result", "id": id, "index": 1, "count": 1, "mtime": 9.0, "safe": safe,
               "before": {"title": "uno", "artist": "alguien", "album": ""}, "candidates": cands})
    }

    #[test]
    fn a_safe_match_comes_ticked_and_an_unsafe_one_waits_for_a_look() {
        let mut rows = vec![row("a", ("Uno (Official Video)", "Alguien", ""))];
        mb_result_into(&mut rows, &ev("a", true, json!([{"title": "Uno", "artist": "Alguien", "album": "Disco", "year": 2001, "release": "r1", "cover": true}])));
        let r = &rows[0];
        assert!(r.ticked && !r.review && r.cover);
        assert_eq!((r.after.2.as_ref(), r.year.as_deref(), r.release.as_deref()), ("Disco", Some("2001"), Some("r1")));
        // a song Bakin had no proposal for: a new row at the top, unticked when not safe
        mb_result_into(&mut rows, &ev("b", false, json!([{"title": "Otro", "artist": "Nadie", "album": ""}])));
        assert_eq!(rows[0].id.as_ref(), "b");
        assert!(!rows[0].ticked && rows[0].review);
        assert_eq!(rows[0].mtime, Some(9.0));
        // the album the user had stays when the match has none
        assert_eq!(rows[0].after.2.as_ref(), "");
        // no match, or an error, adds nothing
        mb_result_into(&mut rows, &json!({"kind": "mb_result", "id": "c", "after": null}));
        mb_result_into(&mut rows, &json!({"kind": "mb_result", "id": "c", "error": "x"}));
        assert_eq!(rows.len(), 2);
    }

    #[test]
    fn other_options_go_round_with_their_own_cover() {
        let mut rows = vec![row("a", ("uno", "alguien", ""))];
        mb_result_into(
            &mut rows,
            &ev("a", true, json!([{"title": "Uno", "artist": "Alguien", "album": "Disco", "release": "r1", "cover": true}, {"title": "Uno (en vivo)", "artist": "Alguien", "album": "Vivo", "release": "r2", "cover": false}])),
        );
        let r = &mut rows[0];
        assert_eq!(r.alts.len(), 2);
        show_alt(r, 1);
        assert_eq!((r.after.0.as_ref(), r.release.as_deref(), r.cover), ("Uno (en vivo)", Some("r2"), false));
        show_alt(r, 0);
        assert!(r.cover);
    }
}
