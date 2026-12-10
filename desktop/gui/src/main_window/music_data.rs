//! Música's data (PLAN-1.0 α4 U5–U10): what the list, the grouped views, the statistics and the
//! dialogs read, and the actions they take, behind [`super::Library`].
//!
//! * [`MusicTrack`]: a song as the list shows it (from `bakin_core::music::Song` + its cover key).
//! * [`MusicQuery`]: the list asked for (`filters` + `filters.music` of the web's `libFilters()`).
//! * `Library::music_call(method, params)`: every action, by the engine's own method names
//!   (`library_set_favorite`, `music_playlist_save`…), so the window speaks the same language as
//!   the web page's `call()`. The real library answers from `bakin_core::index` + `music`; what
//!   Rust doesn't do yet goes to the engine (`music_upgrade`, MusicBrainz) and fails with its
//!   reason while the engine isn't in this binary.
//! * [`SampleMusic`]: the sample library (generated names, no file), the sidebar's numbers and the
//!   list the smoke and the comparison with the web need. Pure functions of the music core do its
//!   sorting, rules and duplicates: the same answers as the real one.

use std::collections::{HashMap, HashSet};

use bakin_core::music::views::{filter_songs, Filters};
use bakin_core::music::{dupes, playlists, tagclean, Song};
use gpui::SharedString;
use serde_json::{json, Value};

/// A song in the list.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MusicTrack {
    pub id: SharedString,
    pub path: SharedString,
    /// The file's name.
    pub name: SharedString,
    pub title: SharedString,
    pub artist: SharedString,
    pub album: SharedString,
    /// When it was added (unix seconds).
    pub date: f64,
    pub duration: Option<f64>,
    pub codec: SharedString,
    pub bitrate: Option<f64>,
    pub lossless: bool,
    pub low_quality: bool,
    pub fav: bool,
    pub plays: i64,
    pub last_played: f64,
    pub tags: Vec<SharedString>,
    /// It came from YouTube (`yt_id`): «Mejorar calidad» can download it again.
    pub yt: bool,
    /// The thumbnail's key (never a path: it goes in a URI).
    pub cover: Option<SharedString>,
}

impl MusicTrack {
    pub fn from_song(s: &Song, cover: Option<SharedString>, yt: bool) -> MusicTrack {
        MusicTrack {
            id: s.id.clone().into(),
            path: s.path.clone().into(),
            name: s.name.clone().into(),
            title: s.title.clone().into(),
            artist: s.artist.clone().into(),
            album: s.album.clone().into(),
            date: s.date,
            duration: s.duration,
            codec: s.codec.clone().into(),
            bitrate: s.bitrate,
            lossless: s.lossless,
            low_quality: s.low_quality,
            fav: s.fav,
            plays: s.plays,
            last_played: s.last_played,
            tags: s.tags.iter().map(|t| SharedString::from(t.clone())).collect(),
            yt,
            cover,
        }
    }

    /// The file's name without its extension.
    pub fn stem(&self) -> SharedString {
        match self.name.rfind('.') {
            Some(i) if i > 0 => self.name[..i].to_string().into(),
            _ => self.name.clone(),
        }
    }

    /// The title, or the file's name without extension (`it.title || stem`).
    pub fn shown_title(&self) -> SharedString {
        if self.title.trim().is_empty() { self.stem() } else { self.title.clone() }
    }

    /// `{CODEC} · {kbps} kbps` (`rowFor`'s `c-bitrate`).
    pub fn format_text(&self) -> SharedString {
        let codec = if self.codec.is_empty() {
            self.name.rsplit('.').next().filter(|e| *e != self.name.as_ref()).unwrap_or("").to_uppercase()
        } else {
            self.codec.to_uppercase()
        };
        match self.bitrate {
            Some(b) if b > 0.0 => format!("{codec} · {} kbps", b.round() as i64).into(),
            _ => codec.into(),
        }
    }

    /// What the player's `load` takes (`plTrack`).
    pub fn to_player(&self) -> Value {
        json!({"id": self.id.as_ref(), "path": self.path.as_ref(), "name": self.name.as_ref(), "title": self.title.as_ref(),
               "artist": self.artist.as_ref(), "album": self.album.as_ref(), "duration": self.duration, "fav": self.fav,
               "last_played": self.last_played})
    }
}

/// The list asked for: the space's place, search and sort (`libFilters()` + `filters.music`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MusicQuery {
    /// songs, favorites, top, recent, added, never, artist, album, playlist, mix, radio, rules.
    pub view: SharedString,
    pub value: SharedString,
    /// An album view's artist.
    pub artist: SharedString,
    pub collection: Option<SharedString>,
    pub q: SharedString,
    /// `library.query`'s sort (new, old, title, title_desc… duration_asc, bitrate_asc).
    pub sort: SharedString,
    pub low_quality: bool,
    /// A smart playlist being edited (`view: rules`).
    pub rules: Value,
}

impl MusicQuery {
    pub fn of(view: &str) -> MusicQuery {
        MusicQuery { view: view.to_string().into(), ..MusicQuery::default() }
    }

    /// `ORDERED`: the view fixes the order (the column heads don't sort).
    pub fn ordered(view: &str) -> bool {
        matches!(view, "top" | "recent" | "added" | "playlist" | "mix" | "queue" | "radio" | "rules")
    }

    pub fn filters(&self) -> Filters {
        Filters {
            collections: self.collection.iter().map(|c| c.to_string()).collect(),
            favorites: false,
            tags: vec![],
            low_quality: self.low_quality,
            q: self.q.to_string(),
            sort: self.sort.to_string(),
        }
    }

