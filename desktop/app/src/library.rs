//! The sidebar's data from the real Rust cores (the product's library since β B3): the library
//! index (`bakin_core::index`: collections, photo counts, tags, folders) and the music core
//! (`bakin_core::music::views::Music::overview`: the Música card, mixes, playlists).
//!
//! A test copy with `BAKIN_SAMPLE=1` shows `main_window::FakeLibrary`'s sample data instead (the
//! comparison with the web and the smoke need fixed numbers; main.rs `mode`).

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use bakin_core::index::{Index, Options, Snapshot};
use bakin_core::music::views::Filters;
use bakin_core::music::{tagfix, views::Music, Library as Songs, Song};
use bakin_ui::main_window::data::{Collection, CollectionKind, Mix, MusicOverview, PhotoOverview, Playlist, Tag};
use bakin_ui::main_window::music_data::{self, ids_of, MusicGroup, MusicQuery, MusicTrack, Stats};
use bakin_ui::main_window::Library;
use gpui::SharedString;
use serde_json::{json, Value};

use crate::covers::CoverKeys;

struct SnapshotSongs(Arc<Snapshot>);

impl Songs for SnapshotSongs {
    fn songs(&self) -> Vec<Song> {
        self.0.items.iter().filter(|i| i.kind == "audio").filter_map(|i| Song::from_json(&Value::Object(i.to_json()))).collect()
    }
}

/// The songs of one snapshot (read once per snapshot, not per list).
struct SongCache {
    /// The snapshot they came from: a new one (a rescan, the folder watcher, a download) reads
    /// them again (QA C85: a song copied in from Explorer never showed in Música; the cache was
    /// keyed by the folders' generation, which moves only when the folders do).
    snap: Arc<Snapshot>,
    songs: Vec<Song>,
    /// id → it came from YouTube (`yt_id`).
    yt: HashSet<String>,
    /// id → the file's own (title, artist), for the songs shown with the artist and title of
    /// their «Artist - Title» (QA C915): «Limpiar títulos y artistas» works on the real tags.
    raw: HashMap<String, (String, String)>,
}

/// Plays and skips the native player counts, written by the music core itself (`plays.json`,
/// `plays-log.jsonl`, `skips.json`, the same bytes Python writes) instead of the
/// `*-pending.jsonl` lines the engine used to add up: in this binary the music core is the
/// files' only writer (RYP §7). The pending files left by the old app are added once, when the
/// store first reads them. Shared with the player's thread; the window's numbers are read again
/// after a play (`dirty`).
#[derive(Clone)]
pub struct Counts {
    music: Arc<Mutex<Music>>,
    dirty: Arc<AtomicBool>,
}

impl Counts {
    fn lock(&self) -> MutexGuard<'_, Music> {
        self.music.lock().unwrap_or_else(|e| e.into_inner())
    }
    /// The player says a song counted (half of it, or four minutes).
    pub fn played(&self, id: &str) {
        if id.is_empty() {
            return;
        }
        self.lock().record_play(id);
        self.dirty.store(true, Ordering::Relaxed);
    }
    /// «Siguiente» before 30 s.
    pub fn skipped(&self, id: &str) {
        if id.is_empty() {
            return;
        }
        let m = self.lock();
        let now = m.now();
        m.store.record_skip(id, now);
        self.dirty.store(true, Ordering::Relaxed);
    }
}

/// Mirror syncs running on their own threads and the `mirror_done` events they left.
#[derive(Default)]
struct Mirrors {
    events: Arc<Mutex<Vec<Value>>>,
    busy: Arc<std::sync::atomic::AtomicUsize>,
}

pub struct CoreLibrary {
    index: Arc<Index>,
    /// The folders watched (files deleted or copied in from outside Bakin) and who to tell.
    listeners: Arc<Mutex<Vec<Box<dyn Fn() + Send + Sync>>>>,
    _watching: Option<bakin_core::index::watch::Watching>,
    colors_stop: Arc<AtomicBool>,
    mirrors: Mirrors,
    music: Arc<Mutex<Music>>,
    dirty: Arc<AtomicBool>,
    /// (index overview, music overview), until a folder comes or goes.
    cache: RefCell<Option<(Value, Value)>>,
    songs: RefCell<Option<SongCache>>,
    covers: Arc<CoverKeys>,
    /// This binary's download queue (α6): «Volver a bajar» and «Mejorar calidad» queue here.
    pub dl: Option<Arc<crate::downloads::Runtime>>,
    /// MusicBrainz and LRCLIB (β part 7), only with their settings on.
    lookups: crate::lookups::Lookups,
}

/// What the lookups send for a song: Bakin's cleaned-up title and artist when it has them (they
/// find more than YouTube's raw ones), else the tags, else the file's name (`_mb_run`).
fn lookup_names(s: &Song) -> (String, String, bool) {
    let p = bakin_core::music::tagclean::propose(s);
    let stem = Path::new(&s.name).file_stem().map(|x| x.to_string_lossy().into_owned()).unwrap_or_default();
    let title = p.as_ref().map(|p| p.title.clone()).filter(|t| !t.is_empty()).or_else(|| Some(s.title.clone()).filter(|t| !t.is_empty())).unwrap_or(stem);
    let artist = p.as_ref().map(|p| p.artist.clone()).filter(|t| !t.is_empty()).unwrap_or_else(|| s.artist.clone());
    (title, artist, p.is_some_and(|p| p.confidence == "high"))
}

/// The file's modification time (unix seconds), as the index keeps it.
fn mtime_of(path: &Path) -> Option<f64> {
    std::fs::metadata(path).ok()?.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok().map(|d| d.as_secs_f64())
}

