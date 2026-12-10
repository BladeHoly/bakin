//! The Música views, artists/albums, the sidebar's overview, statistics, duplicates and the
//! playlist actions around them (`service.py` `_query`, `music_overview`, `music_groups`,
//! `music_stats`, `music_dupes`, `music_playlist_export`, `music_mirror_*`; PLAN-1.0 U1a/U1b).
//!
//! [`Music`] ties the files of the data folder (plays, playlists, the tag backup) to the songs
//! the index lists ([`Library`]). Its answers are the engine's: the same songs in the same
//! order, the same JSON keys where it hands JSON over.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use serde_json::{json, Map, Value};

use super::files::{self, py_str};
use super::mirror::{self, MirrorError, MirrorResult};
use super::mixes::{self, main_artist, Mix};
use super::playlists::{self, Playlists};
use super::radios::{self, Radios};
use super::store::{Count, Store};
use super::text::casefold;
use super::{dupes, loudness, Library, Song, MAX_QUEUE};

// --------------------------------------------------------------- albums (QA C914)

/// An album's name for grouping: its letters and digits, casefolded, so «…and all the pieces
/// matter» and «... and all the pieces matter» are one album (`music.album_fold`).
pub fn album_fold(album: &str) -> String {
    let f = casefold(album);
    let k: String = f.chars().filter(|c| c.is_alphanumeric()).collect();
    if k.is_empty() {
        f.trim().to_string()
    } else {
        k
    }
}

/// Songs of one album in one folder by this many different main artists are a compilation (a
/// soundtrack): one card, «Varios artistas», instead of one per artist
/// (`music.COMPILATION_ARTISTS`).
pub const COMPILATION_ARTISTS: usize = 3;

/// «Escuchadas hace poco»: the last songs played, not all of them (music.RECENT_MAX, C925).
pub const RECENT_MAX: usize = 100;

/// The album-artist tags that say «a compilation» (`music.VARIOUS_ARTISTS`).
pub const VARIOUS_ARTISTS: [&str; 16] = [
    "various artists", "various", "varios artistas", "varios", "artistas varios", "va", "v.a.", "v/a",
    "vários artistas", "artistes divers", "verschiedene interpreten", "verschiedene künstler", "compilation",
    "compilación", "compilacion", "recopilatorio",
];

/// An album-artist tag that says «Various Artists» (`music.is_various_artist`).
pub fn is_various_artist(album_artist: &str) -> bool {
    let a = casefold(album_artist);
    VARIOUS_ARTISTS.contains(&a.trim())
}

/// A name as Artistas and Álbumes sort it: casefolded, without the symbols in front, so «(Hi-DRIVERS)»,
/// «*namirin» and «… And Justice» sort under their letters, not before «A» (C927; music.sort_name).
pub fn sort_name(name: &str) -> String {
    let f = casefold(name);
    let t = f.trim_start_matches(|c: char| !c.is_alphanumeric());
    if t.is_empty() {
        f
    } else {
        t.to_string()
    }
}

/// The folder a song is in, for grouping (casefolded, either slash; `music.folder_of`).
pub fn folder_of(path: &str) -> String {
    let p = path.replace('\\', "/");
    match p.rfind('/') {
        Some(i) => casefold(&p[..i]),
        None => String::new(),
    }
}

/// How the albums of some songs group (QA C914, C921): by album and main artist («Kanye West,
/// Kid Cudi» is Kanye West's); a compilation by album only. A compilation is songs that share
/// the album name and either a folder (3+ main artists there: a soundtrack) or a «Various
/// Artists» album-artist tag. Three artists' «Greatest Hits» in their own folders stay three
/// cards (`music.Albums`).
pub struct Albums {
    /// (album, folder) pairs that are a compilation.
    folders: HashSet<(String, String)>,
    /// Album names with a compilation somewhere.
    various: HashSet<String>,
}

impl Albums {
    pub fn of(songs: &[Song]) -> Albums {
        let mut by: HashMap<(String, String), HashSet<String>> = HashMap::new();
        let mut various = HashSet::new();
        for s in songs.iter().filter(|s| !s.album.trim().is_empty()) {
            let a = album_fold(&s.album);
            if is_various_artist(&s.album_artist) {
                various.insert(a.clone());
            }
            by.entry((a, folder_of(&s.path))).or_default().insert(main_artist(&s.artist));
        }
        let folders: HashSet<(String, String)> =
            by.into_iter().filter(|(_, a)| a.len() >= COMPILATION_ARTISTS).map(|(k, _)| k).collect();
        various.extend(folders.iter().map(|(a, _)| a.clone()));
        Albums { folders, various }
    }

    fn compiled(&self, s: &Song, a: &str) -> bool {
        is_various_artist(&s.album_artist) || self.folders.contains(&(a.to_string(), folder_of(&s.path)))
    }

    /// (album, artist) keys of a song's album card; the artist is "" for a compilation. None
    /// without an album.
    pub fn key(&self, s: &Song) -> Option<(String, String)> {
        if s.album.trim().is_empty() {
            return None;
        }
        let a = album_fold(&s.album);
        let artist = if self.compiled(s, &a) { String::new() } else { main_artist(&s.artist) };
        Some((a, artist))
    }

    /// Whether some compilation has this album name.
    pub fn is_various(&self, album: &str) -> bool {
        self.various.contains(&album_fold(album))
    }

    /// The album view's songs: a card's own (the compilation's for artist "", never another
    /// folder's same-name album), else that album by that main artist (`Albums.contains`).
    pub fn contains(&self, s: &Song, album: &str, artist: &str) -> bool {
        if !artist.is_empty() {
            return in_album(s, album, artist);
        }
        self.key(s) == Some((album_fold(album), String::new()))
    }
}

/// The album view's songs: that album, however it's spelled, by that main artist; every
/// artist's for a compilation's card (artist "") (`music.in_album`).
pub fn in_album(s: &Song, album: &str, artist: &str) -> bool {
    album_fold(&s.album) == album_fold(album) && (artist.is_empty() || main_artist(&s.artist) == main_artist(artist))
}

// --------------------------------------------------------------- filters

/// The library filters a music list can carry (the audio part of `library.query`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Filters {
    pub collections: Vec<String>,
    pub favorites: bool,
    pub tags: Vec<String>,
    pub low_quality: bool,
    pub q: String,
    /// new (default), old, name, size, title/artist/album (+ `_desc`), duration, bitrate,
    /// duration_asc, bitrate_asc.
    pub sort: String,
}

impl Filters {
    pub fn from_json(v: &Value) -> Filters {
        let list = |k: &str| v.get(k).and_then(Value::as_array).map(|a| a.iter().map(py_str).collect()).unwrap_or_default();
        let s = |k: &str| match v.get(k) {
            Some(x) if files::truthy(x) => py_str(x),
            _ => String::new(),
        };
        Filters {
            collections: list("collections"),
            favorites: v.get("favorites").is_some_and(files::truthy),
            tags: list("tags"),
            low_quality: v.get("low_quality").is_some_and(files::truthy),
            q: s("q"),
            sort: s("sort"),
        }
    }
}