    pub fn view(&self) -> bakin_core::music::views::View {
        bakin_core::music::views::View {
            view: self.view.to_string(),
            value: self.value.to_string(),
            artist: self.artist.to_string(),
            ids: vec![],
            rules: self.rules.clone(),
        }
    }
}

/// An artist's or album's card (`music_groups`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MusicGroup {
    pub name: SharedString,
    pub artist: SharedString,
    pub count: usize,
    pub plays: i64,
    pub cover: Option<SharedString>,
    /// A compilation's card: songs by several artists, shown as «Varios artistas» (C914).
    pub various: bool,
}

impl MusicGroup {
    pub fn from_json(v: &Value, cover: impl Fn(&str) -> Option<SharedString>) -> MusicGroup {
        let s = |k: &str| SharedString::from(v.get(k).and_then(Value::as_str).unwrap_or("").to_string());
        MusicGroup {
            name: s("name"),
            artist: s("artist"),
            count: v.get("count").and_then(Value::as_u64).unwrap_or(0) as usize,
            plays: v.get("plays").and_then(Value::as_i64).unwrap_or(0),
            cover: v.get("cover_id").and_then(Value::as_str).and_then(cover),
            various: v.get("various").and_then(Value::as_bool).unwrap_or(false),
        }
    }
}

/// `music_stats(span)`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Stats {
    pub plays: i64,
    pub minutes: i64,
    pub songs: i64,
    /// When Bakin started keeping the time of each play.
    pub since_log: Option<f64>,
    /// (id, title, artist, plays)
    pub top_songs: Vec<(SharedString, SharedString, SharedString, i64)>,
    /// (artist, plays)
    pub top_artists: Vec<(SharedString, i64)>,
    pub new_artists: Vec<SharedString>,
    pub hours: [i64; 24],
}

impl Stats {
    pub fn from_json(v: &Value) -> Stats {
        let n = |k: &str| v.get(k).and_then(Value::as_i64).unwrap_or(0);
        let s = |x: &Value, k: &str| SharedString::from(x.get(k).and_then(Value::as_str).unwrap_or("").to_string());
        let mut hours = [0i64; 24];
        if let Some(a) = v.get("hours").and_then(Value::as_array) {
            for (i, h) in a.iter().take(24).enumerate() {
                hours[i] = h.as_i64().unwrap_or(0);
            }
        }
        let list = |k: &str| v.get(k).and_then(Value::as_array).cloned().unwrap_or_default();
        Stats {
            plays: n("plays"),
            minutes: n("minutes"),
            songs: n("songs"),
            since_log: v.get("since_log").and_then(Value::as_f64),
            top_songs: list("top_songs").iter().map(|x| (s(x, "id"), s(x, "title"), s(x, "artist"), x.get("plays").and_then(Value::as_i64).unwrap_or(0))).collect(),
            top_artists: list("top_artists").iter().map(|x| (s(x, "artist"), x.get("plays").and_then(Value::as_i64).unwrap_or(0))).collect(),
            new_artists: list("new_artists").iter().filter_map(|x| x.as_str().map(|a| SharedString::from(a.to_string()))).collect(),
            hours,
        }
    }
}

/// `(column, ▲/▼)` of the header → `library.query`'s sort (`COL_SORTS`).
pub fn sort_key(col: crate::bakin::SortColumn, order: crate::bakin::SortOrder) -> &'static str {
    use crate::bakin::{SortColumn as C, SortOrder as O};
    match (col, order) {
        (C::Title, O::Up) => "title",
        (C::Title, O::Down) => "title_desc",
        (C::Artist, O::Up) => "artist",
        (C::Artist, O::Down) => "artist_desc",
        (C::Album, O::Up) => "album",
        (C::Album, O::Down) => "album_desc",
        (C::Added, O::Down) => "new",
        (C::Added, O::Up) => "old",
        (C::Duration, O::Up) => "duration_asc",
        (C::Duration, O::Down) => "duration",
        (C::Format, O::Down) => "bitrate",
        (C::Format, O::Up) => "bitrate_asc",
    }
}

/// `ids` of a JSON call's params.
pub fn ids_of(p: &Value) -> Vec<String> {
    p.get("ids").and_then(Value::as_array).map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_string)).collect()).unwrap_or_default()
}

/// What «Limpiar títulos y artistas» proposes for these songs (`music_clean_preview`).
pub fn clean_preview(songs: &[Song]) -> Value {
    let rows: Vec<Value> = songs
        .iter()
        .filter_map(|s| {
            let p = tagclean::propose(s)?;
            Some(json!({"id": s.id, "path": s.path, "mtime": s.mtime,
                        "before": {"title": s.title, "artist": s.artist, "album": s.album},
                        "after": {"title": p.title, "artist": p.artist, "album": p.album.clone().unwrap_or_else(|| s.album.clone())},
                        "featuring": p.featuring, "confidence": p.confidence, "why": p.why}))
        })
        .collect();
    json!({"items": rows, "total": songs.len()})
}