impl CoreLibrary {
    pub fn open(data_dir: &Path, covers: Arc<CoverKeys>) -> CoreLibrary {
        let index = Arc::new(Index::new(data_dir.to_path_buf(), Options::from_env()));
        let work = bakin_core::perf::span("work", "library.open_cache");
        index.open_cached();
        work.end(&[("items", index.snapshot().items.len() as f64)]);
        // what changed on disk since the cache was written (a stat of each file, no reading)
        let work = bakin_core::perf::span("work", "library.scan");
        index.refresh();
        work.end(&[("items", index.snapshot().items.len() as f64)]);
        // the watcher (PLAN-1.0 I9): a photo deleted or copied in from the Explorer shows by itself;
        // the dominant colours are measured in the background (Imágenes' colour filter)
        let listeners: Arc<Mutex<Vec<Box<dyn Fn() + Send + Sync>>>> = Arc::default();
        let dirty: Arc<AtomicBool> = Arc::default();
        let (l, d) = (listeners.clone(), dirty.clone());
        let colors_stop: Arc<AtomicBool> = Arc::default();
        let (ix, cs) = (Arc::downgrade(&index), colors_stop.clone());
        let watching = bakin_core::index::watch::start(index.clone(), bakin_core::index::watch::DEBOUNCE, move || {
            d.store(true, Ordering::Relaxed);
            // what came in gets its colour (the engine's colour pass ran after each rescan); a
            // song put back from Windows' bin leaves «Eliminadas» (QA C1023)
            if let Some(ix) = ix.upgrade() {
                ix.prune_deleted();
                ix.start_colors(cs.clone());
            }
            for f in l.lock().unwrap_or_else(|e| e.into_inner()).iter() {
                f();
            }
        });
        index.start_colors(colors_stop.clone());
        // «Eliminadas» in step with the Recycle Bin (QA C1023): what was emptied from it or put
        // back while Bakin was closed goes, off the window's thread; the sidebar's number follows
        {
            let (ix, d, l) = (Arc::downgrade(&index), dirty.clone(), listeners.clone());
            std::thread::spawn(move || {
                if ix.upgrade().is_some_and(|ix| ix.prune_deleted() > 0) {
                    d.store(true, Ordering::Relaxed);
                    for f in l.lock().unwrap_or_else(|e| e.into_inner()).iter() {
                        f();
                    }
                }
            });
        }
        CoreLibrary {
            index,
            listeners,
            _watching: Some(watching),
            colors_stop,
            mirrors: Mirrors::default(),
            music: Arc::new(Mutex::new(Music::open(data_dir))),
            dirty,
            cache: RefCell::new(None),
            songs: RefCell::new(None),
            covers,
            dl: None,
            lookups: crate::lookups::Lookups::new(data_dir, Arc::from(bakin_core::net::for_copy()), crate::update::VERSION),
        }
    }

    /// «Volver a bajar» (Eliminadas): the deleted songs that kept their YouTube id, again into
    /// their folder and under their name, with the default preset; they leave the list.
    fn redownload(&self, dl: &crate::downloads::Runtime, ids: &[String]) -> Value {
        let data = self.index.data_dir().to_path_buf();
        let missing = bakin_core::downloads::missing_tools(&data);
        if !missing.is_empty() {
            return json!({"ok": false, "field": "tools", "missing": missing, "error": format!("Hace falta {}: instálalas desde «Herramientas».", missing.join(", "))});
        }
        let ms = bakin_core::mediadl::load_settings(&data);
        let Some(base) = bakin_core::mediadl::preset_by_id(&ms, ms["default_preset"].as_str().unwrap_or("")) else { return json!({"ok": false, "error": "Ese preset ya no existe."}) };
        let deleted = self.index.deleted();
        let snap = self.index.snapshot();
        let (mut queued, mut refused, mut no_id, mut done) = (0, Vec::<String>::new(), Vec::<String>::new(), Vec::<String>::new());
        for rec in deleted["items"].as_array().into_iter().flatten().filter(|r| r["id"].as_str().is_some_and(|i| ids.iter().any(|x| x == i))) {
            let name = rec["name"].as_str().unwrap_or("").to_string();
            let yt = rec["yt_id"].as_str().unwrap_or("");
            if yt.is_empty() {
                no_id.push(name);
                continue;
            }
            let Some(col) = snap.cols.iter().find(|c| c.id == rec["col"].as_str().unwrap_or("")) else { continue };
            let old = col.root.join(rec["rel"].as_str().unwrap_or(""));
            let mut p = base.clone();
            p.insert("folder".into(), json!(old.parent().map(|d| d.display().to_string()).unwrap_or_default()));
            p.insert("template".into(), json!(format!("{}.%(ext)s", old.file_stem().map(|s| s.to_string_lossy().replace('%', "%%")).unwrap_or_default())));
            p.insert("archive".into(), json!(false));
            p.insert("playlist_items".into(), json!(""));
            let p = bakin_core::mediadl::clean_preset(&p);
            let url = format!("https://www.youtube.com/watch?v={yt}");
            match bakin_core::downloads::media_item(&data, &url, &json!({}), Some(p), Some(format!("Volver a bajar: {name}")), true, None) {
                Ok(item) => {
                    let r = dl.add(vec![item]);
                    if r["ok"] == json!(true) {
                        queued += 1;
                        done.push(rec["id"].as_str().unwrap_or("").to_string());
                    } else {
                        refused.push(format!("{name}: {}", r["error"].as_str().unwrap_or("")));
                    }
                }
                Err(e) => refused.push(format!("{name}: {}", e["error"].as_str().unwrap_or(""))),
            }
        }
        if !done.is_empty() {
            self.index.forget(&done);
        }
        json!({"ok": true, "queued": queued, "refused": refused, "no_id": no_id})
    }