/// `library.query(songs, filters)` for songs: filtered, then sorted.
pub fn filter_songs(songs: &[Song], f: &Filters) -> Vec<Song> {
    let cols: HashSet<&str> = f.collections.iter().map(String::as_str).collect();
    let tags: Vec<String> = f.tags.iter().map(|t| t.to_lowercase()).collect();
    let q = super::text::strip(&f.q).to_lowercase();
    let mut out: Vec<Song> = songs
        .iter()
        .filter(|it| cols.is_empty() || cols.contains(it.col.as_str()))
        .filter(|it| !f.favorites || it.fav)
        .filter(|it| {
            tags.is_empty() || {
                let mine: HashSet<String> = it.tags.iter().map(|t| t.to_lowercase()).collect();
                tags.iter().all(|t| mine.contains(t))
            }
        })
        .filter(|it| !f.low_quality || it.low_quality)
        .filter(|it| {
            q.is_empty()
                || it.name.to_lowercase().contains(&q)
                || it.tags.iter().any(|t| t.to_lowercase().contains(&q))
                || [&it.title, &it.artist, &it.album].iter().any(|v| v.to_lowercase().contains(&q))
        })
        .cloned()
        .collect();
    sort_library(&mut out, if f.sort.is_empty() { "new" } else { &f.sort });
    out
}

/// The sorts of `library.query`.
pub fn sort_library(out: &mut Vec<Song>, sort: &str) {
    use std::cmp::Ordering;
    let f = |a: f64, b: f64| a.partial_cmp(&b).unwrap_or(Ordering::Equal);
    let base = sort.strip_suffix("_desc").unwrap_or(sort);
    match sort {
        "old" => out.sort_by(|a, b| f(a.date, b.date).then_with(|| a.rel.cmp(&b.rel))),
        "name" => out.sort_by_cached_key(|i| i.name.to_lowercase()),
        "size" => out.sort_by(|a, b| f(b.size.unwrap_or(0.0), a.size.unwrap_or(0.0))),
        _ if ["title", "artist", "album"].contains(&base) => {
            // empty values last (both ways); then album and title so albums keep a stable order
            let field = |i: &Song| match base {
                "title" => i.title.clone(),
                "artist" => i.artist.clone(),
                _ => i.album.clone(),
            };
            let (mut full, empty): (Vec<Song>, Vec<Song>) = out.drain(..).partition(|i| !field(i).is_empty());
            let key = |i: &Song| {
                (casefold(&field(i)), casefold(&i.album), casefold(if i.title.is_empty() { &i.name } else { &i.title }))
            };
            full.sort_by_cached_key(key);
            if sort.ends_with("_desc") {
                // Python's sorted(reverse=True) keeps equal items in their order
                full = reverse_stable(full, key);
            }
            out.extend(full);
            out.extend(empty);
        }
        "duration" | "bitrate" => {
            let v = |i: &Song| if sort == "duration" { i.duration } else { i.bitrate };
            out.sort_by(|a, b| v(a).is_none().cmp(&v(b).is_none()).then(f(v(b).unwrap_or(0.0), v(a).unwrap_or(0.0))));
        }
        "duration_asc" | "bitrate_asc" => {
            let v = |i: &Song| if sort == "duration_asc" { i.duration } else { i.bitrate };
            out.sort_by(|a, b| v(a).is_none().cmp(&v(b).is_none()).then(f(v(a).unwrap_or(0.0), v(b).unwrap_or(0.0))));
        }
        _ => out.sort_by(|a, b| f(b.date, a.date).then_with(|| a.rel.cmp(&b.rel))),
    }
}

/// Sorted ascending already; descending with equal keys kept in their order.
fn reverse_stable<K: Ord>(items: Vec<Song>, key: impl Fn(&Song) -> K) -> Vec<Song> {
    let mut groups: Vec<Vec<Song>> = vec![];
    let mut last: Option<K> = None;
    for it in items {
        let k = key(&it);
        if last.as_ref() == Some(&k) {
            groups.last_mut().unwrap().push(it);
        } else {
            groups.push(vec![it]);
            last = Some(k);
        }
    }
    groups.into_iter().rev().flatten().collect()
}

// --------------------------------------------------------------- views

/// A Música view (`filters["music"]`): `{"view", "value", "artist", "ids", "rules"}`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct View {
    /// songs, top, recent, never, favorites, artist, album, playlist, mix, queue, rules, added, radio
    pub view: String,
    pub value: String,
    pub artist: String,
    pub ids: Vec<String>,
    pub rules: Value,
}

impl View {
    pub fn of(view: &str) -> View {
        View { view: view.into(), ..View::default() }
    }

    pub fn with(view: &str, value: &str) -> View {
        View { view: view.into(), value: value.into(), ..View::default() }
    }

    pub fn from_json(v: &Value) -> View {
        let s = |k: &str| match v.get(k) {
            Some(x) if files::truthy(x) => py_str(x),
            _ => String::new(),
        };
        View {
            view: s("view"),
            value: s("value"),
            artist: s("artist"),
            ids: v.get("ids").and_then(Value::as_array).map(|a| a.iter().map(py_str).collect()).unwrap_or_default(),
            rules: v.get("rules").cloned().unwrap_or(Value::Null),
        }
    }
}

/// The music core over one data folder.
pub struct Music {
    data_dir: PathBuf,
    pub store: Store,
    pub playlists: Playlists,
    /// The radios the user made and when each mix was last opened (QA C1021).
    pub radios: Radios,
    clock: Box<dyn Fn() -> f64 + Send + Sync>,
}

impl Music {
    pub fn open(data_dir: &Path) -> Music {
        Music::with_clock(data_dir, super::now)
    }

    /// With another clock (tests; `BAKIN_FAKE_CLOCK`).
    pub fn with_clock(data_dir: &Path, clock: impl Fn() -> f64 + Send + Sync + 'static) -> Music {
        Music {
            data_dir: data_dir.to_path_buf(),
            store: Store::open(data_dir),
            playlists: Playlists::open(data_dir),
            radios: Radios::open(data_dir),
            clock: Box::new(clock),
        }
    }

    pub fn data_dir(&self) -> &Path {
        &self.data_dir
    }

    pub fn now(&self) -> f64 {
        (self.clock)()
    }

    /// `music_played(id)`: one more play, now.
    pub fn record_play(&mut self, id: &str) -> Count {
        let now = self.now();
        self.store.record_play(id, now)
    }

    /// Every song of the library with its plays.
    pub fn songs(&mut self, lib: &dyn Library) -> Vec<Song> {
        let plays = self.store.plays().clone();
        lib.songs()
            .into_iter()
            .map(|mut s| {
                let p = plays.get(&s.id);
                s.plays = p.and_then(|p| p.get("n")).and_then(files::py_int).unwrap_or(0);
                s.last_played = p.and_then(|p| p.get("last")).and_then(files::py_float).unwrap_or(0.0);
                s
            })
            .collect()
    }

