//! The native app's online lookups (PLAN-1.0 β part 7), off unless the user turns them on:
//! MusicBrainz + Cover Art Archive for «Limpiar títulos y artistas» (setting `musicbrainz`) and
//! LRCLIB for the lyrics panel (setting `lyrics_online`). The engine's `music_mb_*` and
//! `music_lyrics_fetch` (bakin/service.py) in Rust, on their own threads so the window never
//! waits on the network: the screen polls `music_lookups_poll` for what came back.
//!
//! * Nothing leaves the PC while a setting is off: every entry point reads `ui-settings.json`
//!   first, and the request is built only after that.
//! * One request a second to MusicBrainz (the shared limiter, covers included); a 503/429 holds
//!   every request for a minute and stops the run; LRCLIB's 429 holds it for its Retry-After.
//! * No connection or no time (15 s) stops a run at once with the reason: never one timeout per
//!   song, never a hang.
//! * The covers found are kept in memory (like the engine's `_mb_covers`, with a size cap) until
//!   «Aplicar» embeds them; lyrics are saved as `.lrc` exactly where the engine saves them.
//! * In a test copy (`BAKIN_HOME`) the network is the copy's fixtures or nothing
//!   ([`bakin_core::net::for_copy`]).

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use bakin_core::musicbrainz::{self as mb, Hit, Limiter, MbError, MusicBrainz};
use bakin_core::net::{Fetch, NetError, Request};
use bakin_media::lyrics::{self, HttpAnswer, HttpFail, LyricsError};
use serde_json::{json, Value};

/// At most this many songs per MusicBrainz run (the engine's 300).
pub const MAX_SONGS: usize = 300;
/// The covers kept for «Aplicar» (the oldest go first).
pub const COVERS_CAP: usize = 48 * 1024 * 1024;
/// After this many failed songs in a row (not a connection problem) the run stops.
pub const FAILS_IN_A_ROW: usize = 3;

/// One song to look up: what's sent (title, artist, duration) and what the dialog shows.
#[derive(Clone, Debug, Default)]
pub struct MbSong {
    pub id: String,
    /// The cleaned-up title and artist (they find more than YouTube's raw ones).
    pub title: String,
    pub artist: String,
    pub duration: Option<f64>,
    /// The tags as they are now (title, artist, album).
    pub before: (String, String, String),
    /// The tags look like YouTube's raw ones (Bakin's own clean-up was sure): a match may replace them.
    pub raw: bool,
    /// The file's modification time when it was read (an edit from outside shows at «Aplicar»).
    pub mtime: Option<f64>,
}

/// One song's lyrics to look for.
#[derive(Clone, Debug, Default)]
pub struct LySong {
    pub id: String,
    pub path: PathBuf,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration: Option<f64>,
}

#[derive(Default)]
struct Covers {
    by_release: HashMap<String, Vec<u8>>,
    order: VecDeque<String>,
    bytes: usize,
}

impl Covers {
    fn put(&mut self, release: &str, img: Vec<u8>) {
        if self.by_release.contains_key(release) || img.len() > COVERS_CAP {
            return;
        }
        self.bytes += img.len();
        self.order.push_back(release.to_string());
        self.by_release.insert(release.to_string(), img);
        while self.bytes > COVERS_CAP {
            let Some(old) = self.order.pop_front() else { break };
            if let Some(i) = self.by_release.remove(&old) {
                self.bytes -= i.len();
            }
        }
    }
}

pub struct Lookups {
    data: PathBuf,
    fetch: Arc<dyn Fetch>,
    version: String,
    events: Arc<Mutex<Vec<Value>>>,
    mb_busy: Arc<AtomicBool>,
    mb_cancel: Arc<AtomicBool>,
    covers: Arc<Mutex<Covers>>,
    ly_busy: Arc<Mutex<HashSet<String>>>,
    ly_hold: Arc<lyrics::Hold>,
    /// Songs whose lyrics were looked for by themselves this session (never twice).
    ly_auto_asked: Mutex<HashSet<String>>,
    limiter: &'static Limiter,
}

/// `ui-settings.json`'s switch, read now (nothing is cached: the user may have just turned it off).
pub fn on(data: &Path, key: &str) -> bool {
    bakin_core::settings::load(data).get(key).and_then(Value::as_bool).unwrap_or(false)
}