    /// «Mejorar calidad»: each selected song downloaded again from its source in a better format
    /// (not a conversion); the old one goes to the Recycle Bin once the new one is saved.
    fn upgrade(&self, dl: &crate::downloads::Runtime, ids: &[String], preset_id: &str, fmt: &str) -> Value {
        if !["opus", "best", "m4a", "mp3", "flac"].contains(&fmt) {
            return json!({"ok": false, "error": "Formato inválido."});
        }
        let data = self.index.data_dir().to_path_buf();
        let missing = bakin_core::downloads::missing_tools(&data);
        if !missing.is_empty() {
            return json!({"ok": false, "field": "tools", "missing": missing, "error": format!("Hace falta {}: instálalas desde «Herramientas».", missing.join(", "))});
        }
        let ms = bakin_core::mediadl::load_settings(&data);
        let base = bakin_core::mediadl::preset_by_id(&ms, preset_id).or_else(|| bakin_core::mediadl::preset_by_id(&ms, ms["default_preset"].as_str().unwrap_or("")));
        let Some(base) = base else { return json!({"ok": false, "error": "Ese preset ya no existe."}) };
        let snap = self.index.snapshot();
        let (mut queued, mut no_id, mut already, mut refused) = (0, Vec::<String>::new(), Vec::<String>::new(), Vec::<String>::new());
        for it in snap.items.iter().filter(|i| ids.iter().any(|x| *x == i.id) && i.kind == "audio") {
            let Some(a) = &it.audio else { continue };
            if a.codec == fmt || (fmt == "best" && a.codec == "opus") || a.lossless {
                already.push(it.name.clone());
                continue;
            }
            let Some(yt) = a.yt_id.clone() else {
                no_id.push(it.name.clone());
                continue;
            };
            let old = std::path::PathBuf::from(&it.path);
            let mut p = base.clone();
            for (k, v) in [("mode", json!("audio")), ("audio_format", json!(fmt)), ("audio_quality", json!("0")), ("archive", json!(false)), ("playlist_items", json!(""))] {
                p.insert(k.into(), v);
            }
            p.insert("folder".into(), json!(old.parent().map(|d| d.display().to_string()).unwrap_or_default()));
            p.insert("template".into(), json!(format!("{}.%(ext)s", old.file_stem().map(|s| s.to_string_lossy().replace('%', "%%")).unwrap_or_default())));
            let p = bakin_core::mediadl::clean_preset(&p);
            let what = if fmt == "best" { "audio original".to_string() } else { fmt.to_uppercase() };
            let replaces = json!({"id": it.id, "path": it.path, "yt_id": yt});
            match bakin_core::downloads::media_item(&data, &format!("https://www.youtube.com/watch?v={yt}"), &json!({}), Some(p), Some(format!("Mejorar: {} → {what}", it.name)), true, Some(replaces)) {
                Ok(mut item) => {
                    item.insert("counts".into(), json!(false)); // better copies don't spend the daily limit
                    let r = dl.add(vec![item]);
                    if r["ok"] == json!(true) {
                        queued += 1;
                    } else {
                        refused.push(format!("{}: {}", it.name, r["error"].as_str().unwrap_or("")));
                    }
                }
                Err(e) => refused.push(format!("{}: {}", it.name, e["error"].as_str().unwrap_or(""))),
            }
        }
        json!({"ok": true, "queued": queued, "no_id": no_id, "already": already, "refused": refused})
    }

    /// The library's own folders: a mirror folder can't be one of them (`_mirror_forbidden`).
    fn forbidden(&self) -> Vec<std::path::PathBuf> {
        self.index.roots().into_iter().map(std::path::PathBuf::from).collect()
    }

    /// `_mirror_soon` (no delay): the playlist's mirror folder catches up on a thread of its own
    /// (copies can take minutes); its `mirror_done` is read by `music_mirror_poll`.
    fn mirror_soon(&self, pid: &str) {
        let has = self.music().playlists.get(pid).is_some_and(|p| p.mirror.is_some());
        if !has {
            return;
        }
        let (dir, songs, forbidden, pid) = (self.index.data_dir().to_path_buf(), self.songs(), self.forbidden(), pid.to_string());
        let (events, busy) = (self.mirrors.events.clone(), self.mirrors.busy.clone());
        busy.fetch_add(1, Ordering::SeqCst);
        std::thread::spawn(move || {
            // a store of its own (only reads playlists.json and the plays): the window's is not held
            let mut m = Music::open(&dir);
            let pl = m.playlists.get(&pid);
            let name = pl.as_ref().map(|p| p.name.clone()).unwrap_or_default();
            let folder = pl.and_then(|p| p.mirror).and_then(|c| c.get("folder").and_then(Value::as_str).map(str::to_string)).unwrap_or_default();
            let fake = bakin_core::trash::fake_bin_from_env();
            let mut trash = |paths: &[std::path::PathBuf]| -> Result<(), String> {
                for p in paths {
                    bakin_core::trash::send(p, fake.as_deref())?;
                }
                Ok(())
            };
            let r = m.mirror_run(&songs, &pid, &forbidden, &mut trash, &mut |_, _, _| {}, &|| false);
            let mut ev = json!({"kind": "mirror_done", "playlist": pid, "name": name, "folder": folder});
            match r {
                None => {}
                Some(Err(e)) => {
                    ev["ok"] = json!(false);
                    ev["error"] = json!(e);
                }
                Some(Ok((res, ask))) => {
                    let mut v = res.to_json();
                    if let Some(f) = v.get_mut("failed").and_then(Value::as_array_mut) {
                        for x in f.iter_mut() {
                            if let Some(e) = x.get("error").and_then(Value::as_str) {
                                x["error"] = json!(e.chars().take(200).collect::<String>());
                            }
                        }
                    }
                    for k in ["copied", "updated", "removed", "failed"] {
                        ev[k] = v[k].take();
                    }
                    ev["ok"] = json!(true);
                    ev["ask_remove"] = json!(ask);
                }
            }
            if ev.get("ok").is_some() {
                if let Ok(mut e) = events.lock() {
                    e.push(ev);
                }
            }
            busy.fetch_sub(1, Ordering::SeqCst);
        });
    }