    /// The day's mixes over `songs` (with their plays), from the play log of the last 90
    /// days, the skips and the loudness scan.
    pub fn mixes(&mut self, songs: &[Song]) -> Vec<Mix> {
        let now = self.now();
        let log = self.store.play_log(now - 90.0 * 86400.0);
        let skipped = self.store.skip_counts();
        let measured = loudness::load(&self.data_dir);
        let mut out = mixes::mixes(songs, now, &log, &skipped, &measured);
        // the radios the user made (QA C1021): a mix each, with the songs of its radio today
        let saved = self.radios.list();
        if !saved.is_empty() {
            let year = self.store.play_log(now - 365.0 * 86400.0);
            for r in saved {
                let ids: Vec<String> = mixes::radio(songs, &r.seed, now, &year).into_iter().map(|s| s.id.clone()).collect();
                if ids.is_empty() {
                    continue; // its song is gone
                }
                let desc = "Una radio que hiciste desde un tema: él, más de su artista y lo que suele sonar cerca.".to_string();
                out.push(Mix { id: r.id(), name: r.name.clone(), desc, ids });
            }
        }
        // the last one opened (or made) first
        radios::order(&mut out, |m| m.id.as_str(), &self.radios.used());
        out
    }

    /// `_query(filters)` with a music view: the songs of a list, in order.
    pub fn query(&mut self, lib: &dyn Library, f: &Filters, view: &View) -> Vec<Song> {
        let songs = self.songs(lib);
        self.query_songs(&songs, f, view)
    }

    fn query_songs(&mut self, songs: &[Song], f: &Filters, view: &View) -> Vec<Song> {
        let v = view.view.as_str();
        let value = view.value.as_str();
        let ordered = ["top", "recent", "playlist", "mix", "rules", "added", "queue"].contains(&v);
        let base = filter_songs(songs, &Filters { sort: if ordered { "new".into() } else { f.sort.clone() }, ..f.clone() });
        let by_id = || base.iter().map(|i| (i.id.as_str(), i)).collect::<HashMap<&str, &Song>>();
        let pick = |ids: &mut dyn Iterator<Item = &str>| {
            let m = by_id();
            ids.filter_map(|i| m.get(i).map(|s| (*s).clone())).collect::<Vec<Song>>()
        };
        match v {
            "top" => playlists::sort_items(base.iter().filter(|i| i.plays != 0).cloned().collect(), "plays", ""),
            "recent" => {
                // the last ones played, not every song ever played (C925)
                let mut v = playlists::sort_items(base.iter().filter(|i| i.last_played != 0.0).cloned().collect(), "last_played", "");
                v.truncate(RECENT_MAX);
                v
            }
            "never" => base.into_iter().filter(|i| i.plays == 0).collect(),
            "favorites" => base.into_iter().filter(|i| i.fav).collect(),
            "artist" => {
                let want = casefold(value);
                base.into_iter().filter(|i| casefold(&i.artist) == want).collect()
            }
            "album" => {
                let albums = Albums::of(&base);
                base.iter().filter(|i| albums.contains(i, value, &view.artist)).cloned().collect()
            }
            "playlist" => match self.playlists.get(value) {
                None => vec![],
                Some(pl) if pl.is_smart() => playlists::apply_rules(&base, &pl.rules, self.now()),
                Some(pl) => pick(&mut pl.ids.iter().map(String::as_str)),
            },
            "mix" => {
                let mix = self.mixes(songs).into_iter().find(|m| m.id == value);
                pick(&mut mix.iter().flat_map(|m| m.ids.iter().map(String::as_str)))
            }
            "queue" => pick(&mut view.ids.iter().map(String::as_str)), // the player's queue, in its order
            "rules" => playlists::apply_rules(&base, &view.rules, self.now()), // a smart playlist being edited
            "added" => playlists::sort_items(base, "new", ""),
            "radio" => {
                let now = self.now();
                let log = self.store.play_log(now - 365.0 * 86400.0);
                let ids: Vec<String> = mixes::radio(songs, value, now, &log).into_iter().map(|s| s.id.clone()).collect();
                pick(&mut ids.iter().map(String::as_str))
            }
            _ => base, // "songs"
        }
    }

    /// `music_overview()`: what the Música card in the sidebar shows.
    pub fn overview(&mut self, lib: &dyn Library) -> Value {
        let all = self.songs(lib);
        let songs = self.query_songs(&all, &Filters::default(), &View::of("songs"));
        let artists: HashSet<String> = songs.iter().filter(|i| !i.artist.is_empty()).map(|i| casefold(&i.artist)).collect();
        // the same albums as the Álbumes cards (C914, C919)
        let grouping = Albums::of(&songs);
        let albums: HashSet<(String, String)> = songs.iter().filter_map(|i| grouping.key(i)).collect();
        let mut lists = vec![];
        for p in self.playlists.list() {
            let n = self.query_songs(&all, &Filters::default(), &View::with("playlist", &p.id)).len();
            let mirror = p.mirror.as_ref().and_then(|m| m.get("folder")).map(py_str).unwrap_or_default();
            lists.push(json!({"id": p.id, "name": p.name, "kind": p.kind, "count": n, "rules": p.raw.get("rules"), "mirror": mirror}));
        }
        let mixes: Vec<Value> = self
            .mixes(&songs)
            .iter()
            .map(|m| json!({"id": m.id, "name": m.name, "desc": m.desc, "count": m.ids.len(), "saved": m.id.starts_with(radios::PREFIX)}))
            .collect();
        json!({
            "songs": songs.len(), "artists": artists.len(), "albums": albums.len(),
            "favorites": songs.iter().filter(|i| i.fav).count(),
            "played": songs.iter().filter(|i| i.plays != 0).count(),
            // «Escuchadas hace poco» lists at most RECENT_MAX (QA C1020: its number, before opening it)
            "recent": songs.iter().filter(|i| i.last_played != 0.0).count().min(RECENT_MAX),
            "never": songs.iter().filter(|i| i.plays == 0).count(),
            "playlists": lists, "mixes": mixes,
        })
    }

    /// `music_groups(by, filters)`: artists or albums of the songs of a list, with a song for
    /// the cover.
    pub fn groups(&mut self, lib: &dyn Library, by: &str, f: &Filters) -> Vec<Value> {
        let songs = self.query(lib, f, &View::of("songs"));
        let grouping = Albums::of(&songs);
        let mut order: Vec<(String, String)> = vec![];
        let mut groups: HashMap<(String, String), Map<String, Value>> = HashMap::new();
        for i in &songs {
            let name = if by == "album" { &i.album } else { &i.artist };
            // albums: by album and main artist, a compilation as one card (C914)
            let (key, various) = if by == "album" {
                match grouping.key(i) {
                    Some((a, artist)) => {
                        let various = artist.is_empty() && grouping.is_various(name);
                        ((a, artist), various)
                    }
                    None => ((String::new(), String::new()), false),
                }
            } else {
                ((casefold(name), String::new()), false)
            };
            let artist = if by == "album" && !name.is_empty() && !various { i.artist.clone() } else { String::new() };
            let g = groups.entry(key.clone()).or_insert_with(|| {
                order.push(key.clone());
                let mut g = json!({"name": name, "artist": artist, "count": 0, "duration": 0, "plays": 0, "cover_id": i.id});
                if various {
                    g["various"] = json!(true);
                }
                g.as_object().unwrap().clone()
            });
            let count = g["count"].as_i64().unwrap_or(0) + 1;
            let plays = g["plays"].as_i64().unwrap_or(0) + i.plays;
            g.insert("count".into(), json!(count));
            g.insert("plays".into(), json!(plays));
            if let Some(d) = i.duration.filter(|d| *d != 0.0) {
                // `+= duration or 0`: a float once a song has one, as in Python
                let cur = g["duration"].as_f64().unwrap_or(0.0);
                g.insert("duration".into(), files::float(cur + d));
            }
        }
        let mut out: Vec<Map<String, Value>> = order.iter().map(|k| groups[k].clone()).collect();
        out.sort_by_cached_key(|g| {
            let name = g["name"].as_str().unwrap_or("").to_string();
            (name.is_empty(), sort_name(&name), casefold(&name), casefold(g["artist"].as_str().unwrap_or("")))
        });
        out.into_iter().map(Value::Object).collect()
    }