/// Same text after collapsing whitespace and case («Hot Space» = «hot  space»).
fn same(a: &str, b: &str) -> bool {
    let n = |s: &str| bakin_core::music::text::casefold(&s.split_whitespace().collect::<Vec<_>>().join(" "));
    n(a) == n(b)
}

/// A match only fills in what's empty or already says the same (it never replaces what the user
/// wrote): then it can come ticked. Otherwise it waits for a look («revisar»).
pub fn safe(song: &MbSong, hit: &Hit) -> bool {
    if song.raw {
        return true;
    }
    let fills = |old: &str, new: &str| old.trim().is_empty() || same(old, new);
    fills(&song.before.0, &hit.title) && fills(&song.before.1, &hit.artist) && fills(&song.before.2, hit.album.as_deref().unwrap_or(""))
}

impl Lookups {
    pub fn new(data: &Path, fetch: Arc<dyn Fetch>, version: &str) -> Lookups {
        Lookups::with_limiter(data, fetch, version, Limiter::shared())
    }

    pub fn with_limiter(data: &Path, fetch: Arc<dyn Fetch>, version: &str, limiter: &'static Limiter) -> Lookups {
        Lookups {
            data: data.to_path_buf(),
            fetch,
            version: version.to_string(),
            events: Arc::default(),
            mb_busy: Arc::default(),
            mb_cancel: Arc::default(),
            covers: Arc::default(),
            ly_busy: Arc::default(),
            ly_hold: Arc::default(),
            ly_auto_asked: Mutex::default(),
            limiter,
        }
    }

    /// `music_lookups_enable`: the user said yes where it's used (the lyrics panel's question,
    /// the clean-up dialog's «Prender y buscar»): the same switch as Configuración › Música.
    pub fn enable(&self, key: &str) -> Value {
        if key != "musicbrainz" && key != "lyrics_online" {
            return json!({"ok": false, "error": "Ese ajuste no existe."});
        }
        let mut ch = serde_json::Map::new();
        ch.insert(key.into(), json!(true));
        match bakin_core::settings::set(&self.data, &ch) {
            Ok(_) => json!({"ok": true}),
            Err(e) => json!({"ok": false, "error": e}),
        }
    }

    /// `music_lookups_poll`: what came back since the last poll, and whether anything still runs.
    pub fn poll(&self) -> Value {
        let events = std::mem::take(&mut *self.events.lock().unwrap_or_else(|e| e.into_inner()));
        let ly = !self.ly_busy.lock().unwrap_or_else(|e| e.into_inner()).is_empty();
        json!({"events": events, "busy": self.mb_busy.load(Ordering::SeqCst) || ly, "mb_busy": self.mb_busy.load(Ordering::SeqCst)})
    }

    /// The cover a run found for a release (for «Aplicar»).
    pub fn cover(&self, release: &str) -> Option<Vec<u8>> {
        self.covers.lock().unwrap_or_else(|e| e.into_inner()).by_release.get(release).cloned()
    }

    pub fn mb_cancel(&self) -> Value {
        self.mb_cancel.store(true, Ordering::SeqCst);
        json!({"ok": true})
    }

    /// `music_mb_start`: MusicBrainz for some songs, in the background (`mb_result` per song,
    /// `mb_done` at the end). `{"ok": false, "off": true}` while the setting is off: nothing sent.
    pub fn mb_start(&self, songs: Vec<MbSong>) -> Value {
        if !on(&self.data, "musicbrainz") {
            return json!({"ok": false, "off": true, "error": "Activa «Consultar MusicBrainz» en Configuración › Música."});
        }
        if songs.is_empty() {
            return json!({"ok": false, "error": "Elige algunos temas."});
        }
        let held = self.limiter.held();
        if held > 0 {
            return json!({"ok": false, "error": "MusicBrainz pidió esperar: prueba de nuevo en un minuto.", "wait": held});
        }
        if self.mb_busy.swap(true, Ordering::SeqCst) {
            return json!({"ok": false, "error": "Ya se está consultando MusicBrainz."});
        }
        let songs: Vec<MbSong> = songs.into_iter().take(MAX_SONGS).collect();
        let count = songs.len();
        self.mb_cancel.store(false, Ordering::SeqCst);
        let (fetch, events, busy, cancel, covers, limiter) = (self.fetch.clone(), self.events.clone(), self.mb_busy.clone(), self.mb_cancel.clone(), self.covers.clone(), self.limiter);
        let ua = mb::user_agent(&self.version);
        std::thread::Builder::new()
            .name("bakin-musicbrainz".into())
            .spawn(move || {
                let client = MusicBrainz { fetch: &*fetch, limiter, user_agent: ua };
                let push = |v: Value| events.lock().unwrap_or_else(|e| e.into_inner()).push(v);
                let done = mb_run(&client, &songs, &cancel, &covers, &push);
                busy.store(false, Ordering::SeqCst);
                push(done);
            })
            .map(|_| json!({"ok": true, "count": count}))
            .unwrap_or_else(|e| {
                self.mb_busy.store(false, Ordering::SeqCst);
                json!({"ok": false, "error": e.to_string()})
            })
    }