/// `music_dupes` over songs (with their plays): the groups with what the dialog shows — what
/// tells the copies apart (file, folder, duration, size, quality, date added: C912) — and which
/// one stays (`keep`): the best quality (the music core's order), and among the copies as good
/// as it, the one in one of Bakin's own folders (the library) over a folder the user added.
pub fn dupes_of(songs: &[Song]) -> Value {
    let by_id: HashMap<&str, &Song> = songs.iter().map(|s| (s.id.as_str(), s)).collect();
    let groups: Vec<Value> = dupes::groups(songs)
        .into_iter()
        .map(|g| {
            let members: Vec<&Song> = g.items.iter().filter_map(|i| by_id.get(i.as_str()).copied()).collect();
            let items: Vec<Value> = members
                .iter()
                .map(|it| {
                    let folder = std::path::Path::new(&it.path).parent().map(|p| p.display().to_string()).unwrap_or_default();
                    json!({"id": it.id, "title": it.title, "artist": it.artist, "codec": it.codec, "bitrate": it.bitrate,
                           "lossless": it.lossless, "fav": it.fav, "plays": it.plays, "name": it.name, "folder": folder,
                           "duration": it.duration, "size": it.size, "date": it.date, "in_library": it.col.starts_with("md:")})
                })
                .collect();
            let keep = match members.first() {
                Some(best) => {
                    let rank = |s: &Song| {
                        let q = dupes::quality_rank(s);
                        (q.0, q.1)
                    };
                    let top = rank(best);
                    members.iter().position(|s| rank(s) == top && s.col.starts_with("md:")).unwrap_or(0)
                }
                None => 0,
            };
            let mut v = g.to_json();
            v["items"] = Value::Array(items);
            v["keep"] = json!(keep);
            v
        })
        .collect();
    Value::Array(groups)
}

// ------------------------------------------------------------------ the sample library

const ADJ: &[&str] = &[
    "Luces", "Marea", "Verano", "Ruido", "Cosas", "Kilómetro", "Canción", "Viento", "Noche", "Costa", "Postal", "Ruta",
    "Alba", "Sombra", "Río", "Fuego", "Calle", "Cielo", "Tarde", "Lluvia",
];
const NOUN: &[&str] = &[
    "de la avenida", "baja", "en Quilmes", "blanco", "que no dijimos", "cero", "para nadie", "norte", "larga", "lejana",
    "de enero", "del sur", "sin nombre", "de cristal", "en calma", "de papel", "del puerto", "dormida",
];
const FIRST: &[&str] = &["Los", "Clara", "Banda", "Orquesta", "Mateo", "Lucía", "Grupo", "Dúo", "Sofía", "Tomás", "Coro", "Trío"];
const LAST: &[&str] = &["Faroles", "Ríos", "Sintética", "del Sur", "Vidal", "Méndez", "Andino", "Paraná", "Luna", "Ferrer", "Estático", "Austral"];
const ALBUMS: &[&str] = &["Noches largas", "Costa", "Postales", "Estática", "Antes del alba", "Ruta 3", "Mar adentro", "Invierno"];
const FORMATS: &[(&str, f64, bool, bool)] = &[
    ("flac", 912.0, false, true),
    ("opus", 160.0, false, false),
    ("mp3", 128.0, true, false),
    ("m4a", 256.0, false, false),
    ("mp3", 96.0, true, false),
    ("opus", 251.0, false, false),
    ("flac", 1011.0, false, true),
    ("m4a", 129.0, true, false),
];

/// How many songs the sample library has (the sidebar's «Todo»).
pub const SAMPLE_SONGS: usize = 5214;