    /// `music_stats(span)`: plays, minutes, top songs and artists, artists new in the span,
    /// plays by hour. Spans: week, month, year, all.
    pub fn stats(&mut self, lib: &dyn Library, span: &str) -> Value {
        let now = self.now();
        let days = match span {
            "week" => Some(7.0),
            "month" => Some(30.0),
            "year" => Some(365.0),
            _ => None,
        };
        let since = days.map(|d| now - d * 86400.0).unwrap_or(0.0);
        let log = self.store.play_log(0.0);
        let songs: HashMap<String, Song> = lib.songs().into_iter().map(|s| (s.id.clone(), s)).collect();
        let in_span: Vec<&(String, f64)> = log.iter().filter(|(_, at)| *at >= since).collect();
        let mut first_seen: Vec<(String, f64)> = vec![];
        let mut seen_artist: HashSet<String> = HashSet::new();
        for (i, at) in &log {
            let a = main_artist(songs.get(i).map(|s| s.artist.as_str()).unwrap_or(""));
            if !a.is_empty() && seen_artist.insert(a.clone()) {
                first_seen.push((a, *at));
            }
        }
        let mut count: Vec<(String, i64)> = vec![];
        let mut index: HashMap<String, usize> = HashMap::new();
        let mut minutes = 0.0;
        for (i, _) in &in_span {
            match index.get(i) {
                Some(&n) => count[n].1 += 1,
                None => {
                    index.insert(i.clone(), count.len());
                    count.push((i.clone(), 1));
                }
            }
            minutes += songs.get(i).and_then(|s| s.duration).unwrap_or(0.0) / 60.0;
        }
        let mut by_artist: Vec<(String, Map<String, Value>)> = vec![];
        for (i, n) in &count {
            let Some(it) = songs.get(i).filter(|s| !s.artist.is_empty()) else { continue };
            let key = main_artist(&it.artist);
            match by_artist.iter_mut().find(|(k, _)| *k == key) {
                Some((_, e)) => {
                    let p = e["plays"].as_i64().unwrap_or(0) + n;
                    e.insert("plays".into(), json!(p));
                }
                None => {
                    let shown = super::text::strip(it.artist.split(',').next().unwrap_or("")).to_string();
                    by_artist.push((key, json!({"artist": shown, "plays": n, "id": i}).as_object().unwrap().clone()));
                }
            }
        }
        let mut top: Vec<&(String, i64)> = count.iter().filter(|(i, _)| songs.contains_key(i)).collect();
        top.sort_by(|a, b| b.1.cmp(&a.1));
        let top_songs: Vec<Value> = top
            .iter()
            .take(10)
            .map(|(i, n)| {
                let s = &songs[i];
                let title = if s.title.is_empty() { s.stem().to_string() } else { s.title.clone() };
                json!({"id": i, "plays": n, "title": title, "artist": s.artist})
            })
            .collect();
        let mut top_artists: Vec<&Map<String, Value>> = by_artist.iter().map(|(_, e)| e).collect();
        top_artists.sort_by(|a, b| b["plays"].as_i64().cmp(&a["plays"].as_i64()));
        let mut new_artists: Vec<String> = first_seen
            .iter()
            .filter(|(a, t)| *t >= since && by_artist.iter().any(|(k, _)| k == a))
            .filter_map(|(a, _)| by_artist.iter().find(|(k, _)| k == a).map(|(_, e)| py_str(&e["artist"])))
            .collect::<HashSet<String>>()
            .into_iter()
            .collect();
        new_artists.sort();
        let mut hours = [0i64; 24];
        for (_, at) in &in_span {
            hours[super::local_hour(*at) as usize] += 1;
        }
        json!({
            "span": span, "plays": in_span.len(), "minutes": minutes.round_ties_even() as i64,
            "songs": count.len(), "since_log": log.first().map(|(_, at)| files::float(*at)),
            "top_songs": top_songs,
            "top_artists": top_artists.into_iter().take(10).cloned().collect::<Vec<_>>(),
            "new_artists": new_artists, "hours": hours,
        })
    }

    /// `music_dupes()`: groups of the same song, the best copy first, with what the dialog shows.
    pub fn dupes(&mut self, lib: &dyn Library) -> Vec<Value> {
        let songs = self.songs(lib);
        let by_id: HashMap<&str, &Song> = songs.iter().map(|s| (s.id.as_str(), s)).collect();
        dupes::groups(&songs)
            .into_iter()
            .map(|g| {
                let items: Vec<Value> = g
                    .items
                    .iter()
                    .map(|i| {
                        let it = by_id[i.as_str()];
                        let o = |x: Option<f64>| x.map(files::float).unwrap_or(Value::Null);
                        json!({"id": it.id, "name": it.name, "title": it.title, "artist": it.artist, "album": it.album,
                               "duration": o(it.duration), "codec": it.codec, "bitrate": o(it.bitrate), "lossless": it.lossless,
                               "size": o(it.size), "fav": it.fav, "path": it.path, "plays": it.plays})
                    })
                    .collect();
                let mut v = g.to_json();
                v["items"] = Value::Array(items);
                v
            })
            .collect()
    }

    /// `music_dupes_resolve(keep, drop)`, the music part: the others' plays and playlist places
    /// go to the one kept. Returns the ids to delete and whether the kept one should become a
    /// favourite (the index does both: the Recycle Bin and `.bakin-meta.json`).
    pub fn dupes_resolve(&mut self, lib: &dyn Library, keep: &str, drop: &[String]) -> Result<(Vec<String>, bool), String> {
        let songs: HashMap<String, Song> = lib.songs().into_iter().map(|s| (s.id.clone(), s)).collect();
        let Some(kept) = songs.get(keep) else { return Err("Ese tema ya no está.".into()) };
        let drop: Vec<String> = drop.iter().filter(|d| songs.contains_key(*d) && *d != keep).cloned().collect();
        let fav = drop.iter().any(|d| songs[d].fav);
        for d in &drop {
            self.store.move_plays(d, keep);
            self.playlists.rename_ids(d, keep);
        }
        Ok((drop, fav && !kept.fav))
    }