    /// `music_lyrics_fetch`: LRCLIB for one song, in the background (a `lyrics` event when it's
    /// done). Off: `{"ok": false, "off": true}` and nothing sent. `auto` (the panel looking by
    /// itself, «Buscar siempre») asks each song once per session and stays quiet when off.
    pub fn lyrics_fetch(&self, song: LySong, auto: bool) -> Value {
        if !on(&self.data, "lyrics_online") {
            return json!({"ok": false, "off": true, "error": "Activa «Buscar letras en LRCLIB» en Configuración › Música."});
        }
        if auto && !self.ly_auto_asked.lock().unwrap_or_else(|e| e.into_inner()).insert(song.id.clone()) {
            return json!({"ok": false, "asked": true});
        }
        if let Err(secs) = self.ly_hold.check() {
            return json!({"ok": false, "error": LyricsError::Busy(secs).message(), "wait": secs});
        }
        if !self.ly_busy.lock().unwrap_or_else(|e| e.into_inner()).insert(song.id.clone()) {
            return json!({"ok": true, "pending": true});
        }
        let beside = bakin_core::settings::load(&self.data).get("lyrics_beside").and_then(Value::as_bool).unwrap_or(true);
        let (fetch, events, busy, hold, data) = (self.fetch.clone(), self.events.clone(), self.ly_busy.clone(), self.ly_hold.clone(), self.data.clone());
        let ua = lyrics::user_agent(&self.version);
        let id = song.id.clone();
        let spawned = std::thread::Builder::new().name("bakin-lrclib".into()).spawn(move || {
            let mut ev = lyrics_run(&*fetch, &ua, &hold, &data, &song, beside);
            ev["kind"] = json!("lyrics");
            ev["id"] = json!(song.id);
            ev["auto"] = json!(auto);
            busy.lock().unwrap_or_else(|e| e.into_inner()).remove(&song.id);
            events.lock().unwrap_or_else(|e| e.into_inner()).push(ev);
        });
        match spawned {
            Ok(_) => json!({"ok": true, "pending": true}),
            Err(e) => {
                self.ly_busy.lock().unwrap_or_else(|e| e.into_inner()).remove(&id);
                json!({"ok": false, "error": e.to_string()})
            }
        }
    }
}

fn hit_json(h: &Hit, cover: bool) -> Value {
    json!({"title": h.title, "artist": h.artist, "album": h.album.clone().unwrap_or_default(), "year": h.year, "release": h.release_mbid, "cover": cover})
}