/// The `n`-th sample song, added `n` hours before `now`.
pub fn sample_song(n: usize, now: f64) -> Song {
    let artist = if n % 97 == 41 { String::new() } else { format!("{} {}", FIRST[n % FIRST.len()], LAST[(n / FIRST.len()) % LAST.len()]) };
    let title = format!("{} {}", ADJ[(n / 3) % ADJ.len()], NOUN[(n * 7 + n / ADJ.len()) % NOUN.len()]);
    let album = if n % 11 == 4 { String::new() } else { ALBUMS[(n / 5) % ALBUMS.len()].to_string() };
    let (codec, bitrate, low, lossless) = FORMATS[n % FORMATS.len()];
    let who = if artist.is_empty() { "Desconocido" } else { &artist };
    let name = format!("{who} - {title}.{codec}");
    // a folder per artist and album, as a tidy library has them (C921: albums group by folder)
    let rel = if album.is_empty() { format!("{who}/{name}") } else { format!("{who}/{album}/{name}") };
    let plays = if n % 7 == 0 { (n % 13) as i64 + 1 } else { 0 };
    Song {
        id: format!("s{n:05}"),
        col: "music-main".into(),
        path: format!(r"D:\Muestras\Música\{}", rel.replace('/', r"\")),
        rel,
        name,
        ext: format!(".{codec}"),
        date: now - n as f64 * 3600.0 * 1.7,
        size: Some(4_000_000.0 + (n % 50) as f64 * 100_000.0),
        mtime: None,
        title: if n % 53 == 17 { String::new() } else { title },
        artist,
        album,
        album_artist: String::new(),
        duration: Some(90.0 + ((n * 37) % 240) as f64),
        bitrate: Some(bitrate),
        codec: codec.to_string(),
        lossless,
        fav: n % 16 == 0,
        tags: vec![],
        low_quality: low,
        uploader: String::new(),
        plays,
        last_played: if plays > 0 { now - (n % 300) as f64 * 3600.0 } else { 0.0 },
    }
}

/// The sample library's music: generated songs, playlists and mixes kept in memory. Its answers
/// come from the music core's pure functions (sorts, rules, duplicates, the title clean-up).
pub struct SampleMusic {
    pub songs: Vec<Song>,
    pub deleted: Vec<Song>,
    /// (id, name, kind, ids, rules)
    pub playlists: Vec<(String, String, String, Vec<String>, Value)>,
    pub mixes: Vec<(String, Vec<String>)>,
    /// playlist id → its mirror folder (in memory only).
    pub mirrors: HashMap<String, String>,
    /// Mirrors whose removals the user allowed.
    pub mirror_remove_ok: HashSet<String>,
    /// `mirror_done` events not read yet (`music_mirror_poll`).
    pub mirror_events: Vec<Value>,
    /// id → when it was deleted (unix seconds).
    pub deleted_at: HashMap<String, f64>,
    /// The radios made from a song: (its song, name, when), and when each mix was last opened
    /// (`music/radios.json` in the real library; QA C1021).
    pub radios: Vec<(String, String, f64)>,
    pub mix_used: HashMap<String, f64>,
    pub now: f64,
    next: usize,
}

impl SampleMusic {
    pub fn new(count: usize) -> SampleMusic {
        let now = bakin_core::music::now();
        let songs: Vec<Song> = (0..count).map(|n| sample_song(n, now)).collect();
        let pick = |step: usize, k: usize| songs.iter().step_by(step).take(k).map(|s| s.id.clone()).collect::<Vec<_>>();
        let playlists = vec![
            ("pl-run".to_string(), "Para correr".to_string(), "list".to_string(), pick(31, 42), Value::Null),
            (
                "pl-sunday".to_string(),
                "Domingo tranquilo".to_string(),
                "smart".to_string(),
                vec![],
                json!({"match": "all", "rules": [{"field": "minutes", "op": "gte", "value": 4}, {"field": "fav", "op": "is", "value": true}], "sort": "new", "limit": 18}),
            ),
        ];
        let mixes = vec![("daily".to_string(), pick(17, 50)), ("calm".to_string(), pick(23, 40))];
        SampleMusic { songs, deleted: vec![], playlists, mixes, mirrors: HashMap::new(), mirror_remove_ok: HashSet::new(), mirror_events: vec![], deleted_at: HashMap::new(), radios: vec![], mix_used: HashMap::new(), now, next: 0 }
    }

    fn cover(s: &Song) -> Option<SharedString> {
        Self::cover_of(&s.id)
    }

    /// A sample song's cover by its id (none for every 9th, as songs without one).
    pub fn cover_of(id: &str) -> Option<SharedString> {
        let n: usize = id.strip_prefix('s')?.parse().ok()?;
        (n % 9 != 5).then(|| crate::images::sample_key(n % 24))
    }

    pub fn track(s: &Song) -> MusicTrack {
        MusicTrack::from_song(s, Self::cover(s), s.low_quality && !s.lossless && s.codec != "mp3")
    }

    pub fn list(&self, q: &MusicQuery) -> Vec<MusicTrack> {
        self.query(q).iter().map(Self::track).collect()
    }

    fn query(&self, q: &MusicQuery) -> Vec<Song> {
        let v = q.view.as_ref();
        let ordered = MusicQuery::ordered(v);
        let mut f = q.filters();
        if ordered {
            f.sort = "new".into();
        }
        let base = filter_songs(&self.songs, &f);
        let by_id = |ids: &[String]| {
            let m: HashMap<&str, &Song> = base.iter().map(|s| (s.id.as_str(), s)).collect();
            ids.iter().filter_map(|i| m.get(i.as_str()).map(|s| (*s).clone())).collect::<Vec<Song>>()
        };
        let fold = bakin_core::music::text::casefold;
        match v {
            "favorites" => base.into_iter().filter(|s| s.fav).collect(),
            "top" => playlists::sort_items(base.into_iter().filter(|s| s.plays > 0).collect(), "plays", ""),
            "recent" => {
                let mut v = playlists::sort_items(base.into_iter().filter(|s| s.last_played > 0.0).collect(), "last_played", "");
                v.truncate(bakin_core::music::views::RECENT_MAX);
                v
            }
            "never" => base.into_iter().filter(|s| s.plays == 0).collect(),
            "added" => playlists::sort_items(base, "new", ""),
            "artist" => base.into_iter().filter(|s| fold(&s.artist) == fold(&q.value)).collect(),
            "album" => {
                let albums = bakin_core::music::views::Albums::of(&base);
                base.iter().filter(|s| albums.contains(s, &q.value, &q.artist)).cloned().collect()
            }
            "playlist" => match self.playlists.iter().find(|p| p.0 == q.value.as_ref()) {
                Some(p) if p.2 == "smart" => playlists::apply_rules(&base, &p.4, self.now),
                Some(p) => by_id(&p.3),
                None => vec![],
            },
            "rules" => playlists::apply_rules(&base, &q.rules, self.now),
            "mix" => match q.value.strip_prefix(bakin_core::music::radios::PREFIX) {
                Some(seed) => self.radio_songs(&base, seed),
                None => self.mixes.iter().find(|m| m.0 == q.value.as_ref()).map(|m| by_id(&m.1)).unwrap_or_default(),
            },
            "radio" => self.radio_songs(&base, &q.value),
            _ => base,
        }
    }

    /// The sample's radio: the songs of the seed's artist first, then some others.
    fn radio_songs(&self, base: &[Song], seed: &str) -> Vec<Song> {
        let fold = bakin_core::music::text::casefold;
        let Some(seed) = self.songs.iter().find(|s| s.id == seed) else { return vec![] };
        let artist = fold(&seed.artist);
        let mut out: Vec<Song> = base.iter().filter(|s| fold(&s.artist) == artist).take(25).cloned().collect();
        out.extend(base.iter().filter(|s| fold(&s.artist) != artist).step_by(41).take(25).cloned());
        out
    }

    /// Mixes as the sidebar lists them: the two sample ones and the radios made, the last one
    /// opened (or made) first (`radios::order`, as the real library).
    pub fn mix_list(&self) -> Vec<super::data::Mix> {
        let n = |id: &str| self.mixes.iter().find(|x| x.0 == id).map(|x| x.1.len()).unwrap_or(0);
        let mut out = vec![
            super::data::Mix { id: "daily".into(), name: "Mix del día".into(), count: n("daily"), desc: "Lo que más escuchas y algo que hace rato no suena".into(), saved: false },
            super::data::Mix { id: "calm".into(), name: "Tranquilo".into(), count: n("calm"), desc: "Temas medidos como calmos".into(), saved: false },
        ];
        let mut radios = self.radios.clone();
        radios.sort_by(|a, b| b.2.total_cmp(&a.2));
        for (seed, name, _) in radios {
            let count = self.radio_songs(&self.songs, &seed).len();
            if count > 0 {
                let id = format!("{}{seed}", bakin_core::music::radios::PREFIX);
                out.push(super::data::Mix { id: id.into(), name: name.into(), count, desc: "Una radio que hiciste desde un tema".into(), saved: true });
            }
        }
        bakin_core::music::radios::order(&mut out, |m| m.id.as_ref(), &self.mix_used);
        out
    }

    /// The sample's clock for what the user does: always later than the last time it gave.
    fn tick(&mut self) -> f64 {
        let last = self.mix_used.values().chain(self.radios.iter().map(|r| &r.2)).copied().fold(0.0, f64::max);
        bakin_core::music::now().max(last + 0.001)
    }

    pub fn groups(&self, by: &str, q: &MusicQuery) -> Vec<MusicGroup> {
        let songs = filter_songs(&self.songs, &MusicQuery { sort: "".into(), ..q.clone() }.filters());
        let mut order: Vec<(String, String)> = vec![];
        let mut groups: HashMap<(String, String), MusicGroup> = HashMap::new();
        let fold = bakin_core::music::text::casefold;
        // albums as the real library groups them: a compilation is one card (C914)
        let albums = bakin_core::music::views::Albums::of(&songs);
        for s in &songs {
            let name = if by == "album" { &s.album } else { &s.artist };
            let (key, various) = if by == "album" {
                let k = albums.key(s).unwrap_or_default();
                let various = k.1.is_empty() && albums.is_various(name);
                (k, various)
            } else {
                ((fold(name), String::new()), false)
            };
            let artist = if by == "album" && !name.is_empty() && !various { s.artist.clone() } else { String::new() };
            let g = groups.entry(key.clone()).or_insert_with(|| {
                order.push(key.clone());
                MusicGroup { name: name.clone().into(), artist: artist.clone().into(), count: 0, plays: 0, cover: Self::cover(s), various }
            });
            g.count += 1;
            g.plays += s.plays;
        }
        let mut out: Vec<MusicGroup> = order.into_iter().filter_map(|k| groups.remove(&k)).collect();
        out.sort_by_cached_key(|g| (g.name.is_empty(), bakin_core::music::views::sort_name(&g.name), fold(&g.name), fold(&g.artist)));
        out
    }

    pub fn stats(&self, span: &str) -> Stats {
        let days = match span {
            "week" => 7.0,
            "month" => 30.0,
            "year" => 365.0,
            _ => f64::INFINITY,
        };
        let since = self.now - days * 86400.0;
        let played: Vec<&Song> = self.songs.iter().filter(|s| s.plays > 0 && s.last_played >= since).collect();
        let mut top: Vec<&&Song> = played.iter().collect();
        top.sort_by(|a, b| b.plays.cmp(&a.plays));
        let mut by_artist: Vec<(String, i64)> = vec![];
        for s in &played {
            if s.artist.is_empty() {
                continue;
            }
            match by_artist.iter_mut().find(|(a, _)| *a == s.artist) {
                Some(e) => e.1 += s.plays,
                None => by_artist.push((s.artist.clone(), s.plays)),
            }
        }
        by_artist.sort_by(|a, b| b.1.cmp(&a.1));
        let mut hours = [0i64; 24];
        for s in &played {
            hours[(s.last_played as i64 / 3600 % 24) as usize] += s.plays;
        }
        Stats {
            plays: played.iter().map(|s| s.plays).sum(),
            minutes: played.iter().map(|s| s.plays as f64 * s.duration.unwrap_or(0.0) / 60.0).sum::<f64>().round() as i64,
            songs: played.len() as i64,
            since_log: Some(self.now - 400.0 * 86400.0),
            top_songs: top
                .iter()
                .take(10)
                .map(|s| (s.id.clone().into(), Self::track(s).shown_title(), s.artist.clone().into(), s.plays))
                .collect(),
            top_artists: by_artist.iter().take(10).map(|(a, n)| (a.clone().into(), *n)).collect(),
            new_artists: by_artist.iter().rev().take(3).map(|(a, _)| a.clone().into()).collect(),
            hours,
        }
    }

    /// The engine's methods, on the sample songs (in memory: nothing is written anywhere).
    pub fn call(&mut self, method: &str, p: &Value) -> Result<Value, String> {
        let ids = ids_of(p);
        let s = |k: &str| p.get(k).and_then(Value::as_str).unwrap_or("").to_string();
        match method {
            "library_set_favorite" => {
                let on = p.get("value").and_then(Value::as_bool).unwrap_or(false);
                for x in self.songs.iter_mut().filter(|x| ids.contains(&x.id)) {
                    x.fav = on;
                }
                Ok(json!({"ok": true, "changed": ids.len()}))
            }
            "library_tag" => {
                let list = |k: &str| p.get(k).and_then(Value::as_array).map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_string)).collect::<Vec<_>>()).unwrap_or_default();
                let (add, remove) = (list("add"), list("remove"));
                for x in self.songs.iter_mut().filter(|x| ids.contains(&x.id)) {
                    x.tags.retain(|t| !remove.iter().any(|r| r.to_lowercase() == t.to_lowercase()));
                    for t in &add {
                        if !x.tags.iter().any(|y| y.to_lowercase() == t.to_lowercase()) {
                            x.tags.push(t.clone());
                        }
                    }
                }
                Ok(json!({"ok": true}))
            }
            "library_delete" => {
                let (gone, keep): (Vec<Song>, Vec<Song>) = std::mem::take(&mut self.songs).into_iter().partition(|x| ids.contains(&x.id));
                self.songs = keep;
                let n = gone.len();
                let msg = format!("{n} enviado{} a la Papelera de Windows.", if n == 1 { "" } else { "s" });
                let at = bakin_core::music::now();
                for g in &gone {
                    self.deleted_at.insert(g.id.clone(), at);
                }
                self.deleted.extend(gone);
                Ok(json!({"ok": true, "deleted": n, "message": msg}))
            }
            "library_restore" => {
                let (back, keep): (Vec<Song>, Vec<Song>) = std::mem::take(&mut self.deleted).into_iter().partition(|x| ids.contains(&x.id));
                self.deleted = keep;
                let n = back.len();
                self.songs.extend(back);
                self.songs.sort_by(|a, b| a.id.cmp(&b.id));
                Ok(json!({"ok": true, "restored": n, "message": format!("{n} restaurado{}.", if n == 1 { "" } else { "s" })}))
            }
            "library_reveal" => Ok(json!({"ok": true})),
            "library_refresh" => Ok(json!({"ok": true})),
            "library_deleted" => {
                // newest first; a song from YouTube can come back from there
                let mut items: Vec<(f64, Value)> = self
                    .deleted
                    .iter()
                    .map(|x| {
                        let at = self.deleted_at.get(&x.id).copied().unwrap_or(self.now);
                        let yt = Self::track(x).yt;
                        (at, json!({"id": x.id, "col": x.col, "collection": "Música", "rel": x.rel, "name": x.name, "kind": "audio",
                                    "size": x.size, "deleted_at": iso_utc(at), "yt_id": if yt { format!("yt{}", x.id) } else { String::new() },
                                    "in_recycle_bin": true}))
                    })
                    .collect();
                items.sort_by(|a, b| b.0.total_cmp(&a.0));
                Ok(json!({"items": items.into_iter().map(|x| x.1).collect::<Vec<_>>()}))
            }
            "library_forget" => {
                let before = self.deleted.len();
                self.deleted.retain(|x| !ids.contains(&x.id));
                Ok(json!({"ok": true, "changed": before - self.deleted.len()}))
            }
            "music_radio_save" => {
                let seed = s("id");
                if !self.songs.iter().any(|x| x.id == seed) {
                    return Err("Ese tema ya no está.".into());
                }
                let at = self.tick();
                self.radios.retain(|r| r.0 != seed);
                self.radios.push((seed.clone(), s("name"), at));
                let id = format!("{}{seed}", bakin_core::music::radios::PREFIX);
                self.mix_used.insert(id.clone(), at);
                Ok(json!({"ok": true, "id": id}))
            }
            "music_radio_remove" => {
                let id = s("id");
                let before = self.radios.len();
                self.radios.retain(|r| format!("{}{}", bakin_core::music::radios::PREFIX, r.0) != id);
                self.mix_used.remove(&id);
                Ok(json!({"ok": before != self.radios.len()}))
            }
            "music_mix_used" => {
                let at = self.tick();
                self.mix_used.insert(s("id"), at);
                Ok(json!({"ok": true}))
            }
            // «Vaciar» (QA C1024): the sample's bin is memory; they just go
            "library_purge" => {
                let before = self.deleted.len();
                let freed: f64 = self.deleted.iter().filter(|x| ids.contains(&x.id)).filter_map(|x| x.size).sum();
                self.deleted.retain(|x| !ids.contains(&x.id));
                Ok(json!({"ok": true, "purged": before - self.deleted.len(), "freed": freed, "failed": []}))
            }
            "music_mirror_set" => {
                let pid = s("playlist_id");
                let folder = s("folder");
                let name = self.playlists.iter().find(|x| x.0 == pid).map(|x| x.1.clone()).ok_or("Esa playlist ya no existe.")?;
                if !std::path::Path::new(&folder).is_absolute() {
                    return Ok(json!({"ok": false, "error": "Usa una ruta completa."}));
                }
                // the sample's «folder with things in it»: a name that says so
                if folder.ends_with("con cosas") && !p.get("adopt").and_then(Value::as_bool).unwrap_or(false) {
                    return Ok(json!({"ok": false, "needs_adopt": true, "error": "La carpeta ya tiene archivos."}));
                }
                let n = self.list(&MusicQuery { view: "playlist".into(), value: pid.clone().into(), ..MusicQuery::default() }).len();
                self.mirrors.insert(pid.clone(), folder.clone());
                self.mirror_events.push(json!({"kind": "mirror_done", "playlist": pid, "name": name, "folder": folder, "ok": true,
                                                "copied": n, "updated": 0, "removed": 0, "failed": [], "ask_remove": 0}));
                Ok(json!({"ok": true, "copy": n, "folder": folder}))
            }
            "music_mirror_sync" => {
                let pid = s("playlist_id");
                let Some(folder) = self.mirrors.get(&pid).cloned() else {
                    return Ok(json!({"ok": false, "error": "Esa playlist no tiene carpeta espejo."}));
                };
                if p.get("allow_remove").and_then(Value::as_bool).unwrap_or(false) {
                    self.mirror_remove_ok.insert(pid.clone());
                }
                let name = self.playlists.iter().find(|x| x.0 == pid).map(|x| x.1.clone()).unwrap_or_default();
                // the sample's «two songs left the playlist» when the folder's name says «sacar»
                let gone = if folder.contains("sacar") { 2 } else { 0 };
                let ok = self.mirror_remove_ok.contains(&pid);
                self.mirror_events.push(json!({"kind": "mirror_done", "playlist": pid, "name": name, "folder": folder, "ok": true,
                                                "copied": 0, "updated": 0, "removed": if ok { gone } else { 0 }, "failed": [],
                                                "ask_remove": if ok { 0 } else { gone }}));
                Ok(json!({"ok": true}))
            }
            "music_mirror_off" => Ok(json!({"ok": self.mirrors.remove(&s("playlist_id")).is_some()})),
            "music_mirror_open" => match self.mirrors.contains_key(&s("playlist_id")) {
                true => Ok(json!({"ok": true})),
                false => Ok(json!({"ok": false, "error": "La carpeta espejo no está (¿un pendrive o el celular desconectado?)."})),
            },
            "music_mirror_poll" => Ok(json!({"events": std::mem::take(&mut self.mirror_events), "busy": false})),
            "music_playlist_get" => {
                let id = s("id");
                self.playlists
                    .iter()
                    .find(|x| x.0 == id)
                    .map(|x| json!({"id": x.0, "name": x.1, "kind": x.2, "rules": x.4, "ids": x.3}))
                    .ok_or_else(|| "Esa playlist ya no está.".to_string())
            }
            "music_playlist_save" => {
                let name: String = s("name").trim().chars().take(80).collect();
                if name.is_empty() {
                    return Err("Ponle un nombre a la playlist.".into());
                }
                let id = s("id");
                if let Some(x) = self.playlists.iter_mut().find(|x| !id.is_empty() && x.0 == id) {
                    x.1 = name;
                    if x.2 == "smart" {
                        x.4 = p.get("rules").cloned().unwrap_or(Value::Null);
                    }
                    return Ok(json!({"id": x.0}));
                }
                self.next += 1;
                let id = format!("pl-new-{}", self.next);
                let kind = if s("kind") == "smart" { "smart" } else { "list" };
                let pids = ids_of(p);
                self.playlists.push((id.clone(), name, kind.into(), pids, p.get("rules").cloned().unwrap_or(Value::Null)));
                Ok(json!({"id": id}))
            }
            "music_playlist_add" => {
                let id = s("id");
                let x = self.playlists.iter_mut().find(|x| x.0 == id && x.2 == "list").ok_or("Esa playlist ya no está.")?;
                let mut added = 0;
                for i in ids {
                    if !x.3.contains(&i) {
                        x.3.push(i);
                        added += 1;
                    }
                }
                Ok(json!({"added": added, "name": x.1}))
            }
            "music_playlist_remove" => {
                let id = s("id");
                let x = self.playlists.iter_mut().find(|x| x.0 == id).ok_or("Esa playlist ya no está.")?;
                let before = x.3.len();
                x.3.retain(|i| !ids.contains(i));
                Ok(json!({"removed": before - x.3.len()}))
            }
            "music_playlist_delete" => {
                let id = s("id");
                let i = self.playlists.iter().position(|x| x.0 == id).ok_or("Esa playlist ya no está.")?;
                let x = self.playlists.remove(i);
                Ok(json!({"ok": true, "playlist": {"id": x.0, "name": x.1, "kind": x.2, "ids": x.3, "rules": x.4}}))
            }
            "music_playlist_restore" => {
                let pl = p.get("playlist").cloned().unwrap_or(Value::Null);
                let g = |k: &str| pl.get(k).and_then(Value::as_str).unwrap_or("").to_string();
                self.playlists.push((g("id"), g("name"), g("kind"), ids_of(&pl), pl.get("rules").cloned().unwrap_or(Value::Null)));
                Ok(json!({"ok": true}))
            }
            "music_rules_preview" => {
                let n = playlists::apply_rules(&self.songs, p.get("rules").unwrap_or(&Value::Null), self.now).len();
                Ok(json!({"count": n}))
            }
            "music_dupes" => Ok(dupes_of(&self.songs)),
            "music_dupes_resolve" => {
                let keep = s("keep");
                let drop: Vec<String> = p.get("drop").and_then(Value::as_array).map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_string)).collect()).unwrap_or_default();
                let drop: Vec<String> = drop.into_iter().filter(|d| *d != keep).collect();
                self.call("library_delete", &json!({"ids": drop}))
            }
            "music_clean_preview" => {
                let pick: Vec<Song> = if ids.is_empty() { self.songs.clone() } else { self.songs.iter().filter(|x| ids.contains(&x.id)).cloned().collect() };
                Ok(clean_preview(&pick))
            }
            "music_clean_apply" => {
                let changes = p.get("changes").and_then(Value::as_array).cloned().unwrap_or_default();
                let mut n = 0;
                for c in &changes {
                    let id = c.get("id").and_then(Value::as_str).unwrap_or("");
                    // the song playing is left for later (like the real library)
                    if p.get("playing").and_then(Value::as_str) == Some(id) {
                        continue;
                    }
                    if let Some(x) = self.songs.iter_mut().find(|x| x.id == id) {
                        for (k, f) in [("title", &mut x.title), ("artist", &mut x.artist), ("album", &mut x.album)] {
                            if let Some(v) = c.get(k).and_then(Value::as_str) {
                                *f = v.to_string();
                            }
                        }
                        n += 1;
                    }
                }
                let pl = if n != 1 { "s" } else { "" };
                Ok(json!({"ok": true, "changed": n, "batch": "sample", "done": changes.iter().map(|c| c["id"].clone()).collect::<Vec<_>>(),
                          "message": format!("{n} tema{pl} corregido{pl}.")}))
            }
            "music_tags_undo" => Ok(json!({"restored": 0})),
            _ => Err(engine_unavailable(method)),
        }
    }

    pub fn overview(&self) -> super::data::MusicOverview {
        let fold = bakin_core::music::text::casefold;
        let artists: std::collections::HashSet<String> = self.songs.iter().filter(|s| !s.artist.is_empty()).map(|s| fold(&s.artist)).collect();
        let albums: std::collections::HashSet<(String, String)> =
            self.songs.iter().filter(|s| !s.album.is_empty()).map(|s| (fold(&s.album), fold(&s.artist))).collect();
        super::data::MusicOverview {
            songs: self.songs.len(),
            favorites: self.songs.iter().filter(|s| s.fav).count(),
            artists: artists.len(),
            albums: albums.len(),
            played: self.songs.iter().filter(|s| s.plays > 0).count(),
            recent: self.songs.iter().filter(|s| s.last_played > 0.0).count().min(bakin_core::music::views::RECENT_MAX),
            never: self.songs.iter().filter(|s| s.plays == 0).count(),
            deleted: self.deleted.len(),
            queue_left: 0,
        }
    }
}