    /// `music_playlist_export(pid, path)`: the playlist as `.m3u8` where the user chose.
    pub fn export_playlist(&mut self, lib: &dyn Library, pid: &str, path: &str) -> Result<(PathBuf, usize), String> {
        if self.playlists.get(pid).is_none() {
            return Err("Esa playlist ya no existe.".into());
        }
        let mut dest = PathBuf::from(path);
        let Some(name) = dest.file_name().map(|n| n.to_string_lossy().into_owned()).filter(|n| !n.is_empty()) else {
            return Err("Elige dónde guardar la playlist.".into());
        };
        let ext = Path::new(&name).extension().map(|e| e.to_string_lossy().to_lowercase());
        if ext.is_none() || name.starts_with('.') && !name[1..].contains('.') {
            dest.set_file_name(format!("{name}.m3u8"));
        } else if ext.as_deref() != Some("m3u8") {
            return Err("La playlist se guarda como .m3u8.".into()); // never another kind of file (QA C138)
        }
        let items = self.query(lib, &Filters::default(), &View::with("playlist", pid));
        let text = playlists::m3u8(&items);
        let text = if cfg!(windows) { text.replace('\n', "\r\n") } else { text };
        std::fs::write(&dest, text).map_err(|e| format!("No se pudo guardar: {e}"))?;
        Ok((dest, items.len()))
    }

    // ----------------------------------------------------------- mirror folders

    /// `music_mirror_set(pid, folder, mode, adopt)`: keep `folder` equal to the playlist.
    /// `forbidden` are the library's music folders. A folder with things in it is only taken
    /// when the user said so (`adopt`): `{"ok": false, "needs_adopt": true}` asks.
    pub fn mirror_set(&mut self, lib: &dyn Library, pid: &str, folder: &str, mode: &str, adopt: bool, forbidden: &[PathBuf]) -> Value {
        if self.playlists.get(pid).is_none() {
            return json!({"ok": false, "error": "Esa playlist ya no existe."});
        }
        let target = PathBuf::from(folder);
        if !target.is_absolute() {
            return json!({"ok": false, "error": "Usa una ruta completa."});
        }
        let songs = self.query(lib, &Filters::default(), &View::with("playlist", pid));
        match mirror::plan(&songs, &target, mode, forbidden, adopt) {
            Err(MirrorError(e)) => {
                let busy = target.is_dir()
                    && mirror::read_manifest(&target).is_none()
                    && std::fs::read_dir(&target).map(|mut d| d.next().is_some()).unwrap_or(false);
                if !adopt && busy {
                    json!({"ok": false, "needs_adopt": true, "error": e})
                } else {
                    json!({"ok": false, "error": e})
                }
            }
            Ok(p) => {
                let conf = json!({"folder": target.to_string_lossy(), "mode": mode, "remove_ok": false, "adopt": adopt});
                self.playlists.set_mirror(pid, conf.as_object().cloned());
                json!({"ok": true, "copy": p.copy.len(), "folder": target.to_string_lossy()})
            }
        }
    }

    /// `music_mirror_off(pid)`: stops mirroring; what's in the folder stays.
    pub fn mirror_off(&mut self, pid: &str) -> bool {
        self.playlists.set_mirror(pid, None)
    }

    /// `music_mirror_sync(pid, allow_remove)`: the user's yes to removing, the first time.
    /// The caller then runs [`Music::mirror_run`] (Python's timer; the shell's scheduler tick).
    pub fn mirror_allow(&mut self, pid: &str, allow_remove: bool) -> Result<(), String> {
        let Some(mut conf) = self.playlists.get(pid).and_then(|p| p.mirror) else {
            return Err("Esa playlist no tiene carpeta espejo.".into());
        };
        if allow_remove && !conf.get("remove_ok").is_some_and(files::truthy) {
            conf.insert("remove_ok".into(), json!(true));
            self.playlists.set_mirror(pid, Some(conf));
        }
        Ok(())
    }

    /// `music_mirror_open(pid)`'s check: the playlist's own mirror folder, if it's there.
    pub fn mirror_folder(&self, pid: &str) -> Result<PathBuf, String> {
        let folder = self
            .playlists
            .get(pid)
            .and_then(|p| p.mirror)
            .and_then(|m| m.get("folder").map(py_str))
            .map(PathBuf::from)
            .filter(|f| f.is_absolute() && f.is_dir());
        folder.ok_or_else(|| "La carpeta espejo no está (¿un pendrive o el celular desconectado?).".into())
    }

    /// `_mirror_sync(pid)`: bring the mirror folder in line now. `None` when the playlist has
    /// no mirror; `Err` with the message to show when the folder isn't there or can't be used.
    /// Removing waits for the user's first yes (`ask_remove`).
    pub fn mirror_run(
        &mut self,
        lib: &dyn Library,
        pid: &str,
        forbidden: &[PathBuf],
        trash: &mut dyn FnMut(&[PathBuf]) -> Result<(), String>,
        progress: &mut dyn FnMut(usize, usize, &str),
        cancel: &dyn Fn() -> bool,
    ) -> Option<Result<(MirrorResult, usize), String>> {
        let conf = self.playlists.get(pid)?.mirror?;
        let folder = PathBuf::from(conf.get("folder").map(py_str).unwrap_or_default());
        if !folder.is_dir() {
            // a phone or a USB drive that isn't plugged in now: next time
            return Some(Err("La carpeta espejo no está conectada ahora.".into()));
        }
        let songs = self.query(lib, &Filters::default(), &View::with("playlist", pid));
        let mode = conf.get("mode").and_then(Value::as_str).unwrap_or("copy").to_string();
        let adopt = conf.get("adopt").is_some_and(files::truthy);
        let mut p = match mirror::plan(&songs, &folder, &mode, forbidden, adopt) {
            Ok(p) => p,
            Err(MirrorError(e)) => return Some(Err(e)),
        };
        if p.is_empty() {
            return Some(Ok((MirrorResult::default(), 0)));
        }
        let mut ask = 0;
        if !p.remove.is_empty() && !conf.get("remove_ok").is_some_and(files::truthy) {
            ask = p.remove.len();
            p.remove.clear();
        }
        Some(mirror::apply(&p, &folder, trash, progress, cancel).map(|r| (r, ask)).map_err(|MirrorError(e)| e))
    }