/// The run itself (`_mb_run`): returns the `mb_done` event.
fn mb_run(client: &MusicBrainz, songs: &[MbSong], cancel: &AtomicBool, covers: &Mutex<Covers>, push: &dyn Fn(Value)) -> Value {
    let count = songs.len();
    let (mut found, mut note, mut fails) = (0usize, String::new(), 0usize);
    for (i, s) in songs.iter().enumerate() {
        let n = i + 1;
        if cancel.load(Ordering::SeqCst) {
            note = "Cancelado.".into();
            break;
        }
        let base = json!({"kind": "mb_result", "id": s.id, "index": n, "count": count, "mtime": s.mtime,
                          "before": {"title": s.before.0, "artist": s.before.1, "album": s.before.2}});
        let hits = match client.lookup_all(&s.title, &s.artist, s.duration) {
            Ok(h) => h,
            Err(MbError::Busy { .. }) => {
                note = "MusicBrainz pidió esperar: prueba de nuevo en un minuto.".into();
                break;
            }
            Err(MbError::Offline(m)) => {
                // the next song would fail the same way: stop now, say why
                note = m;
                break;
            }
            Err(MbError::Failed(m)) => {
                let mut ev = base;
                ev["error"] = json!(m);
                push(ev);
                fails += 1;
                if fails >= FAILS_IN_A_ROW {
                    note = m;
                    break;
                }
                continue;
            }
        };
        fails = 0;
        // the best match's cover (once per release); a cover that can't come isn't the song's failure
        let mut stop: Option<String> = None;
        if let Some(rel) = hits.first().and_then(|h| h.release_mbid.clone()) {
            let have = covers.lock().unwrap_or_else(|e| e.into_inner()).by_release.contains_key(&rel);
            if !have {
                match client.cover(&rel) {
                    Ok(Some(img)) => covers.lock().unwrap_or_else(|e| e.into_inner()).put(&rel, img),
                    Ok(None) | Err(MbError::Failed(_)) => {}
                    Err(MbError::Busy { .. }) => stop = Some("MusicBrainz pidió esperar: prueba de nuevo en un minuto.".into()),
                    Err(MbError::Offline(m)) => stop = Some(m),
                }
            }
        }
        let has = |h: &Hit| h.release_mbid.as_ref().is_some_and(|r| covers.lock().unwrap_or_else(|e| e.into_inner()).by_release.contains_key(r));
        let mut ev = base;
        match hits.first() {
            Some(h) => {
                found += 1;
                ev["after"] = json!({"title": h.title, "artist": h.artist, "album": h.album.clone().unwrap_or_default(), "year": h.year});
                ev["release"] = json!(h.release_mbid);
                ev["cover"] = json!(has(h));
                ev["safe"] = json!(safe(s, h));
                ev["candidates"] = Value::Array(hits.iter().map(|h| hit_json(h, has(h))).collect());
            }
            None => ev["after"] = Value::Null,
        }
        push(ev);
        if let Some(m) = stop {
            note = m;
            break;
        }
    }
    json!({"kind": "mb_done", "found": found, "count": count, "note": note})
}

/// One song's LRCLIB lookup and save (`music_lyrics_fetch`): the event's body.
fn lyrics_run(fetch: &dyn Fetch, ua: &str, hold: &lyrics::Hold, data: &Path, s: &LySong, beside: bool) -> Value {
    let mut get = |ep: &str, params: &[(&str, String)]| -> Result<HttpAnswer, HttpFail> {
        let pairs: Vec<(&str, &str)> = params.iter().map(|(k, v)| (*k, v.as_str())).collect();
        let req = Request { url: format!("{}/{ep}?{}", lyrics::LRCLIB_API, bakin_core::net::query(&pairs)), user_agent: ua.to_string(), accept: "application/json", timeout_ms: lyrics::TIMEOUT_MS, cap: 2 * 1024 * 1024 };
        match fetch.request(&req) {
            Ok(a) => Ok(HttpAnswer { status: a.status, retry_after: a.retry_after, body: a.body }),
            Err(NetError::Timeout) => Err(HttpFail::Timeout),
            Err(NetError::TooBig) => Ok(HttpAnswer { status: 413, ..HttpAnswer::default() }),
            Err(_) => Err(HttpFail::Offline),
        }
    };
    let found = match lyrics::lookup(&mut get, &s.title, &s.artist, &s.album, s.duration) {
        Ok(f) => f,
        Err(e) => {
            if let LyricsError::Busy(secs) = e {
                hold.set(secs);
            }
            return json!({"ok": false, "error": e.message()});
        }
    };
    let Some(f) = found else { return json!({"ok": true, "found": false}) };
    if f.text().is_empty() {
        return json!({"ok": true, "found": true, "instrumental": f.instrumental});
    }
    // next to the song (other players read it too), or Bakin's copy when that folder can't be written
    let saved = lyrics::save(data, &s.path, f.text(), beside).or_else(|_| {
        let _ = bakin_core::paths::ensure_private_dir(&data.join("music").join("lyrics"));
        lyrics::save(data, &s.path, f.text(), false)
    });
    match saved {
        Ok(p) => json!({"ok": true, "found": true, "synced": f.lrc.is_some(), "beside": p.parent() == s.path.parent()}),
        Err(e) => json!({"ok": false, "error": format!("No se pudo guardar la letra: {e}")}),
    }
}

#[cfg(test)]
mod tests;
