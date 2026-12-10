//! Bakin Música in Rust (PLAN-1.0 §5.5 U1): the music core that lived in `bakin/music.py`,
//! `dupes.py`, `tagclean.py`, `tagfix.py`, `mirror.py` and the music part of `service.py`.
//!
//! Same files, same formats (RYP §7): `music/plays.json`, `plays-log.jsonl`, `skips.json`,
//! `player.json`, `playlists.json`, `library/tags-backup.jsonl` (+ `tags-backup-covers/`),
//! `.bakin-mirror.json` in a mirror folder. A file written here is read unchanged by Python
//! and the other way round; the cross-tests are `tests/test_music_parity.py` (both ways,
//! through `bakin-music-probe`) and the fixtures in `tests/fixtures/music`.
//!
//! * [`store`]: plays, skips, the play log and the player's state (U1a);
//! * [`views`]: the Música views, artists/albums, the sidebar's overview, statistics (U1a);
//! * [`playlists`]: normal and smart playlists, rules, sorting, `.m3u8` (U1b);
//! * [`mixes`]: the daily mixes and «Radio desde este tema» (U1b);
//! * [`dupes`], [`tagclean`], [`tagfix`] (+ `tagwrite` with lofty): duplicates, the title
//!   clean-up and confirmed tag changes with their undo (U1c);
//! * [`mirror`]: mirror folders (U1d).
//!
//! The library itself (scan, `.bakin-meta.json`, audio tags) is the index's: this module
//! only needs its songs, through [`Library`].

pub mod dupes;
mod files;
pub mod loudness;
pub mod mirror;
pub mod mixes;
pub mod playlists;
pub mod radios;
pub mod rand;
pub mod store;
pub mod tagclean;
pub mod tagfix;
#[cfg(feature = "tags")]
pub mod tagwrite;
pub mod text;
pub mod views;

use serde_json::{Map, Value};

pub use files::{json_ascii, NEWLINE};

/// Most songs in a queue, a playlist or a list handed to the player (`music.MAX_QUEUE`).
pub const MAX_QUEUE: usize = 20_000;

/// A song of the library, as the index lists it (`library.scan` + `audiotags`), with its plays.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Song {
    pub id: String,
    pub col: String,
    pub rel: String,
    pub name: String,
    pub path: String,
    pub ext: String,
    /// When it was added (unix seconds; `item["date"]`).
    pub date: f64,
    pub size: Option<f64>,
    pub mtime: Option<f64>,
    pub title: String,
    pub artist: String,
    pub album: String,
    /// The album-artist tag («Various Artists» makes a compilation, C921).
    pub album_artist: String,
    pub duration: Option<f64>,
    pub bitrate: Option<f64>,
    pub codec: String,
    pub lossless: bool,
    pub fav: bool,
    pub tags: Vec<String>,
    pub low_quality: bool,
    /// The uploader yt-dlp recorded (only the title clean-up reads it).
    pub uploader: String,
    pub plays: i64,
    pub last_played: f64,
}

impl Song {
    /// A song from the JSON object Python's library builds (`None` for anything else, or
    /// without an id: `dupes.groups` skips those).
    pub fn from_json(v: &Value) -> Option<Song> {
        let m = v.as_object()?;
        let id = m.get("id").filter(|v| !v.is_null())?;
        let s = |k: &str| match m.get(k) {
            Some(Value::String(s)) => s.clone(),
            Some(Value::Null) | None => String::new(),
            Some(other) => files::py_str(other),
        };
        let f = |k: &str| m.get(k).and_then(files::py_float);
        let b = |k: &str| m.get(k).is_some_and(files::truthy);
        Some(Song {
            id: files::py_str(id),
            col: s("col"),
            rel: s("rel"),
            name: s("name"),
            path: s("path"),
            ext: s("ext"),
            date: f("date").unwrap_or(0.0),
            size: f("size"),
            mtime: f("mtime"),
            title: s("title"),
            artist: s("artist"),
            album: s("album"),
            album_artist: s("album_artist"),
            duration: f("duration"),
            bitrate: f("bitrate"),
            codec: s("codec"),
            lossless: b("lossless"),
            fav: b("fav"),
            tags: m.get("tags").and_then(Value::as_array).map(|a| a.iter().map(files::py_str).collect()).unwrap_or_default(),
            low_quality: b("low_quality"),
            uploader: s("uploader"),
            plays: m.get("plays").and_then(files::py_int).unwrap_or(0),
            last_played: f("last_played").unwrap_or(0.0),
        })
    }

    /// The fields the music views hand to the window (the same keys as Python's dicts).
    pub fn to_json(&self) -> Value {
        let mut m = Map::new();
        let opt = |x: Option<f64>| x.map(files::float).unwrap_or(Value::Null);
        m.insert("id".into(), self.id.clone().into());
        m.insert("col".into(), self.col.clone().into());
        m.insert("rel".into(), self.rel.clone().into());
        m.insert("name".into(), self.name.clone().into());
        m.insert("path".into(), self.path.clone().into());
        m.insert("ext".into(), self.ext.clone().into());
        m.insert("date".into(), files::float(self.date));
        m.insert("size".into(), opt(self.size));
        m.insert("mtime".into(), opt(self.mtime));
        m.insert("title".into(), self.title.clone().into());
        m.insert("artist".into(), self.artist.clone().into());
        m.insert("album".into(), self.album.clone().into());
        m.insert("duration".into(), opt(self.duration));
        m.insert("bitrate".into(), opt(self.bitrate));
        m.insert("codec".into(), self.codec.clone().into());
        m.insert("lossless".into(), self.lossless.into());
        m.insert("fav".into(), self.fav.into());
        m.insert("tags".into(), self.tags.clone().into());
        m.insert("low_quality".into(), self.low_quality.into());
        m.insert("plays".into(), self.plays.into());
        m.insert("last_played".into(), files::float(self.last_played));
        Value::Object(m)
    }

    /// `Path(name).stem`: the title shown when a song has none.
    pub fn stem(&self) -> &str {
        match self.name.rfind('.') {
            Some(i) if i > 0 => &self.name[..i],
            _ => &self.name,
        }
    }
}

/// What the music core needs from the library index (PLAN-1.0 U1; the index of α3,
/// `core::index`, implements it). Until it does, tests use a fake.
pub trait Library {
    /// Every song in the library (audio items only), in any order, without plays.
    fn songs(&self) -> Vec<Song>;
}

/// A fixed list of songs (tests, the probe, and whoever already has them in memory).
impl Library for Vec<Song> {
    fn songs(&self) -> Vec<Song> {
        self.clone()
    }
}

/// Local calendar date and hour, as `time.strftime("%Y-%m-%d", time.localtime(t))` and
/// `time.localtime(t).tm_hour` give them.
pub fn local_day(t: f64) -> String {
    local(t).format("%Y-%m-%d").to_string()
}

/// A local time with a `strftime` format (the native window's «Para a las 23:30»).
pub fn local_time(t: f64, fmt: &str) -> String {
    local(t).format(fmt).to_string()
}

pub fn local_hour(t: f64) -> u32 {
    use chrono::Timelike;
    local(t).hour()
}

fn local(t: f64) -> chrono::DateTime<chrono::Local> {
    use chrono::TimeZone;
    let secs = t.floor();
    let nanos = ((t - secs) * 1e9) as u32;
    chrono::Local.timestamp_opt(secs as i64, nanos.min(999_999_999)).single().unwrap_or_else(chrono::Local::now)
}

/// `time.time()`.
pub fn now() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0)
}