    /// The ids of a list, up to the player's limit (`music_tracks`' songs).
    pub fn track_ids(&mut self, lib: &dyn Library, f: &Filters, view: &View) -> Vec<String> {
        self.query(lib, f, view).into_iter().take(MAX_QUEUE).map(|s| s.id).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The `lib` fixture of test_music_views.py: four songs in «Musica».
    fn lib() -> Vec<Song> {
        let s = |n: u32, name: &str, title: &str, artist: &str, album: &str, codec: &str| Song {
            id: format!("c|{name}"),
            col: "c".into(),
            rel: name.into(),
            name: name.into(),
            path: format!("C:/Musica/{name}"),
            date: 1_700_000_000.0 + n as f64,
            title: title.into(),
            artist: artist.into(),
            album: album.into(),
            duration: Some(2.0),
            codec: codec.into(),
            ..Song::default()
        };
        vec![
            s(0, "Uno.opus", "Uno", "Alfa", "Primero", "opus"),
            s(1, "Dos.opus", "Dos", "Alfa", "Primero", "opus"),
            s(2, "Tres.opus", "Tres", "Beta", "Segundo", "opus"),
            s(3, "Cuatro.mp3", "Cuatro", "", "", "mp3"),
        ]
    }

    fn music() -> (tempfile::TempDir, Music) {
        let t = tempfile::tempdir().unwrap();
        let clock = std::sync::atomic::AtomicU64::new(1_800_000_000);
        let m = Music::with_clock(t.path(), move || clock.fetch_add(1, std::sync::atomic::Ordering::SeqCst) as f64);
        (t, m)
    }

    fn titles(m: &mut Music, lib: &Vec<Song>, view: View) -> Vec<String> {
        m.query(lib, &Filters::default(), &view).into_iter().map(|s| s.title).collect()
    }

    fn id(name: &str) -> String {
        format!("c|{name}")
    }

    // test_music_views.py::test_views_play_counts_artists_and_albums
    #[test]
    fn views_play_counts_artists_and_albums() {
        let (_t, mut m) = music();
        let lib = lib();
        for _ in 0..3 {
            m.record_play(&id("Tres.opus"));
        }
        m.record_play(&id("Uno.opus"));
        assert_eq!(titles(&mut m, &lib, View::of("top")), ["Tres", "Uno"]);
        assert_eq!(titles(&mut m, &lib, View::of("recent"))[0], "Uno");
        let mut never = titles(&mut m, &lib, View::of("never"));
        never.sort();
        assert_eq!(never, ["Cuatro", "Dos"]);
        let mut alfa = titles(&mut m, &lib, View::with("artist", "alfa"));
        alfa.sort();
        assert_eq!(alfa, ["Dos", "Uno"]);
        let album = View { artist: "Beta".into(), ..View::with("album", "Segundo") };
        assert_eq!(titles(&mut m, &lib, album), ["Tres"]);
        let groups = m.groups(&lib, "artist", &Filters::default());
        let got: Vec<(&str, i64, i64)> =
            groups.iter().map(|g| (g["name"].as_str().unwrap(), g["count"].as_i64().unwrap(), g["plays"].as_i64().unwrap())).collect();
        assert_eq!(got, [("Alfa", 2, 1), ("Beta", 1, 3), ("", 1, 0)]);
        let albums = m.groups(&lib, "album", &Filters::default());
        let got: Vec<(&str, &str)> = albums.iter().take(2).map(|g| (g["name"].as_str().unwrap(), g["artist"].as_str().unwrap())).collect();
        assert_eq!(got, [("Primero", "Alfa"), ("Segundo", "Beta")]);
        let ov = m.overview(&lib);
        let n = |k: &str| ov[k].as_u64().unwrap();
        assert_eq!((n("songs"), n("artists"), n("albums"), n("played"), n("never")), (4, 2, 2, 2, 2));
        // the player plays exactly the list on screen
        assert_eq!(m.track_ids(&lib, &Filters::default(), &View::of("top")), [id("Tres.opus"), id("Uno.opus")]);
    }

    // QA C914 / C919: a soundtrack is one card; an artist's album with guests stays theirs; the
    // overview counts the same albums as the cards (without «Sin álbum»)
    #[test]
    fn compilations_are_one_album_and_collaborations_stay_the_artists() {
        let (_t, mut m) = music();
        let s = |n: usize, artist: &str, album: &str| Song {
            id: format!("c|{n}.opus"),
            name: format!("{n}.opus"),
            title: format!("Tema {n}"),
            artist: artist.into(),
            album: album.into(),
            ..Song::default()
        };
        let wire = "...and all the pieces matter";
        let lib = vec![
            s(0, "Tom Waits", wire),
            s(1, "Steve Earle", "… and all the pieces matter"),
            s(2, "Paul Weller", wire),
            s(3, "Pablo", wire),
            s(4, "Kanye West", "808s & Heartbreak"),
            s(5, "Kanye West, Kid Cudi", "808s & Heartbreak"),
            s(6, "Kanye West feat. Mr Hudson", "808s & heartbreak"),
            s(7, "Queen", "Greatest Hits"),
            s(8, "ABBA", "Greatest Hits"),
            s(9, "Nadie", ""),
        ];
        let albums = m.groups(&lib, "album", &Filters::default());
        let got: Vec<(&str, &str, i64, bool)> = albums
            .iter()
            .map(|g| (g["name"].as_str().unwrap(), g["artist"].as_str().unwrap(), g["count"].as_i64().unwrap(), g.get("various").is_some()))
            .collect();
        assert_eq!(
            got,
            [
                ("808s & Heartbreak", "Kanye West", 3, false),
                (wire, "", 4, true), // under «a», not before the digits (C927)
                ("Greatest Hits", "ABBA", 1, false),
                ("Greatest Hits", "Queen", 1, false),
                ("", "", 1, false),
            ]
        );
        // a card opens its songs: every artist's for the compilation, the artist's own otherwise
        assert_eq!(titles(&mut m, &lib, View::with("album", "… And All The Pieces Matter")).len(), 4);
        let kanye = View { artist: "Kanye West".into(), ..View::with("album", "808s & Heartbreak") };
        assert_eq!(titles(&mut m, &lib, kanye).len(), 3);
        let queen = View { artist: "Queen".into(), ..View::with("album", "Greatest Hits") };
        assert_eq!(titles(&mut m, &lib, queen), ["Tema 7"]);
        let named = albums.iter().filter(|g| !g["name"].as_str().unwrap().is_empty()).count();
        assert_eq!(m.overview(&lib)["albums"].as_u64().unwrap() as usize, named);
    }

    // QA C921 (test_library_review.py::test_compilations_need_a_folder_or_a_various_artists_tag)
    #[test]
    fn compilations_need_a_folder_or_a_various_artists_tag() {
        let (_t, mut m) = music();
        let s = |n: usize, dir: &str, artist: &str, album: &str, album_artist: &str| Song {
            id: format!("c|{dir}/{n}.opus"),
            name: format!("{n}.opus"),
            path: format!(r"D:\Música\{dir}\{n}.opus"),
            title: format!("Tema {n}"),
            artist: artist.into(),
            album: album.into(),
            album_artist: album_artist.into(),
            ..Song::default()
        };
        let lib = vec![
            // three artists' «Greatest Hits», each in its own folder: three cards
            s(0, "Queen/Greatest Hits", "Queen", "Greatest Hits", ""),
            s(1, "Queen/Greatest Hits", "Queen", "Greatest Hits", ""),
            s(2, "ABBA/Greatest Hits", "ABBA", "Greatest Hits", ""),
            s(3, "Eagles", "Eagles", "Greatest Hits", ""),
            // a soundtrack in one folder: one card
            s(4, "The Wire", "Tom Waits", "...and all the pieces matter", ""),
            s(5, "The Wire", "Steve Earle", "… and all the pieces matter", ""),
            s(6, "The Wire", "Paul Weller", "...and all the pieces matter", ""),
            // «Various Artists» joins folders (a two-disc compilation)
            s(7, "Now/CD1", "Uno", "Now 99", "Various Artists"),
            s(8, "Now/CD2", "Dos", "Now 99", "VARIOS ARTISTAS"),
            // the same album name, a compilation elsewhere: Queen's «Live» stays Queen's
            s(9, "Live", "A", "Live", ""),
            s(10, "Live", "B", "Live", ""),
            s(11, "Live", "C", "Live", ""),
            s(12, "Queen/Live", "Queen", "Live", ""),
            // the feat. rule still holds in one folder
            s(13, "Kanye", "Kanye West", "808s", ""),
            s(14, "Kanye", "Kanye West feat. Mr Hudson", "808s", ""),
            s(15, "Kanye", "Kanye West, Kid Cudi", "808s", ""),
        ];
        let albums = m.groups(&lib, "album", &Filters::default());
        let got: Vec<(&str, &str, i64, bool)> = albums
            .iter()
            .map(|g| (g["name"].as_str().unwrap(), g["artist"].as_str().unwrap(), g["count"].as_i64().unwrap(), g.get("various").is_some()))
            .collect();
        assert_eq!(
            got,
            [
                ("808s", "Kanye West", 3, false),
                ("...and all the pieces matter", "", 3, true),
                ("Greatest Hits", "ABBA", 1, false),
                ("Greatest Hits", "Eagles", 1, false),
                ("Greatest Hits", "Queen", 2, false),
                ("Live", "", 3, true),
                ("Live", "Queen", 1, false),
                ("Now 99", "", 2, true),
            ]
        );
        // the compilation's card opens its own songs, not Queen's «Live» from another folder
        assert_eq!(titles(&mut m, &lib, View::with("album", "Live")), ["Tema 9", "Tema 10", "Tema 11"]);
        let queen = View { artist: "Queen".into(), ..View::with("album", "Live") };
        assert_eq!(titles(&mut m, &lib, queen), ["Tema 12"]);
        assert_eq!(titles(&mut m, &lib, View::with("album", "now 99")).len(), 2);
        assert_eq!(m.overview(&lib)["albums"], 8);
    }

    // QA C927 (test_library_review.py::test_artists_sort_under_their_letters)
    #[test]
    fn artists_sort_under_their_letters_not_their_symbols() {
        let (_t, mut m) = music();
        let lib: Vec<Song> = ["(Hi-DRIVERS)", "*namirin", "-Prey", "… And Justice", "Zoe", "ABBA", "50 Cent", "¿?"]
            .iter()
            .enumerate()
            .map(|(n, a)| Song { id: format!("c|{n}.opus"), name: format!("{n}.opus"), artist: a.to_string(), ..Song::default() })
            .collect();
        let got: Vec<String> = m.groups(&lib, "artist", &Filters::default()).iter().map(|g| g["name"].as_str().unwrap().to_string()).collect();
        assert_eq!(got, ["50 Cent", "ABBA", "… And Justice", "(Hi-DRIVERS)", "*namirin", "-Prey", "Zoe", "¿?"]);
        assert_eq!(sort_name("¿?"), "¿?");
    }

    // test_music_views.py::test_playlists_through_the_service_and_export
    #[test]
    fn playlists_through_the_views_and_export() {
        let (t, mut m) = music();
        let lib = lib();
        let pl = m.playlists.save(None, "Viaje", "list", None, None, m.now()).unwrap();
        let add = [id("Tres.opus"), id("Uno.opus"), "gone|x.opus".to_string()];
        assert_eq!(m.playlists.add(&pl.id, &add), Ok(3));
        assert_eq!(titles(&mut m, &lib, View::with("playlist", &pl.id)), ["Tres", "Uno"]); // its order; missing skipped
        let (path, count) = m.export_playlist(&lib, &pl.id, &t.path().join("viaje").to_string_lossy()).unwrap();
        assert_eq!(count, 2);
        assert!(path.to_string_lossy().ends_with("viaje.m3u8"));
        let text = std::fs::read_to_string(&path).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines[0], "#EXTM3U");
        assert!(lines[1].starts_with("#EXTINF:") && lines[1].contains("Beta - Tres"));
        assert!(lines[2].ends_with("Tres.opus"));
        let rules = json!({"rules": [{"field": "artist", "op": "is", "value": "alfa"}], "sort": "title"});
        let smart = m.playlists.save(None, "Alfa", "smart", Some(&rules), None, m.now()).unwrap();
        assert_eq!(titles(&mut m, &lib, View::with("playlist", &smart.id)), ["Dos", "Uno"]);
        let editing = View { rules: smart.rules.clone(), ..View::of("rules") };
        assert_eq!(m.query(&lib, &Filters::default(), &editing).len(), 2);
        let ov = m.overview(&lib);
        let lists: HashMap<&str, u64> =
            ov["playlists"].as_array().unwrap().iter().map(|p| (p["name"].as_str().unwrap(), p["count"].as_u64().unwrap())).collect();
        assert_eq!(lists, HashMap::from([("Viaje", 2), ("Alfa", 2)]));
        assert!(m.export_playlist(&lib, "nope", &t.path().join("x.m3u8").to_string_lossy()).is_err());
        // never another kind of file (QA C138)
        assert!(m.export_playlist(&lib, &pl.id, &t.path().join("x.exe").to_string_lossy()).is_err());
    }