    /// The index and the music core, shared with «En tu casa» (home.rs).
    pub fn lan_parts(&self) -> (Arc<Index>, Arc<Mutex<Music>>) {
        (self.index.clone(), self.music.clone())
    }

    /// Where the player's plays and skips go.
    /// How big the library is (items, songs, pictures): counts only, for the telemetry.
    pub fn sizes(&self) -> (usize, usize, usize) {
        let snap = self.index.snapshot();
        let songs = snap.items.iter().filter(|i| i.audio.is_some()).count();
        (snap.items.len(), songs, snap.items.len() - songs)
    }

    pub fn counts(&self) -> Counts {
        Counts { music: self.music.clone(), dirty: self.dirty.clone() }
    }

    fn music(&self) -> MutexGuard<'_, Music> {
        self.music.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Every song of the library (without plays: the music core adds them).
    fn songs(&self) -> Vec<Song> {
        let snap = self.index.snapshot();
        let mut c = self.songs.borrow_mut();
        if !c.as_ref().is_some_and(|c| Arc::ptr_eq(&c.snap, &snap)) {
            let mut songs: Vec<Song> = SnapshotSongs(snap.clone()).songs();
            let raw = bakin_core::music::tagclean::shown(&mut songs);
            let yt = snap.items.iter().filter(|i| i.audio.as_ref().is_some_and(|a| a.yt_id.is_some())).map(|i| i.id.clone()).collect();
            *c = Some(SongCache { snap, songs, yt, raw });
        }
        c.as_ref().map(|c| c.songs.clone()).unwrap_or_default()
    }

    /// The songs' title and artist as their files say (C915: the list may show them split out
    /// of an «Artist - Title»).
    fn with_file_tags(&self, songs: &mut [Song]) {
        let c = self.songs.borrow();
        let Some(raw) = c.as_ref().map(|c| &c.raw) else { return };
        for s in songs.iter_mut() {
            if let Some((title, artist)) = raw.get(&s.id) {
                s.title = title.clone();
                s.artist = artist.clone();
            }
        }
    }

    fn track(&self, s: &Song) -> MusicTrack {
        let yt = self.songs.borrow().as_ref().is_some_and(|c| c.yt.contains(&s.id));
        MusicTrack::from_song(s, Some(self.covers.key_for(&s.id, &s.path).into()), yt)
    }

    fn query(&self, q: &MusicQuery) -> Vec<Song> {
        let songs = self.songs();
        self.music().query(&songs, &q.filters(), &q.view())
    }

    fn by_ids(&self, ids: &[String]) -> Vec<Song> {
        let want: HashSet<&str> = ids.iter().map(String::as_str).collect();
        let songs = self.songs();
        self.music().songs(&songs).into_iter().filter(|s| want.contains(s.id.as_str())).collect()
    }

    /// The index read the files again (tags written, files gone): lists and numbers anew.
    fn reread(&self, paths: &[String]) {
        if !paths.is_empty() {
            let work = bakin_core::perf::span("work", "library.reread");
            self.index.refresh_paths(&paths.iter().cloned().collect());
            work.end(&[("files", paths.len() as f64)]);
        }
        *self.cache.borrow_mut() = None;
    }

    fn data(&self) -> (Value, Value) {
        if self.dirty.swap(false, Ordering::Relaxed) {
            *self.cache.borrow_mut() = None;
        }
        if let Some(d) = self.cache.borrow().clone() {
            return d;
        }
        let ov = self.index.overview(false);
        let songs = SnapshotSongs(self.index.snapshot());
        let mo = self.music().overview(&songs);
        *self.cache.borrow_mut() = Some((ov.clone(), mo.clone()));
        (ov, mo)
    }
}

impl Drop for CoreLibrary {
    fn drop(&mut self) {
        self.colors_stop.store(true, Ordering::SeqCst);
    }
}

fn n(v: &Value, k: &str) -> usize {
    v.get(k).and_then(Value::as_u64).unwrap_or(0) as usize
}
fn s(v: &Value, k: &str) -> SharedString {
    v.get(k).and_then(Value::as_str).unwrap_or("").to_string().into()
}