/// `utc_now_iso`'s format for a unix time («2026-11-09T12:34:56Z»).
pub fn iso_utc(at: f64) -> String {
    let secs = at as i64;
    let (days, rem) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z", rem / 3600, rem % 3600 / 60, rem % 60)
}

/// What an action that still lives in the engine answers while the engine isn't in this binary
/// (the sample library; the real one does MusicBrainz and LRCLIB itself since β part 7).
pub fn engine_unavailable(method: &str) -> String {
    let _ = method;
    bakin_core::i18n::tr("El motor no está disponible.").into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bakin::{SortColumn, SortOrder};

    #[test]
    fn every_header_sort_is_a_library_sort_both_ways() {
        for c in SortColumn::ALL {
            let (a, b) = (sort_key(c, SortOrder::Up), sort_key(c, SortOrder::Down));
            assert_ne!(a, b, "{c:?}");
        }
        assert_eq!(sort_key(SortColumn::Added, SortOrder::Down), "new");
        assert_eq!(sort_key(SortColumn::Format, SortOrder::Down), "bitrate");
    }

    #[test]
    fn the_sample_library_answers_like_the_core() {
        let mut m = SampleMusic::new(400);
        let all = m.list(&MusicQuery::of("songs"));
        assert_eq!(all.len(), 400);
        // «Todo» starts with the newest
        assert!(all.windows(2).all(|w| w[0].date >= w[1].date));
        let by_title = m.list(&MusicQuery { sort: "title".into(), ..MusicQuery::of("songs") });
        let titled: Vec<_> = by_title.iter().filter(|t| !t.title.is_empty()).collect();
        assert!(titled.windows(2).all(|w| bakin_core::music::text::casefold(&w[0].title) <= bakin_core::music::text::casefold(&w[1].title)));
        let favs = m.list(&MusicQuery::of("favorites"));
        assert!(!favs.is_empty() && favs.iter().all(|t| t.fav));
        // a delete goes to «Eliminadas» and comes back
        let id = all[0].id.to_string();
        let r = m.call("library_delete", &json!({"ids": [id]})).unwrap();
        assert_eq!(r["deleted"], 1);
        assert_eq!(m.list(&MusicQuery::of("songs")).len(), 399);
        m.call("library_restore", &json!({"ids": [all[0].id.as_ref()]})).unwrap();
        assert_eq!(m.list(&MusicQuery::of("songs")).len(), 400);
        // a smart playlist's live preview counts what the rules hold
        let n = m.call("music_rules_preview", &json!({"rules": {"match": "all", "rules": [{"field": "fav", "op": "is", "value": true}]}})).unwrap();
        assert_eq!(n["count"].as_u64().unwrap() as usize, favs.len());
        assert!(m.call("music_upgrade", &json!({})).is_err());
    }

    #[test]
    fn a_track_shows_its_format_and_title_like_the_web() {
        let t = MusicTrack { name: "a b.flac".into(), codec: "flac".into(), bitrate: Some(911.6), ..MusicTrack::default() };
        assert_eq!(t.format_text().as_ref(), "FLAC · 912 kbps");
        assert_eq!(t.shown_title().as_ref(), "a b");
        let t = MusicTrack { name: "x.opus".into(), ..MusicTrack::default() };
        assert_eq!(t.format_text().as_ref(), "OPUS");
    }
}