    // test_music_views.py::test_queue_view_keeps_the_players_order
    #[test]
    fn queue_view_keeps_the_players_order() {
        let (_t, mut m) = music();
        let lib = lib();
        let ids = vec![id("Tres.opus"), id("Uno.opus"), "gone|x.opus".into(), id("Dos.opus")];
        assert_eq!(titles(&mut m, &lib, View { ids, ..View::of("queue") }), ["Tres", "Uno", "Dos"]);
    }

    // test_library_clean.py::test_stats_count_plays_minutes_and_artists
    #[test]
    fn stats_count_plays_minutes_and_artists() {
        let (_t, mut m) = music();
        let mut lib = lib();
        lib.truncate(2);
        lib[0] = Song { artist: "Artista A".into(), duration: Some(60.0), ..lib[0].clone() };
        lib[1] = Song { artist: "Artista B".into(), duration: Some(30.0), ..lib[1].clone() };
        for _ in 0..3 {
            m.record_play(&id("Uno.opus"));
        }
        m.record_play(&id("Dos.opus"));
        let st = m.stats(&lib, "week");
        assert_eq!((st["plays"].as_u64(), st["minutes"].as_i64()), (Some(4), Some(4))); // round(3 + 0.5) == 4
        assert_eq!((st["top_songs"][0]["title"].as_str(), st["top_songs"][0]["plays"].as_u64()), (Some("Uno"), Some(3)));
        let artists: Vec<&str> = st["top_artists"].as_array().unwrap().iter().map(|a| a["artist"].as_str().unwrap()).collect();
        assert_eq!(artists, ["Artista A", "Artista B"]);
        assert_eq!(st["new_artists"], json!(["Artista A", "Artista B"]));
        assert_eq!(st["hours"].as_array().unwrap().iter().map(|h| h.as_i64().unwrap()).sum::<i64>(), 4);
    }