impl Library for CoreLibrary {
    fn music(&self) -> MusicOverview {
        let (ov, mo) = self.data();
        MusicOverview {
            songs: n(&mo, "songs"),
            favorites: n(&mo, "favorites"),
            artists: n(&mo, "artists"),
            albums: n(&mo, "albums"),
            played: n(&mo, "played"),
            recent: n(&mo, "recent"),
            never: n(&mo, "never"),
            deleted: n(&ov, "deleted_music"),
            // the queue arrives with the native player (α4 U8)
            queue_left: 0,
        }
    }
    fn photos(&self) -> PhotoOverview {
        let (ov, _) = self.data();
        PhotoOverview { all: n(&ov, "photos"), favorites: n(&ov, "photo_favorites"), deleted: n(&ov, "deleted_photos") }
    }
    fn collections(&self) -> Vec<Collection> {
        let (ov, _) = self.data();
        ov.get("collections")
            .and_then(Value::as_array)
            .map(|cs| {
                cs.iter()
                    .map(|c| Collection {
                        id: s(c, "id"),
                        name: s(c, "name"),
                        path: s(c, "path"),
                        count: n(c, "count"),
                        exists: c.get("exists").and_then(Value::as_bool).unwrap_or(true),
                        music: c.get("music").and_then(Value::as_bool).unwrap_or(false),
                        // an engine without the flag (older): what isn't music
                        photos: c.get("photos").and_then(Value::as_bool).unwrap_or_else(|| !c.get("music").and_then(Value::as_bool).unwrap_or(false)),
                        kind: if c.get("kind").and_then(Value::as_str) == Some("folder") { CollectionKind::Folder } else { CollectionKind::Bakin },
                        // covers are data URIs in the web; the native cache takes keys (α7 P4):
                        // the same newest picture or song, by its key (B13)
                        cover: c.get("cover_item").filter(|v| v.is_object()).map(|ci| SharedString::from(self.covers.key_for(&s(ci, "id"), &s(ci, "path")))),
                    })
                    .collect()
            })
            .unwrap_or_default()
    }
    fn mixes(&self) -> Vec<Mix> {
        let (_, mo) = self.data();
        mo.get("mixes")
            .and_then(Value::as_array)
            .map(|ms| ms.iter().map(|m| Mix { id: s(m, "id"), name: s(m, "name"), count: n(m, "count"), desc: s(m, "desc"), saved: m.get("saved").and_then(Value::as_bool).unwrap_or(false) }).collect())
            .unwrap_or_default()
    }
    fn playlists(&self) -> Vec<Playlist> {
        let (_, mo) = self.data();
        mo.get("playlists")
            .and_then(Value::as_array)
            .map(|ps| ps.iter().map(|p| Playlist { id: s(p, "id"), name: s(p, "name"), count: n(p, "count"), smart: s(p, "kind") == "smart", mirror: s(p, "mirror") }).collect())
            .unwrap_or_default()
    }
    fn tags(&self) -> Vec<Tag> {
        let (ov, _) = self.data();
        ov.get("tags")
            .and_then(Value::as_array)
            .map(|ts| ts.iter().map(|t| Tag { name: s(t, "name"), count: n(t, "count") }).collect())
            .unwrap_or_default()
    }
    fn add_folder(&self, path: &Path, photos: bool) -> Result<SharedString, String> {
        let r = self.index.add_folder(&path.to_string_lossy(), Some(if photos { "photos" } else { "music" }));
        *self.cache.borrow_mut() = None;
        match r.get("ok").and_then(Value::as_bool) {
            Some(true) => Ok(s(&r, "id")),
            _ => Err(s(&r, "error").to_string()),
        }
    }
    fn remove_folder(&self, id: &str) -> Result<(), String> {
        self.index.remove_folder(id);
        *self.cache.borrow_mut() = None;
        Ok(())
    }

    fn music_list(&self, q: &MusicQuery) -> Vec<MusicTrack> {
        let songs = self.query(q);
        songs.iter().map(|s| self.track(s)).collect()
    }

    fn music_groups(&self, by: &str, q: &MusicQuery) -> Vec<MusicGroup> {
        let songs = self.songs();
        let paths: HashMap<&str, &str> = songs.iter().map(|s| (s.id.as_str(), s.path.as_str())).collect();
        let f = Filters { sort: String::new(), ..q.filters() };
        let groups = self.music().groups(&songs, by, &f);
        groups.iter().map(|g| MusicGroup::from_json(g, |id| paths.get(id).map(|p| SharedString::from(self.covers.key_for(id, p))))).collect()
    }

    fn music_stats(&self, span: &str) -> Stats {
        let songs = self.songs();
        Stats::from_json(&self.music().stats(&songs, span))
    }

    fn music_cover(&self, id: &str, path: &str) -> Option<SharedString> {
        (!id.is_empty() && !path.is_empty()).then(|| SharedString::from(self.covers.key_for(id, path)))
    }

    fn changed(&self) {
        *self.cache.borrow_mut() = None;
    }

    fn queues(&self, method: &str) -> bool {
        self.dl.is_some() && matches!(method, "library_redownload" | "library_upgrade_audio" | "wh_queue")
    }

    fn photo_list(&self, filters: &Value) -> Vec<bakin_ui::main_window::photo_data::Photo> {
        self.index
            .query(filters)
            .iter()
            .filter(|i| i.kind != "audio")
            .map(|i| {
                let thumb = (i.kind == "image").then(|| SharedString::from(self.covers.key_for(&i.id, &i.path)));
                bakin_ui::main_window::photo_data::Photo::from_item(&Value::Object(i.to_json()), thumb)
            })
            .collect()
    }

    fn photo_call(&self, method: &str, p: Value) -> Result<Value, String> {
        let data = self.index.data_dir().to_path_buf();
        let out = match method {
            "wallpaper_monitors" => crate::photos::monitors()?,
            "wallpaper_set" | "wallpaper_focus_set" | "wallpaper_focus_get" | "lockscreen_set" | "wallpaper_shown" => crate::photos::wallpaper_call(method, &p, &data)?,
            "wh_delete" => {
                let r = crate::photos::wh_delete(&data, &p);
                self.index.invalidate();
                *self.cache.borrow_mut() = None;
                r
            }
            "wh_undo_delete" => {
                let r = crate::photos::wh_undo_delete(&p);
                self.index.invalidate();
                *self.cache.borrow_mut() = None;
                r
            }
            "wh_queue" | "wh_have" => match &self.dl {
                Some(dl) => dl.call(method, p)?,
                None => json!({"ok": false, "error": "Esta ventana no tiene la cola de descargas."}),
            },
            "library_open" => match self.index.path_of(p.get("item_id").and_then(Value::as_str).unwrap_or("")) {
                Some(path) => crate::photos::open(&path, p.get("with").and_then(Value::as_bool).unwrap_or(false)),
                None => json!({"ok": false, "error": "Ese archivo ya no está."}),
            },
            _ => return self.music_call(method, p),
        };
        Ok(out)
    }

    fn on_disk_change(&self, f: Box<dyn Fn() + Send + Sync>) {
        self.listeners.lock().unwrap_or_else(|e| e.into_inner()).push(f);
    }

    fn music_call(&self, method: &str, p: Value) -> Result<Value, String> {
        let s = |k: &str| p.get(k).and_then(Value::as_str).unwrap_or("").to_string();
        let ids = ids_of(&p);
        let out = match method {
            // a backup imported or undone: plays, folders and favourites read again from disk
            "data_reloaded" => {
                self.music().store.reset();
                self.index.refresh();
                self.index.refresh_meta();
                *self.cache.borrow_mut() = None;
                *self.songs.borrow_mut() = None;
                self.dirty.store(true, Ordering::Relaxed);
                json!({"ok": true})
            }
            "library_redownload" | "library_upgrade_audio" if self.dl.is_some() => {
                let dl = self.dl.clone().unwrap();
                let r = if method == "library_redownload" {
                    self.redownload(&dl, &ids)
                } else {
                    self.upgrade(&dl, &ids, &s("preset_id"), p.get("audio_format").and_then(Value::as_str).unwrap_or("opus"))
                };
                *self.cache.borrow_mut() = None;
                r
            }
            "library_set_favorite" | "library_tag" | "library_delete" | "library_restore" | "library_deleted" | "library_forget" | "library_purge" => {
                let r = self.index.call(method, &p).ok_or_else(|| music_data::engine_unavailable(method))?;
                *self.cache.borrow_mut() = None;
                r
            }
            "library_refresh" => {
                // ↻: the index looks at the disk again, the plays are read again from their files
                self.index.overview(true);
                self.index.start_colors(self.colors_stop.clone());
                self.music().store.reset();
                *self.cache.borrow_mut() = None;
                json!({"ok": true})
            }
            "music_mirror_set" => {
                let songs = self.songs();
                let pid = s("playlist_id");
                let adopt = p.get("adopt").and_then(Value::as_bool).unwrap_or(false);
                let forbidden = self.forbidden();
                let r = self.music().mirror_set(&songs, &pid, &s("folder"), "copy", adopt, &forbidden);
                *self.cache.borrow_mut() = None;
                if r.get("ok").and_then(Value::as_bool) == Some(true) {
                    self.mirror_soon(&pid);
                }
                r
            }
            "music_mirror_sync" => {
                let pid = s("playlist_id");
                let allow = p.get("allow_remove").and_then(Value::as_bool).unwrap_or(false);
                let r = self.music().mirror_allow(&pid, allow);
                match r {
                    Ok(()) => {
                        self.mirror_soon(&pid);
                        json!({"ok": true})
                    }
                    Err(e) => json!({"ok": false, "error": e}),
                }
            }
            "music_mirror_off" => {
                let ok = self.music().mirror_off(&s("playlist_id"));
                *self.cache.borrow_mut() = None;
                json!({"ok": ok})
            }
            "music_mirror_open" => {
                let r = self.music().mirror_folder(&s("playlist_id"));
                match r {
                    Ok(folder) => {
                        // never in a test copy: Explorer would take the foreground
                        if std::env::var_os("BAKIN_HOME").is_none() {
                            let _ = std::process::Command::new("explorer.exe").arg(&folder).spawn();
                        }
                        json!({"ok": true})
                    }
                    Err(e) => json!({"ok": false, "error": e}),
                }
            }
            "music_mirror_poll" => {
                let events = self.mirrors.events.lock().map(|mut e| std::mem::take(&mut *e)).unwrap_or_default();
                json!({"events": events, "busy": self.mirrors.busy.load(Ordering::SeqCst) > 0})
            }
            // music and pictures (QA C1014): the file's folder, the file selected; a test copy
            // writes what it would open (`reveal-dry.jsonl`)
            "library_reveal" => match self.index.path_of(&s("item_id")) {
                Some(path) => bakin_core::reveal::reveal(&path, self.index.data_dir())?,
                None => return Err("Ese archivo ya no está.".into()),
            },
            // «Radio desde este tema» kept as a mix (QA C1021), and when a mix was last opened
            "music_radio_save" => {
                let now = self.music().now();
                let seed = s("id");
                if seed.is_empty() {
                    return Err("Ese tema ya no está.".into());
                }
                let id = self.music().radios.save_radio(&seed, &s("name"), now).map_err(|e| e.to_string())?;
                *self.cache.borrow_mut() = None;
                json!({"ok": true, "id": id})
            }
            "music_radio_remove" => {
                let ok = self.music().radios.remove(&s("id"));
                *self.cache.borrow_mut() = None;
                json!({"ok": ok})
            }
            "music_mix_used" => {
                let m = self.music();
                let now = m.now();
                m.radios.touch(&s("id"), now);
                drop(m);
                *self.cache.borrow_mut() = None;
                json!({"ok": true})
            }
            "music_playlist_get" => {
                let pl = self.music().playlists.get(&s("id")).ok_or("Esa playlist ya no existe.")?;
                json!({"id": pl.id, "name": pl.name, "kind": pl.kind, "rules": pl.rules, "ids": pl.ids})
            }
            "music_playlist_save" => {
                let now = self.music().now();
                let id = s("id");
                let rules = p.get("rules").filter(|r| !r.is_null());
                let pl = self.music().playlists.save((!id.is_empty()).then_some(id.as_str()), &s("name"), &s("kind"), rules, None, now)?;
                *self.cache.borrow_mut() = None;
                json!({"ok": true, "id": pl.id})
            }
            "music_playlist_add" => {
                let n = self.music().playlists.add(&s("id"), &ids)?;
                *self.cache.borrow_mut() = None;
                self.mirror_soon(&s("id"));
                json!({"added": n})
            }
            "music_playlist_remove" => {
                let n = self.music().playlists.remove(&s("id"), &ids);
                *self.cache.borrow_mut() = None;
                self.mirror_soon(&s("id"));
                json!({"removed": n})
            }
            "music_playlist_delete" => {
                let id = s("id");
                let pl = self.music().playlists.get(&id).ok_or("Esa playlist ya no existe.")?;
                self.music().playlists.delete(&id);
                *self.cache.borrow_mut() = None;
                json!({"ok": true, "playlist": {"id": pl.id, "name": pl.name, "kind": pl.kind, "ids": pl.ids, "rules": pl.rules}})
            }
            "music_playlist_restore" => {
                let pl = p.get("playlist").cloned().unwrap_or(Value::Null);
                let g = |k: &str| pl.get(k).and_then(Value::as_str).unwrap_or("").to_string();
                let now = self.music().now();
                let pids = ids_of(&pl);
                let rules = pl.get("rules").filter(|r| !r.is_null());
                self.music().playlists.save(None, &g("name"), &g("kind"), rules, Some(&pids), now)?;
                *self.cache.borrow_mut() = None;
                json!({"ok": true})
            }
            "music_playlist_export" => {
                let songs = self.songs();
                let (path, n) = self.music().export_playlist(&songs, &s("id"), &s("path"))?;
                json!({"ok": true, "path": path.display().to_string(), "count": n})
            }
            "music_rules_preview" => {
                let q = MusicQuery { view: "rules".into(), rules: p.get("rules").cloned().unwrap_or(Value::Null), ..MusicQuery::default() };
                json!({"count": self.query(&q).len()})
            }
            "music_dupes" => {
                let songs = self.songs();
                let with_plays = self.music().songs(&songs);
                music_data::dupes_of(&with_plays)
            }
            "music_dupes_resolve" => {
                let songs = self.songs();
                let drop: Vec<String> = p.get("drop").and_then(Value::as_array).map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_string)).collect()).unwrap_or_default();
                let keep = s("keep");
                let (gone, fav) = self.music().dupes_resolve(&songs, &keep, &drop)?;
                let r = self.index.delete(&gone);
                if fav {
                    self.index.set_favorite(&[keep], true);
                }
                *self.cache.borrow_mut() = None;
                r
            }
            "music_clean_preview" => {
                let mut pick = if ids.is_empty() { self.music().songs(&self.songs()) } else { self.by_ids(&ids) };
                self.with_file_tags(&mut pick);
                let mut v = music_data::clean_preview(&pick);
                // «Deshacer lo último» in the dialog (the web's cl-undo)
                v["undo"] = tagfix::TagFix::open(self.index.data_dir()).last_batch().map(|b| json!({"count": b.count})).unwrap_or(Value::Null);
                v
            }
            "music_clean_apply" => {
                // a song whose file changed after the list was read (another program wrote its
                // tags) is left alone: the user saw old tags
                let mut outside: Vec<(Value, String)> = Vec::new();
                let changes: Vec<tagfix::Change> = p
                    .get("changes")
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default()
                    .iter()
                    .filter_map(|c| {
                        let id = c.get("id")?.as_str()?.to_string();
                        let path = self.index.path_of(&id)?;
                        if let (Some(seen), Some(now)) = (c.get("mtime").and_then(Value::as_f64), mtime_of(&path)) {
                            if (now - seen).abs() > 1.0 {
                                outside.push((json!(id), "Cambió fuera de Bakin desde que abriste la lista: no se tocó.".into()));
                                return None;
                            }
                        }
                        let f = |k: &str| c.get(k).and_then(Value::as_str).map(|v| v.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(300).collect::<String>());
                        let year = match c.get("year") {
                            Some(Value::Number(n)) => Some(n.to_string()),
                            Some(Value::String(s)) if !s.trim().is_empty() => Some(s.trim().to_string()),
                            _ => None,
                        };
                        // `release`: that MusicBrainz release's cover, found by the run
                        let cover = c.get("release").and_then(Value::as_str).and_then(|r| self.lookups.cover(r));
                        Some(tagfix::Change { id: json!(id), path: path.display().to_string(), title: f("title"), artist: f("artist"), album: f("album"), year, cover })
                    })
                    .collect();
                let paths: Vec<String> = changes.iter().map(|c| c.path.clone()).collect();
                let now = self.music().now();
                // the song playing is left for later: Windows keeps it open
                let playing: HashSet<String> = self.index.path_of(&s("playing")).map(|p| p.display().to_string()).into_iter().collect();
                let mut r = tagfix::TagFix::open(self.index.data_dir()).apply(&bakin_core::music::tagwrite::LoftyTagger, &changes, &playing, now);
                r.failed.extend(outside);
                self.reread(&paths);
                let n = r.done.len();
                let pl = if n != 1 { "s" } else { "" };
                let mut msg = format!("{n} tema{pl} corregido{pl}.");
                if !r.skipped.is_empty() {
                    msg += " El que está sonando queda para después.";
                }
                if let Some((_, e)) = r.failed.first() {
                    msg += &format!(" {} no: {e}", r.failed.len());
                }
                let mut v = r.to_json();
                v["ok"] = json!(r.failed.is_empty());
                v["message"] = json!(msg);
                v
            }
            // MusicBrainz (β part 7): only with «Consultar MusicBrainz» on; title, artist and length
            "music_mb_start" => {
                let all = ids.is_empty() && p.get("all").and_then(Value::as_bool) == Some(true);
                let pick = if all { self.music().songs(&self.songs()) } else { self.by_ids(&ids) };
                let songs: Vec<crate::lookups::MbSong> = pick
                    .iter()
                    .map(|s| {
                        let (title, artist, raw) = lookup_names(s);
                        crate::lookups::MbSong { id: s.id.clone(), title, artist, duration: s.duration, before: (s.title.clone(), s.artist.clone(), s.album.clone()), raw, mtime: s.mtime }
                    })
                    .collect();
                self.lookups.mb_start(songs)
            }
            "music_mb_cancel" => self.lookups.mb_cancel(),
            "music_lookups_poll" => self.lookups.poll(),
            "music_lookups_enable" => self.lookups.enable(&s("what")),
            // LRCLIB (β part 7): only with «Buscar letras en LRCLIB» on; title, artist, album, length
            "music_lyrics_fetch" => {
                let Some(song) = self.by_ids(&[s("id")]).into_iter().next() else { return Ok(json!({"ok": false, "error": "Ese tema ya no está."})) };
                let (title, artist, _) = lookup_names(&song);
                let ly = crate::lookups::LySong { id: song.id.clone(), path: song.path.clone().into(), title, artist, album: song.album.clone(), duration: song.duration };
                self.lookups.lyrics_fetch(ly, p.get("auto").and_then(Value::as_bool).unwrap_or(false))
            }
            "music_tags_undo" => {
                let r = tagfix::TagFix::open(self.index.data_dir()).undo(&bakin_core::music::tagwrite::LoftyTagger, None);
                self.reread(&[]);
                self.index.refresh();
                r.to_json()
            }
            _ => return Err(music_data::engine_unavailable(method)),
        };
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A data folder of its own under the system's temp (removed at the end).
    struct Dir(std::path::PathBuf);
    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn the_players_plays_and_skips_are_written_by_the_music_core() {
        let d = Dir(std::env::temp_dir().join(format!("bakin-counts-{}-{}", std::process::id(), bakin_core::music::now() as u64)));
        let music = d.0.join("music");
        std::fs::create_dir_all(&music).unwrap();
        // what the old app left for the engine: added once, then gone
        std::fs::write(music.join("plays-pending.jsonl"), "{\"id\": \"a\", \"at\": 100}\n").unwrap();
        std::fs::write(music.join("skips-pending.jsonl"), "{\"id\": \"b\", \"at\": 100}\n").unwrap();
        let counts = Counts { music: Arc::new(Mutex::new(Music::open(&d.0))), dirty: Arc::default() };
        counts.played("a");
        counts.played("a");
        counts.played("");
        counts.skipped("b");
        assert!(counts.dirty.load(Ordering::Relaxed));
        assert!(!music.join("plays-pending.jsonl").exists() && !music.join("skips-pending.jsonl").exists());
        let read = |f: &str| -> Value { serde_json::from_slice(&std::fs::read(music.join(f)).unwrap()).unwrap() };
        assert_eq!(read("plays.json")["a"]["n"], 3);
        assert_eq!(read("skips.json")["b"]["n"], 2);
        let log = std::fs::read_to_string(music.join("plays-log.jsonl")).unwrap();
        assert_eq!(log.lines().count(), 3);
        // a store opened afresh (what Python does) reads the same numbers
        let mut again = Music::open(&d.0);
        assert_eq!(again.store.count("a").n, 3);
        assert_eq!(again.store.skip_counts()["b"], 2);
        // nothing pending is written any more
        assert!(!music.join("plays-pending.jsonl").exists() && !music.join("skips-pending.jsonl").exists());
    }

    #[test]
    fn a_song_that_lands_in_the_folder_shows_in_the_list() {
        // QA C85 (B3 follow-up): a song copied in from Explorer (or finished by a download) never
        // showed in Música: the songs were kept per folders' generation, not per rescan
        let d = Dir(std::env::temp_dir().join(format!("bakin-songs-{}-{}", std::process::id(), bakin_core::music::now() as u64)));
        let home = d.0.join("home");
        let dl = d.0.join("dl");
        let mus = dl.join("Música");
        std::fs::create_dir_all(&home).unwrap();
        std::fs::create_dir_all(&mus).unwrap();
        std::fs::write(mus.join(".bakin-media.json"), r#"{"preset": "Música"}"#).unwrap();
        std::fs::write(mus.join("Uno.mp3"), [0u8; 64]).unwrap();
        std::fs::write(home.join("ui-settings.json"), json!({"out_dir": dl.to_string_lossy()}).to_string()).unwrap();
        let lib = CoreLibrary::open(&home, Arc::default());
        assert_eq!(lib.songs().len(), 1);
        std::fs::write(mus.join("Dos.mp3"), [0u8; 64]).unwrap();
        lib.index.refresh();
        assert_eq!(lib.songs().len(), 2, "the new song is in the list");
        std::fs::remove_file(mus.join("Uno.mp3")).unwrap();
        lib.index.refresh();
        assert_eq!(lib.songs().len(), 1, "the gone one left it");
        lib.colors_stop.store(true, Ordering::Relaxed);
    }
}