    // test_library_clean.py::test_radio_view
    #[test]
    fn radio_view() {
        let (_t, mut m) = music();
        let lib: Vec<Song> = (0..6)
            .map(|n| Song {
                id: format!("c|{n}.opus"),
                name: format!("{n}.opus"),
                title: format!("T{n}"),
                artist: if n < 3 { "Mismo".into() } else { format!("Otro {n}") },
                ..Song::default()
            })
            .collect();
        let got = m.query(&lib, &Filters::default(), &View::with("radio", "c|0.opus"));
        assert_eq!(got[0].id, "c|0.opus");
        assert_eq!(got.len(), 6);
    }

    // test_library_clean.py::test_duplicates_keep_one_and_carry_its_history
    #[test]
    fn duplicates_keep_one_and_carry_its_history() {
        let (_t, mut m) = music();
        let base = Song { title: "Tema".into(), artist: "Artista".into(), duration: Some(2.0), col: "c".into(), ..Song::default() };
        let lib = vec![
            Song { id: id("a.mp3"), name: "a.mp3".into(), codec: "mp3".into(), bitrate: Some(128.0), ..base.clone() },
            Song { id: id("b.opus"), name: "b.opus".into(), codec: "opus".into(), title: "Tema (Official Video)".into(), fav: true, ..base },
        ];
        let groups = m.dupes(&lib);
        assert_eq!(groups.len(), 1);
        let (best, other) = (groups[0]["items"][0].clone(), groups[0]["items"][1].clone());
        assert_eq!(best["codec"], "opus");
        let other_id = other["id"].as_str().unwrap().to_string();
        m.record_play(&other_id);
        m.record_play(&other_id);
        let pl = m.playlists.save(None, "Lista", "list", None, Some(&[other_id.clone()]), m.now()).unwrap();
        let (drop, fav) = m.dupes_resolve(&lib, best["id"].as_str().unwrap(), &[other_id.clone()]).unwrap();
        assert_eq!((drop, fav), (vec![other_id], false)); // the kept one is already a favourite
        assert_eq!(m.store.count(best["id"].as_str().unwrap()).n, 2);
        assert_eq!(m.playlists.get(&pl.id).unwrap().ids, [best["id"].as_str().unwrap()]);
        assert!(m.dupes_resolve(&lib, "gone", &[]).is_err());
    }

    // test_music_views.py::test_playlist_mirror_folder (the service's part: set, ask, allow, run, off)
    #[test]
    fn playlist_mirror_folder() {
        let (t, mut m) = music();
        let lib_dir = t.path().join("Musica");
        std::fs::create_dir_all(&lib_dir).unwrap();
        let mut lib = lib();
        for s in lib.iter_mut() {
            let p = lib_dir.join(&s.name);
            std::fs::write(&p, s.name.as_bytes()).unwrap();
            s.path = p.to_string_lossy().into_owned();
        }
        let forbidden = vec![lib_dir.clone()];
        let pl = m.playlists.save(None, "Auto", "list", None, None, m.now()).unwrap();
        m.playlists.add(&pl.id, &[id("Uno.opus"), id("Tres.opus")]).unwrap();
        let car = t.path().join("auto");
        std::fs::create_dir_all(&car).unwrap();
        std::fs::write(car.join("mio.txt"), "x").unwrap();
        let folder = car.to_string_lossy().to_string();
        let first = m.mirror_set(&lib, &pl.id, &folder, "copy", false, &forbidden);
        assert_eq!((first["ok"].as_bool(), first["needs_adopt"].as_bool()), (Some(false), Some(true))); // ask first
        assert_eq!(m.mirror_set(&lib, &pl.id, &folder, "copy", true, &forbidden)["ok"], true);
        let trashed = std::cell::RefCell::new(vec![]);
        let mut trash = |ps: &[PathBuf]| {
            for p in ps {
                trashed.borrow_mut().push(p.file_name().unwrap().to_string_lossy().into_owned());
                std::fs::remove_file(p).unwrap();
            }
            Ok(())
        };
        let run = |m: &mut Music, trash: &mut dyn FnMut(&[PathBuf]) -> Result<(), String>| {
            m.mirror_run(&lib, &pl.id, &forbidden, trash, &mut |_, _, _| {}, &|| false)
        };
        let (res, _) = run(&mut m, &mut trash).unwrap().unwrap();
        assert_eq!(res.copied, 2);
        assert!(res.failed.is_empty());
        for n in ["Uno.opus", "Tres.opus", "playlist.m3u8", "mio.txt"] {
            assert!(car.join(n).exists(), "{n}");
        }
        assert_eq!(m.overview(&lib)["playlists"][0]["mirror"], folder.as_str());

        m.playlists.remove(&pl.id, &[id("Uno.opus")]);
        let (_, ask) = run(&mut m, &mut trash).unwrap().unwrap();
        assert_eq!(ask, 1);
        assert!(car.join("Uno.opus").exists() && trashed.borrow().is_empty());
        m.mirror_allow(&pl.id, true).unwrap();
        let (res, _) = run(&mut m, &mut trash).unwrap().unwrap();
        assert_eq!(res.removed, 1);
        assert_eq!(*trashed.borrow(), ["Uno.opus"]);
        assert!(car.join("mio.txt").exists());
        assert_eq!(run(&mut m, &mut trash).unwrap().unwrap().0.copied, 0); // nothing left to do

        assert!(m.mirror_off(&pl.id) && car.join("Tres.opus").exists());
        assert!(run(&mut m, &mut trash).is_none());
    }

    // test_music_views.py::test_mirror_open_only_its_own_folder (which folder; opening it is the shell's)
    #[test]
    fn mirror_open_only_its_own_folder() {
        let (t, m) = music();
        let pl = m.playlists.save(None, "Auto", "list", None, None, m.now()).unwrap();
        assert!(m.mirror_folder(&pl.id).is_err()); // no mirror
        let conf = |f: &Path| json!({"folder": f.to_string_lossy(), "mode": "copy"}).as_object().cloned();
        m.playlists.set_mirror(&pl.id, conf(&t.path().join("gone")));
        assert!(m.mirror_folder(&pl.id).is_err()); // unplugged
        m.playlists.set_mirror(&pl.id, conf(t.path()));
        assert_eq!(m.mirror_folder(&pl.id).unwrap(), t.path());
    }

    #[test]
    fn library_sorts_for_songs() {
        let mut v = lib();
        sort_library(&mut v, "artist");
        assert_eq!(v.iter().map(|s| s.title.as_str()).collect::<Vec<_>>(), ["Dos", "Uno", "Tres", "Cuatro"]);
        sort_library(&mut v, "artist_desc");
        assert_eq!(v.iter().map(|s| s.title.as_str()).collect::<Vec<_>>(), ["Tres", "Uno", "Dos", "Cuatro"]);
        let f = Filters { q: " ALFA ".into(), ..Filters::default() };
        assert_eq!(filter_songs(&lib(), &f).len(), 2);
    }
}
