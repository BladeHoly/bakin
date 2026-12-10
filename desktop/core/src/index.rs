//! The library index (PLAN-1.0 α3: I1, I3, I4, I5; RYP §6–§7): what `bakin/library.py` and
//! `service._lib_index/_query/library_*` do, in the shell's process, with the same answers.
//!
//! * **Collections**: every folder Bakin downloads into (`md:<name>`, a folder of the
//!   download folder with a `.bakin-media.json`) and every folder the user added
//!   (`dir:<sha1(path.lower())[:12]>`, `library-folders.json`). Ids `"<col>|<rel>"`, `rel`
//!   with `/`, `mtime` in whole seconds: identical to Python's (cross-tests in
//!   tests/test_index_parity.py).
//! * **In memory**: a [`Snapshot`] (collections + items in `os.walk` order) behind an `Arc`;
//!   queries never touch the disk. Paging, filters and sorting are `library.query`'s
//!   ([`query`]); pages of [`LIB_PAGE`].
//! * **Incremental**: a rescan walks and stats every file, and reads a file's facts (an
//!   image's size, a song's tags) only when its `(size, mtime)` is new: from the index's own
//!   cache ([`cache_file`], JSON: D5 measured it under the 300 ms budget, so no SQLite),
//!   else from the engine's caches (`library/audio-tags.json`, `imageinfo.json`, read once,
//!   never written: R41), else from the file, on 2 threads at below-normal priority.
//! * **Slow roots** (a network share, a USB disk): walked on a thread of their own; past
//!   [`Options::slow_timeout`] the collection shows as not available and nothing waits.
//! * **The meta stays the truth** (`.bakin-meta.json`, [`crate::meta`]): favourites, tags and
//!   deletions are read from it and every change is a fresh read + write of that file, so a
//!   write by the engine in between (Wallhaven's tags) is never lost.
//! * **Recycle Bin** ([`crate::trash`]): delete, «Eliminadas», restore, forget.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

use serde_json::{json, Map, Value};

use crate::ids::{self, path_str};
use crate::meta::{self, Meta};
use crate::{imageinfo, paths, tags, thumbs, trash};

mod query;
pub mod watch;

pub use query::query;

/// The web UI's page (`LIB_PAGE`): «Cargar más» asks for the next 60.
pub const LIB_PAGE: usize = 60;
/// Tags per file (`library.MAX_TAGS`).
pub const MAX_TAGS: usize = 30;
pub const KINDS: [&str; 4] = ["image", "video", "audio", "other"];
/// `relocate.MEDIA_MARKER`: a folder Bakin downloads into.
pub const MEDIA_MARKER: &str = ".bakin-media.json";
/// `relocate.STAGING`: a half-copied folder (cross-drive move).
const STAGING: &str = ".bakin-moving";
/// The index's own cache file, version.
const CACHE_VERSION: u64 = 1;
/// The engine's `audio-tags.json` version it understands.
const AUDIO_TAGS_VERSION: u64 = 1;

// ------------------------------------------------------------------ types

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColKind {
    /// One of Bakin's own folders (a preset's, Wallhaven's): its meta lives inside it.
    Media,
    /// A folder the user added: Bakin never writes into it.
    Folder,
}

impl ColKind {
    pub fn as_str(self) -> &'static str {
        match self {
            ColKind::Media => "media",
            ColKind::Folder => "folder",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Collection {
    pub id: String,
    pub kind: ColKind,
    pub name: String,
    pub root: PathBuf,
    pub meta_path: PathBuf,
}

/// A song's tags as the library lists them (`audiotags.info` + `low_quality`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Audio {
    pub title: String,
    pub artist: String,
    pub album: String,
    /// The album-artist tag (C921); "" in a cache written before it.
    pub album_artist: String,
    pub duration: Option<f64>,
    pub bitrate: Option<i64>,
    pub codec: String,
    pub lossless: bool,
    pub yt_id: Option<String>,
    pub low_quality: bool,
}

impl Audio {
    fn from_info(a: &tags::AudioInfo) -> Audio {
        Audio {
            title: a.title.clone(),
            // a name credited twice shows once, wherever the artist line is drawn (QA C1027)
            artist: tags::dedupe_artists(&a.artist),
            album: a.album.clone(),
            album_artist: tags::dedupe_artists(&a.album_artist),
            duration: a.duration,
            bitrate: a.bitrate,
            codec: a.codec.clone(),
            lossless: a.lossless,
            yt_id: a.yt_id.clone(),
            low_quality: a.is_low_quality(),
        }
    }

    /// From what `audiotags.read` returns (the engine's cache, ours).
    fn from_json(v: &Value) -> Option<Audio> {
        let o = v.as_object()?;
        let s = |k: &str| o.get(k).and_then(Value::as_str).unwrap_or("").to_string();
        let info = tags::AudioInfo {
            title: s("title"),
            artist: s("artist"),
            album: s("album"),
            album_artist: s("album_artist"),
            duration: o.get("duration").and_then(Value::as_f64),
            bitrate: o.get("bitrate").and_then(|b| b.as_i64().or_else(|| b.as_f64().map(|f| f as i64))),
            codec: s("codec"),
            lossless: o.get("lossless").is_some_and(meta::truthy),
            yt_id: o.get("yt_id").and_then(Value::as_str).filter(|x| !x.is_empty()).map(str::to_string),
        };
        Some(Audio::from_info(&info))
    }

    fn info_json(&self) -> Value {
        json!({"title": self.title, "artist": self.artist, "album": self.album, "album_artist": self.album_artist,
               "duration": self.duration,
               "bitrate": self.bitrate, "codec": self.codec, "lossless": self.lossless, "yt_id": self.yt_id})
    }
}

/// One file of the library, as `library.scan` lists it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Item {
    pub id: String,
    pub col: String,
    pub rel: String,
    pub name: String,
    pub path: String,
    pub kind: &'static str,
    pub ext: String,
    pub size: u64,
    /// Seconds (`int(st_mtime)`); also the item's `date`.
    pub mtime: i64,
    pub fav: bool,
    pub tags: Vec<String>,
    /// An image's (width, height) when it could be read.
    pub dims: Option<(u32, u32)>,
    pub audio: Option<Audio>,
    /// The dominant colour (one of [`imageinfo::PALETTE`]), `""` = unreadable, None = not yet.
    pub color: Option<String>,
}

impl Item {
    /// The same object as Python's item dict (same keys, same order).
    pub fn to_json(&self) -> Map<String, Value> {
        let mut m = Map::new();
        m.insert("id".into(), json!(self.id));
        m.insert("col".into(), json!(self.col));
        m.insert("rel".into(), json!(self.rel));
        m.insert("name".into(), json!(self.name));
        m.insert("path".into(), json!(self.path));
        m.insert("kind".into(), json!(self.kind));
        m.insert("ext".into(), json!(self.ext));
        m.insert("size".into(), json!(self.size));
        m.insert("mtime".into(), json!(self.mtime));
        m.insert("date".into(), json!(self.mtime));
        m.insert("fav".into(), json!(self.fav));
        m.insert("tags".into(), json!(self.tags));
        if let Some((w, h)) = self.dims {
            m.insert("width".into(), json!(w));
            m.insert("height".into(), json!(h));
        }
        if let Some(a) = &self.audio {
            m.insert("title".into(), json!(a.title));
            m.insert("artist".into(), json!(a.artist));
            m.insert("album".into(), json!(a.album));
            m.insert("album_artist".into(), json!(a.album_artist));
            m.insert("duration".into(), json!(a.duration));
            m.insert("bitrate".into(), json!(a.bitrate));
            m.insert("codec".into(), json!(a.codec));
            m.insert("lossless".into(), json!(a.lossless));
            m.insert("yt_id".into(), json!(a.yt_id));
            m.insert("low_quality".into(), json!(a.low_quality));
        }
        m
    }

    /// What the thumbnail cache's key is made of.
    pub fn thumb_item(&self) -> thumbs::Item {
        thumbs::Item { path: self.path.clone(), size: self.size, mtime: self.mtime.max(0) as u64, audio: self.kind == "audio" }
    }

    fn date(&self) -> i64 {
        self.mtime
    }
}

/// What is read from a file once per `(size, mtime)`.
#[derive(Clone, Debug, Default, PartialEq)]
struct Facts {
    dims: Option<(u32, u32)>,
    color: Option<String>,
    audio: Option<Audio>,
}

/// Everything the index knows at one moment. Queries work on an `Arc` of it.
#[derive(Clone, Debug, Default)]
pub struct Snapshot {
    /// The download folder (resolved), `str(root)`.
    pub root: PathBuf,
    pub cols: Vec<Collection>,
    /// Every file of every collection, collection by collection, in `os.walk` order.
    pub items: Vec<Item>,
    /// Collections whose folder didn't answer in time (a network share, a USB disk).
    pub unavailable: HashSet<String>,
    /// Collections that are music folders (Música lists them, C970).
    pub music_cols: HashSet<String>,
    /// Collections of which only the songs were kept (Imágenes doesn't list them, C970).
    pub songs_only: HashSet<String>,
    /// The files of each collection (a cache file's lists).
    files: HashMap<String, Vec<(String, u64, i64)>>,
    /// Facts by `"path|size|mtime"`.
    facts: HashMap<String, Facts>,
    loaded: bool,
}

impl Snapshot {
    pub fn col(&self, id: &str) -> Option<&Collection> {
        self.cols.iter().find(|c| c.id == id)
    }
}

/// Test hooks.
#[derive(Clone, Default)]
pub struct Hooks {
    /// A root to treat as slow (a network share): `Some(delay)` makes walking it wait that long.
    #[allow(clippy::type_complexity)]
    pub slow_root: Option<Arc<dyn Fn(&Path) -> Option<Duration> + Send + Sync>>,
}

#[derive(Clone)]
pub struct Options {
    /// `BAKIN_FAKE_BIN`: the Recycle Bin is this folder (tests, the smoke).
    pub fake_bin: Option<PathBuf>,
    /// Threads that read new files' facts (at below-normal priority).
    pub threads: usize,
    /// How long a network or USB root may take before it shows as not available.
    pub slow_timeout: Duration,
    pub hooks: Hooks,
}

impl Default for Options {
    fn default() -> Options {
        Options { fake_bin: None, threads: 2, slow_timeout: Duration::from_secs(5), hooks: Hooks::default() }
    }
}

impl Options {
    /// The defaults, with `BAKIN_FAKE_BIN` from the environment.
    pub fn from_env() -> Options {
        Options { fake_bin: trash::fake_bin_from_env(), ..Options::default() }
    }
}

/// What the index did (tests, `measure`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Stats {
    /// Files whose facts were read from the file (not from a cache).
    pub facts_read: usize,
    /// Facts taken from the engine's caches.
    pub facts_imported: usize,
    pub refreshes: usize,
    pub last_refresh_ms: u128,
}

pub struct Index {
    data_dir: PathBuf,
    opts: Options,
    snap: RwLock<Arc<Snapshot>>,
    /// Rescan before the next answer (`_lib_invalidate`).
    stale: std::sync::atomic::AtomicBool,
    /// One rescan or change at a time.
    write: Mutex<()>,
    stats: Mutex<Stats>,
    /// Slow roots still being walked by a thread that timed out.
    in_flight: Arc<Mutex<HashSet<PathBuf>>>,
    cache_dirty: std::sync::atomic::AtomicBool,
    /// Bumped when the set of folders changes (the watcher re-watches).
    generation: std::sync::atomic::AtomicU64,
    /// A colour pass is running (one at a time; `start_colors` again after a rescan).
    colors_busy: std::sync::atomic::AtomicBool,
    /// Another pass was asked for (a rescan while one ran).
    colors_again: std::sync::atomic::AtomicBool,
}

/// The index's cache: `<data>/cache/library-index.json` (the shell's; nobody else writes it).
pub fn cache_file(data_dir: &Path) -> PathBuf {
    data_dir.join("cache").join("library-index.json")
}

// ------------------------------------------------------------ collections

/// `service._library_root(None)`: `ui-settings.json`'s `out_dir` (else Downloads), expanded
/// and resolved.
pub fn library_root(data_dir: &Path) -> PathBuf {
    library_root_for(data_dir, paths::test_home().as_deref())
}

/// [`library_root`] for a given test copy (`BAKIN_HOME`): with one, no `out_dir` means
/// `<BAKIN_HOME>/Descargas` and `~` is `BAKIN_HOME`, never the user's folders (QA C480).
pub fn library_root_for(data_dir: &Path, test_home: Option<&Path>) -> PathBuf {
    let out = std::fs::read(data_dir.join("ui-settings.json"))
        .ok()
        .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
        .and_then(|v| v.get("out_dir").and_then(Value::as_str).map(str::to_string))
        .filter(|s| !s.is_empty());
    let p = match (out, test_home) {
        (Some(s), _) => expand_user_for(&s, test_home),
        (None, Some(h)) => paths::test_downloads(h),
        (None, None) => user_downloads_dir(),
    };
    paths::resolve(&p)
}

/// `Path.expanduser()`: a leading `~` is the user's folder (a test copy's: its BAKIN_HOME).
pub fn expand_user(s: &str) -> PathBuf {
    expand_user_for(s, paths::test_home().as_deref())
}

/// [`expand_user`] for a given test copy.
pub fn expand_user_for(s: &str, test_home: Option<&Path>) -> PathBuf {
    if s == "~" || s.starts_with("~/") || s.starts_with("~\\") {
        if let Some(home) = paths::user_home_for(test_home) {
            return home.join(s[1..].trim_start_matches(['/', '\\']));
        }
    }
    PathBuf::from(s)
}

/// The download folder by default (`paths.user_downloads_dir`): a test copy's
/// `<BAKIN_HOME>/Descargas`, else the user's Downloads.
pub fn downloads_dir() -> PathBuf {
    match paths::test_home() {
        Some(h) => paths::test_downloads(&h),
        None => user_downloads_dir(),
    }
}

/// The user's Downloads folder, where Windows really has it. Only for a real copy: a test copy
/// goes through [`downloads_dir`].
fn user_downloads_dir() -> PathBuf {
    #[cfg(windows)]
    // SAFETY: the returned buffer is read once and freed with CoTaskMemFree.
    unsafe {
        use windows::Win32::System::Com::CoTaskMemFree;
        use windows::Win32::UI::Shell::{FOLDERID_Downloads, SHGetKnownFolderPath, KF_FLAG_DEFAULT};
        if let Ok(p) = SHGetKnownFolderPath(&FOLDERID_Downloads, KF_FLAG_DEFAULT, None) {
            let s = p.to_string().unwrap_or_default();
            CoTaskMemFree(Some(p.0 as *const _));
            if !s.is_empty() {
                return PathBuf::from(s);
            }
        }
    }
    let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")).unwrap_or_default();
    PathBuf::from(home).join("Downloads")
}

fn folders_file(data_dir: &Path) -> PathBuf {
    data_dir.join("library-folders.json")
}

fn folders_data(data_dir: &Path) -> Map<String, Value> {
    std::fs::read(folders_file(data_dir))
        .ok()
        .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default()
}

/// `library.user_folders`.
pub fn user_folders(data_dir: &Path) -> Vec<PathBuf> {
    match folders_data(data_dir).get("folders") {
        Some(Value::Array(a)) => a.iter().filter_map(Value::as_str).map(PathBuf::from).collect(),
        _ => Vec::new(),
    }
}

pub fn save_user_folders(data_dir: &Path, folders: &[PathBuf]) -> std::io::Result<()> {
    let mut data = folders_data(data_dir);
    data.insert("folders".into(), json!(folders.iter().map(|p| path_str(p)).collect::<Vec<_>>()));
    crate::write_json_atomic(&folders_file(data_dir), &Value::Object(data), Some(1))
}

/// `relocate.accounts`: the folders Bakin downloads into, sorted like Python sorts paths.
fn accounts(root: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(root) else { return Vec::new() };
    let mut out: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|d| d.is_dir() && !d.file_name().is_some_and(|n| n.to_string_lossy().ends_with(STAGING)) && d.join(MEDIA_MARKER).is_file())
        .collect();
    // WindowsPath compares case-insensitively
    out.sort_by_key(|p| path_str(p).to_lowercase());
    out
}

/// `library.collections`.
pub fn collections(download_root: &Path, data_dir: &Path) -> Vec<Collection> {
    let mut out = Vec::new();
    for d in accounts(download_root) {
        let name = d.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let id = ids::media_collection_id(&name);
        out.push(Collection { meta_path: meta::meta_path(&id, &d, data_dir), id, kind: ColKind::Media, name, root: d });
    }
    for p in user_folders(data_dir) {
        let id = ids::folder_id(&p);
        let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).filter(|n| !n.is_empty()).unwrap_or_else(|| path_str(&p));
        out.push(Collection { meta_path: meta::meta_path(&id, &p, data_dir), id, kind: ColKind::Folder, name, root: p });
    }
    out
}

/// `library.check_new_folder`: why a folder can't join the library, or None.
pub fn check_new_folder(path: &Path, download_root: &Path, data_dir: &Path) -> Option<String> {
    if !path.is_absolute() {
        return Some("Usa una ruta completa.".into());
    }
    if !path.is_dir() {
        return Some("Esa carpeta no existe.".into());
    }
    if paths::is_inside(path, data_dir) || paths::is_inside(data_dir, path) {
        return Some("Esa carpeta contiene los datos privados de Bakin.".into());
    }
    if paths::is_inside(path, download_root) || paths::is_inside(download_root, path) {
        return Some("Esa carpeta se superpone con la carpeta de descargas, que ya está en la biblioteca.".into());
    }
    for other in user_folders(data_dir) {
        if paths::is_inside(path, &other) || paths::is_inside(&other, path) {
            return Some(format!("Se superpone con {}, que ya está en la biblioteca.", path_str(&other)));
        }
    }
    None
}

/// `library.sync_preset_folders`: presets that save outside the download folder show those
/// folders in the library too, each once (removed by the user, never added back). The
/// presets are read from `media.json` as they are (the engine owns that file).
pub fn sync_preset_folders(download_root: &Path, data_dir: &Path) -> Vec<String> {
    let presets = std::fs::read(data_dir.join("media.json"))
        .ok()
        .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
        .and_then(|v| v.get("presets").and_then(Value::as_array).cloned())
        .unwrap_or_default();
    let data = folders_data(data_dir);
    let mut offered: HashSet<String> = match data.get("offered") {
        Some(Value::Array(a)) => a.iter().map(|x| x.as_str().map(str::to_string).unwrap_or_else(|| x.to_string()).to_lowercase()).collect(),
        _ => HashSet::new(),
    };
    let mut added = Vec::new();
    for preset in &presets {
        let folder = preset.get("folder").and_then(Value::as_str).unwrap_or("").trim();
        let f = expand_user(if folder.is_empty() { "Música" } else { folder });
        if !f.is_absolute() || !f.is_dir() {
            continue;
        }
        let f = paths::resolve(&f);
        let key = path_str(&f).to_lowercase();
        if offered.contains(&key) {
            continue;
        }
        offered.insert(key);
        if check_new_folder(&f, download_root, data_dir).is_none() {
            let mut all = user_folders(data_dir);
            all.push(f.clone());
            if save_user_folders(data_dir, &all).is_ok() {
                added.push(path_str(&f));
            }
        }
    }
    let mut data = folders_data(data_dir);
    let mut sorted: Vec<String> = offered.into_iter().collect();
    sorted.sort();
    data.insert("offered".into(), json!(sorted));
    let _ = crate::write_json_atomic(&folders_file(data_dir), &Value::Object(data), Some(1));
    added
}

// ------------------------------------------------------- Música and Imágenes

/// `library-folders.json`'s lists of the folders the user added from Imágenes / from Música
/// (paths in lower case; QA C970).
const PHOTO_FOLDERS: &str = "photo_folders";
const MUSIC_FOLDERS: &str = "music_folders";

fn space_list(data: &Map<String, Value>, key: &str) -> HashSet<String> {
    data.get(key).and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).map(str::to_lowercase).collect()
}

/// Records that the user added `folder` from Imágenes (`photos`) or from Música.
pub fn mark_folder_space(data_dir: &Path, folder: &Path, photos: bool) -> std::io::Result<()> {
    let mut data = folders_data(data_dir);
    let key = if photos { PHOTO_FOLDERS } else { MUSIC_FOLDERS };
    let mut list: Vec<String> = space_list(&data, key).into_iter().collect();
    let me = path_str(folder).to_lowercase();
    if !list.contains(&me) {
        list.push(me);
    }
    list.sort();
    data.insert(key.into(), json!(list));
    crate::write_json_atomic(&folders_file(data_dir), &Value::Object(data), Some(1))
}

/// A folder left the library: where it was added from goes too.
fn forget_folder_space(data_dir: &Path, gone: &[PathBuf]) {
    if gone.is_empty() {
        return;
    }
    let mut data = folders_data(data_dir);
    let drop: HashSet<String> = gone.iter().map(|p| path_str(p).to_lowercase()).collect();
    for key in [PHOTO_FOLDERS, MUSIC_FOLDERS] {
        if data.contains_key(key) {
            let mut list: Vec<String> = space_list(&data, key).into_iter().filter(|p| !drop.contains(p)).collect();
            list.sort();
            data.insert(key.into(), json!(list));
        }
    }
    let _ = crate::write_json_atomic(&folders_file(data_dir), &Value::Object(data), Some(1));
}

/// `library.music_roots`: the folders the music presets download into (`media.json`'s presets
/// in audio mode; relative ones inside the download folder), resolved. Before any preset exists,
/// «Música» in the download folder (the built-in ones' folder).
pub fn music_roots(download_root: &Path, data_dir: &Path) -> Vec<PathBuf> {
    let presets = std::fs::read(data_dir.join("media.json"))
        .ok()
        .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
        .and_then(|v| v.get("presets").and_then(Value::as_array).cloned())
        .filter(|p| !p.is_empty())
        .unwrap_or_else(|| vec![json!({"folder": "Música", "mode": "audio"})]);
    let mut out: Vec<PathBuf> = Vec::new();
    for p in &presets {
        if p.get("mode").and_then(Value::as_str).unwrap_or("audio") != "audio" {
            continue;
        }
        let folder = p.get("folder").and_then(Value::as_str).unwrap_or("").trim();
        let f = expand_user(if folder.is_empty() { "Música" } else { folder });
        let f = paths::resolve(&if f.is_absolute() { f } else { download_root.join(f) });
        // a preset saving straight into the download folder (or above it) doesn't make
        // Wallhaven's folder or the videos Música's
        if paths::is_inside(download_root, &f) {
            continue;
        }
        if !out.iter().any(|o| path_str(o).to_lowercase() == path_str(&f).to_lowercase()) {
            out.push(f);
        }
    }
    out
}

/// Which parts of the library are Música's only (QA C970, the user's decision 2026-12-07:
/// «Imágenes never scans the music folders»). A music preset's folder and everything under it,
/// and a folder the user added from Música, keep only their songs: a cover, a scan of the
/// booklet or a video there is never one of Imágenes' pictures. A folder the user added from
/// Imágenes always shows whole, even when it's a music folder too. A folder added before Bakin
/// remembered where (no list knows it) goes by what it holds: more songs than anything else, music.
#[derive(Clone, Debug, Default)]
pub struct Spaces {
    photos: HashSet<String>,
    music: HashSet<String>,
    roots: Vec<PathBuf>,
}

/// What a collection keeps of its files besides the songs.
#[derive(Clone, Debug, PartialEq)]
pub enum MusicPart {
    /// Nothing is Música's only: every file shows.
    None,
    /// All of it: only the songs.
    All,
    /// These subfolders (`rel` prefixes, lower case, `/`): only their songs.
    Dirs(Vec<String>),
    /// Not known: all of it when the songs are more than half of its files, else nothing.
    ByContent,
}

impl Spaces {
    pub fn load(download_root: &Path, data_dir: &Path) -> Spaces {
        let data = folders_data(data_dir);
        Spaces { photos: space_list(&data, PHOTO_FOLDERS), music: space_list(&data, MUSIC_FOLDERS), roots: music_roots(download_root, data_dir) }
    }

    /// The user added it from Imágenes.
    pub fn photos_added(&self, root: &Path) -> bool {
        self.photos.contains(&path_str(root).to_lowercase())
    }

    /// A music preset's folder (or one under it), or added from Música.
    pub fn music_root(&self, col: &Collection) -> bool {
        self.music.contains(&path_str(&col.root).to_lowercase()) || self.roots.iter().any(|r| paths::is_inside(&col.root, r))
    }

    pub fn music_part(&self, col: &Collection) -> MusicPart {
        let key = path_str(&col.root).to_lowercase();
        if self.photos.contains(&key) {
            return MusicPart::None;
        }
        if self.music_root(col) {
            return MusicPart::All;
        }
        let dirs: Vec<String> =
            self.roots.iter().filter(|r| paths::is_inside(r, &col.root)).filter_map(|r| ids::rel_posix(&col.root, r)).map(|r| r.to_lowercase()).filter(|r| !r.is_empty()).collect();
        if !dirs.is_empty() {
            return MusicPart::Dirs(dirs);
        }
        // the rest by what it holds: Wallhaven's and Videos never have a song; a Bakin music
        // folder a preset no longer points at still does
        MusicPart::ByContent
    }
}

/// Keeps of `entries` (a collection's files) what its [`MusicPart`] lets Imágenes see, and
/// says whether the whole collection is Música's.
fn keep_for_spaces(part: &MusicPart, entries: Vec<Entry>) -> (Vec<Entry>, bool) {
    let audio = |e: &Entry| e.kind == "audio";
    match part {
        MusicPart::None => (entries, false),
        MusicPart::All => (entries.into_iter().filter(audio).collect(), true),
        MusicPart::Dirs(dirs) => {
            let inside = |e: &Entry| {
                let rel = e.rel.to_lowercase();
                dirs.iter().any(|d| rel.starts_with(&format!("{d}/")))
            };
            (entries.into_iter().filter(|e| audio(e) || !inside(e)).collect(), false)
        }
        MusicPart::ByContent => {
            if entries.iter().filter(|e| audio(e)).count() * 2 > entries.len() {
                (entries.into_iter().filter(audio).collect(), true)
            } else {
                (entries, false)
            }
        }
    }
}

/// `library.resolve`: the file of `rel` inside the collection, never outside it.
pub fn resolve(col: &Collection, rel: &str) -> Option<PathBuf> {
    if rel.is_empty() || rel.starts_with(['/', '\\']) || rel.contains(':') || rel.split(['/', '\\']).any(|p| p == "..") {
        return None;
    }
    let p = PathBuf::from(path_str(&col.root.join(rel)));
    paths::is_inside(&p, &col.root).then_some(p)
}

/// `library.clean_tag`.
pub fn clean_tag(tag: &str) -> String {
    tag.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(40).collect()
}

// ------------------------------------------------------------------ walking

/// A file as the walk finds it, before its facts.
#[derive(Clone, Debug)]
struct Entry {
    rel: String,
    name: String,
    path: String,
    ext: String,
    kind: &'static str,
    size: u64,
    mtime: i64,
}

impl Entry {
    fn key(&self) -> String {
        format!("{}|{}|{}", self.path, self.size, self.mtime)
    }

    /// Whether this file has facts to read (an image's size, a song's tags).
    fn has_facts(&self) -> bool {
        (self.kind == "image" && thumbs::THUMBABLE.contains(&self.ext.as_str())) || self.kind == "audio"
    }
}

/// `library.scan`'s walk: `os.walk` order (a folder's files, then its subfolders), the same
/// files skipped. None when the root isn't a folder.
fn walk(root: &Path, media: bool) -> Option<Vec<Entry>> {
    if !root.is_dir() {
        return None;
    }
    let mut out = Vec::new();
    walk_dir(root, root, media, &mut out);
    Some(out)
}

fn walk_dir(root: &Path, dir: &Path, media: bool, out: &mut Vec<Entry>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    let mut files = Vec::new();
    let mut dirs = Vec::new();
    for e in entries.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        match e.file_type() {
            Ok(t) if t.is_dir() => dirs.push(name),
            // os.walk: a link to a folder counts as a folder but isn't entered
            Ok(t) if t.is_symlink() && e.path().is_dir() => {}
            Ok(_) => files.push(name),
            Err(_) => {}
        }
    }
    let music_here = ids::has_media(&files);
    let covers_only = media && music_here;
    for name in &files {
        let ext = ids::suffix(name).to_lowercase();
        if covers_only && ids::IMAGE.contains(&ext.as_str()) {
            continue;
        }
        if ids::skip_file(name) || ids::belongs_to_music(&ext, music_here) {
            continue;
        }
        let p = dir.join(name);
        let Ok(st) = std::fs::metadata(&p) else { continue };
        if ids::is_empty_media(ids::kind_of(&ext), st.len()) {
            continue;
        }
        let Some(rel) = ids::rel_posix(root, &p) else { continue };
        out.push(Entry { rel, name: name.clone(), path: path_str(&p), kind: ids::kind_of(&ext), ext, size: st.len(), mtime: ids::mtime_secs(&st) });
    }
    for d in dirs {
        if !ids::skip_dir(&d) {
            walk_dir(root, &dir.join(d), media, out);
        }
    }
}

/// Whether a root might hang (not a fixed local drive), and the test hook's delay.
fn slow_root(opts: &Options, root: &Path) -> Option<Duration> {
    if let Some(hook) = &opts.hooks.slow_root {
        if let Some(d) = hook(root) {
            return Some(d);
        }
    }
    (!trash::is_fixed_drive(root)).then_some(Duration::ZERO)
}

/// Below normal: a game in front keeps its CPU.
pub(crate) fn lower_priority() {
    #[cfg(windows)]
    // SAFETY: changes only this thread's priority, through its pseudo-handle.
    unsafe {
        use windows::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL};
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL);
    }
}

fn read_facts(e: &Entry) -> Facts {
    if e.kind == "audio" {
        let info = tags::read(Path::new(&e.path));
        Facts { audio: Some(Audio::from_info(&info)), ..Facts::default() }
    } else {
        Facts { dims: imageinfo::dims(Path::new(&e.path)), ..Facts::default() }
    }
}

/// Read the facts of many files on `threads` threads at below-normal priority.
fn read_all(todo: &[Entry], threads: usize) -> Vec<Facts> {
    let threads = threads.clamp(1, 8).min(todo.len().max(1));
    if threads <= 1 || todo.len() < 4 {
        return todo.iter().map(read_facts).collect();
    }
    let next = std::sync::atomic::AtomicUsize::new(0);
    let out: Vec<Mutex<Option<Facts>>> = todo.iter().map(|_| Mutex::new(None)).collect();
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| {
                lower_priority();
                loop {
                    let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let Some(e) = todo.get(i) else { break };
                    *out[i].lock().unwrap() = Some(read_facts(e));
                }
            });
        }
    });
    out.into_iter().map(|m| m.into_inner().unwrap().unwrap_or_default()).collect()
}

// ------------------------------------------------------------- the index

fn strs(v: Option<&Value>) -> Vec<String> {
    match v {
        Some(Value::Array(a)) => a.iter().map(|x| x.as_str().map(str::to_string).unwrap_or_else(|| x.to_string())).collect(),
        _ => Vec::new(),
    }
}

fn int(v: Option<&Value>, default: i64) -> i64 {
    match v {
        Some(Value::Number(n)) => n.as_i64().or_else(|| n.as_f64().map(|f| f as i64)).unwrap_or(default),
        Some(Value::String(s)) => s.trim().parse().unwrap_or(default),
        _ => default,
    }
}

fn plural(n: usize) -> &'static str {
    if n != 1 {
        "s"
    } else {
        ""
    }
}

/// `time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime())`.
pub fn utc_now_iso() -> String {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
    let (days, rem) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
    // days since 1970-01-01 to a civil date (Howard Hinnant's algorithm)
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

/// A JPEG file as a `data:` URI (the overview's covers, like `library.thumb`).
fn data_uri(path: &Path) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let Ok(b) = std::fs::read(path) else { return String::new() };
    let mut s = String::with_capacity(b.len() * 4 / 3 + 30);
    s.push_str("data:image/jpeg;base64,");
    for c in b.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        s.push(T[(n >> 18) as usize & 63] as char);
        s.push(T[(n >> 12) as usize & 63] as char);
        s.push(if c.len() > 1 { T[(n >> 6) as usize & 63] as char } else { '=' });
        s.push(if c.len() > 2 { T[n as usize & 63] as char } else { '=' });
    }
    s
}

impl Index {
    pub fn new(data_dir: PathBuf, opts: Options) -> Index {
        Index {
            data_dir,
            opts,
            snap: RwLock::new(Arc::new(Snapshot::default())),
            stale: std::sync::atomic::AtomicBool::new(true),
            write: Mutex::new(()),
            stats: Mutex::new(Stats::default()),
            in_flight: Arc::new(Mutex::new(HashSet::new())),
            cache_dirty: std::sync::atomic::AtomicBool::new(false),
            generation: std::sync::atomic::AtomicU64::new(0),
            colors_busy: std::sync::atomic::AtomicBool::new(false),
            colors_again: std::sync::atomic::AtomicBool::new(false),
        }
    }

    pub fn data_dir(&self) -> &Path {
        &self.data_dir
    }

    pub fn stats(&self) -> Stats {
        self.stats.lock().unwrap().clone()
    }

    pub fn generation(&self) -> u64 {
        self.generation.load(std::sync::atomic::Ordering::SeqCst)
    }

    /// `_lib_invalidate`: the next answer rescans (incrementally).
    pub fn invalidate(&self) {
        self.stale.store(true, std::sync::atomic::Ordering::SeqCst);
    }

    /// What the index holds now, without rescanning (the native window draws from it at once).
    pub fn current(&self) -> Arc<Snapshot> {
        self.snap.read().unwrap().clone()
    }

    /// The index, rescanned first if it was invalidated or the download folder changed.
    pub fn snapshot(&self) -> Arc<Snapshot> {
        let root = library_root(&self.data_dir);
        {
            let s = self.snap.read().unwrap();
            if s.loaded && s.root == root && !self.stale.load(std::sync::atomic::Ordering::SeqCst) {
                return s.clone();
            }
        }
        let _g = self.write.lock().unwrap();
        {
            let s = self.snap.read().unwrap();
            if s.loaded && s.root == root && !self.stale.load(std::sync::atomic::Ordering::SeqCst) {
                return s.clone();
            }
        }
        self.refresh_locked(&root, &HashSet::new());
        self.current()
    }

    /// Rescan now (incrementally). True when something the window shows changed.
    pub fn refresh(&self) -> bool {
        self.refresh_paths(&HashSet::new())
    }

    /// Rescan, reading again the facts of these files whatever their `(size, mtime)` (the
    /// watcher saw them change: a song retagged keeps its size and second).
    pub fn refresh_paths(&self, force: &HashSet<String>) -> bool {
        let root = library_root(&self.data_dir);
        let _g = self.write.lock().unwrap();
        self.refresh_locked(&root, force)
    }

    fn refresh_locked(&self, root: &Path, force: &HashSet<String>) -> bool {
        let t0 = Instant::now();
        let old = self.current();
        let cols = collections(root, &self.data_dir);
        let mut unavailable = HashSet::new();
        let mut walked: Vec<Vec<Entry>> = Vec::with_capacity(cols.len());
        for col in &cols {
            match self.walk_col(col) {
                Ok(Some(e)) => walked.push(e),
                Ok(None) => walked.push(Vec::new()),
                Err(()) => {
                    unavailable.insert(col.id.clone());
                    walked.push(Vec::new());
                }
            }
        }
        // Música's folders keep only their songs: Imágenes never sees (or reads) the rest (C970)
        let spaces = Spaces::load(root, &self.data_dir);
        let (mut music_cols, mut songs_only) = (HashSet::new(), HashSet::new());
        let walked: Vec<Vec<Entry>> = cols
            .iter()
            .zip(walked)
            .map(|(col, entries)| {
                let (kept, whole) = keep_for_spaces(&spaces.music_part(col), entries);
                if whole {
                    songs_only.insert(col.id.clone());
                }
                if whole || spaces.music_root(col) {
                    music_cols.insert(col.id.clone());
                }
                kept
            })
            .collect();
        // the facts: ours, else the engine's caches, else read from the file
        let mut facts: HashMap<String, Facts> = HashMap::new();
        let mut todo: Vec<Entry> = Vec::new();
        let mut engine_tags: Option<HashMap<String, Value>> = None;
        let mut engine_images: Option<HashMap<String, imageinfo::Known>> = None;
        let mut imported = 0;
        for e in walked.iter().flatten().filter(|e| e.has_facts()) {
            let key = e.key();
            if facts.contains_key(&key) {
                continue;
            }
            if !force.contains(&e.path) {
                if let Some(f) = old.facts.get(&key) {
                    let mut f = f.clone();
                    if e.kind == "image" && f.color.is_none() {
                        let known = engine_images.get_or_insert_with(|| imageinfo::load_engine_cache(&self.data_dir));
                        f.color = known.get(&key).and_then(|k| k.color.clone());
                    }
                    facts.insert(key, f);
                    continue;
                }
                if e.kind == "audio" {
                    let cache = engine_tags.get_or_insert_with(|| self.load_engine_tags());
                    if let Some(a) = cache.get(&key).and_then(Audio::from_json) {
                        facts.insert(key, Facts { audio: Some(a), ..Facts::default() });
                        imported += 1;
                        continue;
                    }
                } else {
                    let known = engine_images.get_or_insert_with(|| imageinfo::load_engine_cache(&self.data_dir));
                    if let Some(k) = known.get(&key).filter(|k| k.dims.is_some()) {
                        facts.insert(key, Facts { dims: k.dims, color: k.color.clone(), audio: None });
                        imported += 1;
                        continue;
                    }
                }
            }
            todo.push(e.clone());
        }
        let read = read_all(&todo, self.opts.threads);
        let n_read = todo.len();
        for (e, f) in todo.iter().zip(read) {
            let mut f = f;
            if e.kind == "image" {
                let known = engine_images.get_or_insert_with(|| imageinfo::load_engine_cache(&self.data_dir));
                if let Some(k) = known.get(&e.key()) {
                    f.color = f.color.or_else(|| k.color.clone());
                }
            }
            facts.insert(e.key(), f);
        }
        // the items, with favourites and tags from each collection's meta
        let mut items = Vec::new();
        let mut files = HashMap::new();
        for (col, entries) in cols.iter().zip(&walked) {
            let mut meta = Meta::load(&col.meta_path);
            let mut changed = false;
            for e in entries {
                if meta.deleted.contains_key(&e.rel) {
                    // put back by hand (e.g. from the Recycle Bin)
                    meta.deleted.shift_remove(&e.rel);
                    changed = true;
                }
            }
            if changed {
                let _ = meta.save();
            }
            files.insert(col.id.clone(), entries.iter().map(|e| (e.rel.clone(), e.size, e.mtime)).collect::<Vec<_>>());
            for e in entries {
                let f = facts.get(&e.key()).cloned().unwrap_or_default();
                items.push(Item {
                    id: ids::item_id(&col.id, &e.rel),
                    col: col.id.clone(),
                    rel: e.rel.clone(),
                    name: e.name.clone(),
                    path: e.path.clone(),
                    kind: e.kind,
                    ext: e.ext.clone(),
                    size: e.size,
                    mtime: e.mtime,
                    fav: meta.fav(&e.rel),
                    tags: meta.tags(&e.rel),
                    dims: if e.kind == "image" { f.dims } else { None },
                    audio: if e.kind == "audio" { f.audio.clone().or_else(|| Some(Audio::default())) } else { None },
                    color: f.color.clone(),
                });
            }
        }
        let changed = !old.loaded || old.items != items || old.cols != cols || old.unavailable != unavailable || old.music_cols != music_cols || old.songs_only != songs_only;
        if n_read > 0 || imported > 0 || old.files != files || old.root != root {
            self.cache_dirty.store(true, std::sync::atomic::Ordering::SeqCst);
        }
        if old.cols.iter().map(|c| &c.root).ne(cols.iter().map(|c| &c.root)) || old.root != root {
            self.generation.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        }
        let snap = Snapshot { root: root.to_path_buf(), cols, items, unavailable, music_cols, songs_only, files, facts, loaded: true };
        *self.snap.write().unwrap() = Arc::new(snap);
        self.stale.store(false, std::sync::atomic::Ordering::SeqCst);
        {
            let mut st = self.stats.lock().unwrap();
            st.facts_read += n_read;
            st.facts_imported += imported;
            st.refreshes += 1;
            st.last_refresh_ms = t0.elapsed().as_millis();
        }
        if self.cache_dirty.load(std::sync::atomic::Ordering::SeqCst) {
            self.save_cache();
        }
        changed
    }

    /// Walk a collection: Ok(None) when its folder isn't there, Err when a slow root didn't
    /// answer in time (its walk goes on in its thread; the next rescan asks again).
    fn walk_col(&self, col: &Collection) -> Result<Option<Vec<Entry>>, ()> {
        let media = col.kind == ColKind::Media;
        let Some(delay) = slow_root(&self.opts, &col.root) else { return Ok(walk(&col.root, media)) };
        let root = col.root.clone();
        {
            let mut busy = self.in_flight.lock().unwrap();
            if busy.contains(&root) {
                return Err(());
            }
            busy.insert(root.clone());
        }
        let (tx, rx) = std::sync::mpsc::channel();
        let busy = self.in_flight.clone();
        let r = root.clone();
        std::thread::Builder::new()
            .name("bakin-index-slow-root".into())
            .spawn(move || {
                lower_priority();
                if !delay.is_zero() {
                    std::thread::sleep(delay);
                }
                let out = walk(&r, media);
                busy.lock().unwrap().remove(&r);
                let _ = tx.send(out);
            })
            .map_err(|_| ())?;
        rx.recv_timeout(self.opts.slow_timeout).map_err(|_| ())
    }

    fn load_engine_tags(&self) -> HashMap<String, Value> {
        let p = self.data_dir.join("library").join("audio-tags.json");
        let Some(v) = std::fs::read(p).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok()) else { return HashMap::new() };
        if v.get("v").and_then(Value::as_u64) != Some(AUDIO_TAGS_VERSION) {
            return HashMap::new();
        }
        v.get("items").and_then(Value::as_object).map(|m| m.iter().map(|(k, v)| (k.clone(), v.clone())).collect()).unwrap_or_default()
    }

    // ------------------------------------------------------------- the cache

    /// Load the cache as the index (no walk, no reads): the window can draw at once. The next
    /// answer still rescans (incrementally: only new or changed files are read). False when
    /// there is no cache for this download folder.
    pub fn open_cached(&self) -> bool {
        let root = library_root(&self.data_dir);
        let Some(v) = std::fs::read(cache_file(&self.data_dir)).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok()) else {
            return false;
        };
        if v.get("v").and_then(Value::as_u64) != Some(CACHE_VERSION) || v.get("root").and_then(Value::as_str) != Some(path_str(&root).as_str()) {
            return false;
        }
        let mut facts = HashMap::new();
        for (k, f) in v.get("facts").and_then(Value::as_object).into_iter().flatten() {
            let dims = match (f.get("w").and_then(Value::as_u64), f.get("h").and_then(Value::as_u64)) {
                (Some(w), Some(h)) => Some((w as u32, h as u32)),
                _ => None,
            };
            facts.insert(
                k.clone(),
                Facts { dims, color: f.get("c").and_then(Value::as_str).map(str::to_string), audio: f.get("a").and_then(Audio::from_json) },
            );
        }
        let mut cols = Vec::new();
        let mut files = HashMap::new();
        let mut items = Vec::new();
        let (mut music_cols, mut songs_only) = (HashSet::new(), HashSet::new());
        for c in v.get("cols").and_then(Value::as_array).into_iter().flatten() {
            let id = c.get("id").and_then(Value::as_str).unwrap_or("").to_string();
            if c.get("music").and_then(Value::as_bool) == Some(true) {
                music_cols.insert(id.clone());
            }
            if c.get("songs_only").and_then(Value::as_bool) == Some(true) {
                songs_only.insert(id);
            }
            let s = |k: &str| c.get(k).and_then(Value::as_str).unwrap_or("").to_string();
            let kind = if s("kind") == "folder" { ColKind::Folder } else { ColKind::Media };
            let root_c = PathBuf::from(s("root"));
            let id = s("id");
            let col = Collection { meta_path: meta::meta_path(&id, &root_c, &self.data_dir), id, kind, name: s("name"), root: root_c };
            let meta = Meta::load(&col.meta_path);
            let mut list = Vec::new();
            for f in c.get("files").and_then(Value::as_array).into_iter().flatten() {
                let (Some(rel), Some(size), Some(mtime)) = (f[0].as_str(), f[1].as_u64(), f[2].as_i64()) else { continue };
                list.push((rel.to_string(), size, mtime));
                let name = rel.rsplit('/').next().unwrap_or(rel).to_string();
                let ext = ids::suffix(&name).to_lowercase();
                let kind = ids::kind_of(&ext);
                let path = path_str(&col.root.join(rel));
                let fa = facts.get(&format!("{path}|{size}|{mtime}")).cloned().unwrap_or_default();
                items.push(Item {
                    id: ids::item_id(&col.id, rel),
                    col: col.id.clone(),
                    rel: rel.to_string(),
                    name,
                    path,
                    kind,
                    ext,
                    size,
                    mtime,
                    fav: meta.fav(rel),
                    tags: meta.tags(rel),
                    dims: if kind == "image" { fa.dims } else { None },
                    audio: if kind == "audio" { fa.audio.clone().or_else(|| Some(Audio::default())) } else { None },
                    color: fa.color.clone(),
                });
            }
            files.insert(col.id.clone(), list);
            cols.push(col);
        }
        let _g = self.write.lock().unwrap();
        *self.snap.write().unwrap() = Arc::new(Snapshot { root, cols, items, unavailable: HashSet::new(), music_cols, songs_only, files, facts, loaded: true });
        self.stale.store(true, std::sync::atomic::Ordering::SeqCst);
        true
    }

    /// Write the cache (atomically). Only the facts of files still in the library are kept.
    pub fn save_cache(&self) {
        let s = self.current();
        if !s.loaded {
            return;
        }
        let mut live: HashSet<String> = HashSet::new();
        let cols: Vec<Value> = s
            .cols
            .iter()
            .map(|c| {
                let files = s.files.get(&c.id).cloned().unwrap_or_default();
                for (rel, size, mtime) in &files {
                    live.insert(format!("{}|{size}|{mtime}", path_str(&c.root.join(rel))));
                }
                json!({"id": c.id, "kind": c.kind.as_str(), "name": c.name, "root": path_str(&c.root),
                       "music": s.music_cols.contains(&c.id), "songs_only": s.songs_only.contains(&c.id),
                       "files": files.iter().map(|(r, sz, m)| json!([r, sz, m])).collect::<Vec<_>>()})
            })
            .collect();
        let mut facts = Map::new();
        for (k, f) in &s.facts {
            if !live.contains(k) {
                continue;
            }
            let mut o = Map::new();
            if let Some((w, h)) = f.dims {
                o.insert("w".into(), json!(w));
                o.insert("h".into(), json!(h));
            }
            if let Some(c) = &f.color {
                o.insert("c".into(), json!(c));
            }
            if let Some(a) = &f.audio {
                o.insert("a".into(), a.info_json());
            }
            facts.insert(k.clone(), Value::Object(o));
        }
        let v = json!({"v": CACHE_VERSION, "root": path_str(&s.root), "cols": cols, "facts": facts});
        let path = cache_file(&self.data_dir);
        let write = || -> std::io::Result<()> {
            let dir = path.parent().unwrap();
            std::fs::create_dir_all(dir)?;
            let mut tmp = tempfile::Builder::new().prefix(".library-index").suffix(".tmp").tempfile_in(dir)?;
            std::io::Write::write_all(&mut tmp, &serde_json::to_vec(&v).unwrap_or_default())?;
            tmp.persist(&path).map_err(|e| e.error)?;
            Ok(())
        };
        if write().is_ok() {
            self.cache_dirty.store(false, std::sync::atomic::Ordering::SeqCst);
        }
    }

    // ------------------------------------------------------------- colours (I3)

    /// Work out the dominant colour of the images that don't have it yet, from their
    /// thumbnail when there is one. `stop` is asked before each image. Returns how many.
    pub fn measure_colors(&self, stop: &dyn Fn() -> bool) -> usize {
        self.measure_colors_with(stop, Duration::ZERO)
    }

    /// The same, gently: `pause` between images (the background pass rests 5 ms, as Python).
    pub fn measure_colors_with(&self, stop: &dyn Fn() -> bool, pause: Duration) -> usize {
        let s = self.snapshot();
        let todo: Vec<Item> = s.items.iter().filter(|i| i.kind == "image" && i.dims.is_some() && i.color.is_none()).cloned().collect();
        let mut done: Vec<(String, String)> = Vec::new();
        let mut n = 0;
        for (i, it) in todo.iter().enumerate() {
            if stop() {
                break;
            }
            let thumb = thumbs::cache_path(&self.data_dir, &it.thumb_item(), thumbs::Size::Fit(thumbs::THUMB_PX));
            let c = imageinfo::measure_color(Path::new(&it.path), Some(&thumb));
            done.push((format!("{}|{}|{}", it.path, it.size, it.mtime), c));
            n += 1;
            if (i + 1) % 25 == 0 {
                self.apply_colors(std::mem::take(&mut done));
            }
            if !pause.is_zero() {
                std::thread::sleep(pause);
            }
        }
        self.apply_colors(done);
        n
    }

    fn apply_colors(&self, done: Vec<(String, String)>) {
        if done.is_empty() {
            return;
        }
        let _g = self.write.lock().unwrap();
        let mut s = (*self.current()).clone();
        let by_key: HashMap<String, String> = done.into_iter().collect();
        for (k, c) in &by_key {
            if let Some(f) = s.facts.get_mut(k) {
                f.color = Some(c.clone());
            }
        }
        for it in &mut s.items {
            if let Some(c) = by_key.get(&format!("{}|{}|{}", it.path, it.size, it.mtime)) {
                it.color = Some(c.clone());
            }
        }
        *self.snap.write().unwrap() = Arc::new(s);
        self.cache_dirty.store(true, std::sync::atomic::Ordering::SeqCst);
    }

    /// The colour pass on a thread of its own at below-normal priority (`_start_colors`): the
    /// images without their colour yet. Like the engine, again after each rescan (a photo copied
    /// in or downloaded later gets its colour too: QA C46); one pass at a time, and one asked for
    /// while a pass runs goes again right after it.
    pub fn start_colors(self: &Arc<Self>, stop: Arc<std::sync::atomic::AtomicBool>) {
        use std::sync::atomic::Ordering::SeqCst;
        self.colors_again.store(true, SeqCst);
        if self.colors_busy.swap(true, SeqCst) {
            return;
        }
        let me = self.clone();
        let _ = std::thread::Builder::new().name("bakin-colors".into()).spawn(move || {
            lower_priority();
            loop {
                while me.colors_again.swap(false, SeqCst) && !stop.load(SeqCst) {
                    let n = me.measure_colors_with(&|| stop.load(std::sync::atomic::Ordering::Relaxed), Duration::from_millis(5));
                    if n > 0 {
                        me.save_cache();
                    }
                }
                me.colors_busy.store(false, SeqCst);
                // asked for between the last check and here: take it again (or the caller's own
                // thread does, having seen busy)
                if !me.colors_again.load(SeqCst) || stop.load(SeqCst) || me.colors_busy.swap(true, SeqCst) {
                    break;
                }
            }
        });
    }

    // ------------------------------------------------------------- queries

    /// `library_items`: a page of a list (`filters` as `libFilters()` sends them), each item
    /// with its thumbnail's file (made if needed). `offset` ≥ 0, 1 ≤ `limit` ≤ 120.
    pub fn items(&self, filters: &Value, offset: i64, limit: i64) -> Value {
        let s = self.snapshot();
        let found = query(&s.items, filters);
        let offset = offset.max(0) as usize;
        let limit = limit.clamp(1, 120) as usize;
        let page: Vec<&Item> = found.iter().skip(offset).take(limit).map(|&i| &s.items[i]).collect();
        let thumbs = self.page_thumbs(&page);
        let out: Vec<Value> = page
            .iter()
            .zip(thumbs)
            .map(|(it, t)| {
                let mut m = it.to_json();
                m.insert("thumb".into(), json!(t));
                Value::Object(m)
            })
            .collect();
        json!({"total": found.len(), "offset": offset, "items": out})
    }

    /// The page's thumbnails (photos at 420, a song's cover at 96), on 2 threads.
    fn page_thumbs(&self, page: &[&Item]) -> Vec<String> {
        let one = |it: &Item| -> String {
            let size = match it.kind {
                "image" => thumbs::Size::Fit(thumbs::THUMB_PX),
                "audio" => thumbs::Size::Fit(thumbs::ROW_PX),
                _ => return String::new(),
            };
            let ti = it.thumb_item();
            if !ti.thumbable() {
                return String::new();
            }
            thumbs::thumb_file(&self.data_dir, &ti, size).map(|p| p.to_string_lossy().into_owned()).unwrap_or_default()
        };
        if page.len() < 4 {
            return page.iter().map(|it| one(it)).collect();
        }
        let next = std::sync::atomic::AtomicUsize::new(0);
        let out: Vec<Mutex<String>> = page.iter().map(|_| Mutex::new(String::new())).collect();
        std::thread::scope(|sc| {
            for _ in 0..2 {
                sc.spawn(|| loop {
                    let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let Some(it) = page.get(i) else { break };
                    *out[i].lock().unwrap() = one(it);
                });
            }
        });
        out.into_iter().map(|m| m.into_inner().unwrap()).collect()
    }

    /// The items of a list, in order (no paging, no thumbnails): the native window's list.
    pub fn query(&self, filters: &Value) -> Vec<Item> {
        let s = self.snapshot();
        query(&s.items, filters).into_iter().map(|i| s.items[i].clone()).collect()
    }

    /// `library_overview` (the sidebar's cards and counts). `refresh`: rescan first.
    pub fn overview(&self, refresh: bool) -> Value {
        let root = library_root(&self.data_dir);
        let mut refresh = refresh;
        if !sync_preset_folders(&root, &self.data_dir).is_empty() {
            refresh = true; // a preset's folder just joined the library
        }
        if refresh {
            self.invalidate();
        }
        let s = self.snapshot();
        let mut cols = Vec::new();
        let mut tags: Vec<(String, usize)> = Vec::new();
        let mut kinds: Map<String, Value> = KINDS.iter().map(|k| (k.to_string(), json!(0))).collect();
        let (mut total, mut favs, mut deleted, mut photos, mut photo_favs, mut deleted_audio) = (0usize, 0usize, 0usize, 0usize, 0usize, 0usize);
        for col in &s.cols {
            let items: Vec<&Item> = s.items.iter().filter(|i| i.col == col.id).collect();
            let (music_col, songs_only) = (s.music_cols.contains(&col.id), s.songs_only.contains(&col.id));
            let mut audio = 0;
            for it in &items {
                *kinds.get_mut(it.kind).unwrap() = json!(kinds[it.kind].as_u64().unwrap_or(0) + 1);
                favs += it.fav as usize;
                if it.kind == "audio" {
                    audio += 1;
                } else {
                    photos += 1;
                    photo_favs += it.fav as usize;
                    for t in &it.tags {
                        match tags.iter_mut().find(|(n, _)| n == t) {
                            Some((_, c)) => *c += 1,
                            None => tags.push((t.clone(), 1)),
                        }
                    }
                }
            }
            let gone = Meta::load(&col.meta_path).deleted;
            deleted += gone.len();
            deleted_audio += gone.keys().filter(|rel| ids::kind_of(ids::suffix(rel.rsplit(['/', '\\']).next().unwrap_or(rel))) == "audio").count();
            total += items.len();
            // the newest picture or song of the 5 newest files (Python takes the first one)
            let mut newest = items.clone();
            newest.sort_by_key(|i| -i.date());
            let pick = newest.iter().take(5).find(|i| i.kind == "image" || i.kind == "audio");
            let cover: String = pick
                .map(|it| {
                    let ti = it.thumb_item();
                    if !ti.thumbable() {
                        return String::new();
                    }
                    thumbs::thumb_file(&self.data_dir, &ti, thumbs::Size::Fit(160)).map(|p| data_uri(&p)).unwrap_or_default()
                })
                .unwrap_or_default();
            // the native sidebar draws the same picture from its own cache (B13: it showed a folder);
            // only when there is one (a song without art keeps the folder, like the web)
            let cover_item = pick.filter(|_| !cover.is_empty()).map(|it| json!({"id": it.id, "path": it.path}));
            let unavailable = s.unavailable.contains(&col.id);
            let mut c = json!({"id": col.id, "kind": col.kind.as_str(), "name": col.name, "path": path_str(&col.root),
                               "count": items.len(), "bytes": items.iter().map(|i| i.size).sum::<u64>(),
                               "exists": !unavailable && col.root.is_dir(), "cover": cover, "cover_item": cover_item,
                               "audio": audio, "music": music_col || audio * 2 > items.len(),
                               // Imágenes lists it (a music folder doesn't, unless the user
                               // added it from there: C970)
                               "photos": !songs_only});
            if unavailable {
                c["unavailable"] = json!(true);
            }
            cols.push(c);
        }
        cols.sort_by_key(|c| c["name"].as_str().unwrap_or("").to_lowercase());
        tags.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.to_lowercase().cmp(&b.0.to_lowercase())));
        json!({"root": path_str(&s.root), "collections": cols, "total": total, "favorites": favs,
               "deleted": deleted, "kinds": kinds, "photos": photos, "photo_favorites": photo_favs,
               "deleted_photos": deleted - deleted_audio, "deleted_music": deleted_audio,
               "tags": tags.iter().map(|(n, c)| json!({"name": n, "count": c})).collect::<Vec<_>>()})
    }

    /// The counts of the Música card that need no play counts (songs, artists, albums,
    /// favourites); the rest of `music_overview` comes with core::music (α4).
    pub fn music_counts(&self) -> Value {
        let s = self.snapshot();
        let songs: Vec<&Item> = s.items.iter().filter(|i| i.kind == "audio").collect();
        let fold = |x: &str| query::casefold(x);
        let artists: HashSet<String> = songs.iter().filter_map(|i| i.audio.as_ref()).filter(|a| !a.artist.is_empty()).map(|a| fold(&a.artist)).collect();
        let albums: HashSet<(String, String)> =
            songs.iter().filter_map(|i| i.audio.as_ref()).filter(|a| !a.album.is_empty()).map(|a| (fold(&a.album), fold(&a.artist))).collect();
        json!({"songs": songs.len(), "artists": artists.len(), "albums": albums.len(), "favorites": songs.iter().filter(|i| i.fav).count()})
    }

    /// `library_roots`: the folders whose files the window may show.
    pub fn roots(&self) -> Vec<String> {
        let s = self.snapshot();
        std::iter::once(path_str(&s.root)).chain(s.cols.iter().filter(|c| c.kind == ColKind::Folder).map(|c| path_str(&c.root))).collect()
    }

    /// `_lib_path`: an item's file, only inside its collection and only if it is there.
    pub fn path_of(&self, item_id: &str) -> Option<PathBuf> {
        let (cid, rel) = item_id.split_once('|').unwrap_or((item_id, ""));
        let s = self.snapshot();
        let p = resolve(s.col(cid)?, rel)?;
        p.is_file().then_some(p)
    }

    /// The roots the watcher may watch: the download folder and the user's folders, on fixed
    /// drives only (a network share or a USB disk is never watched).
    pub fn watch_roots(&self) -> Vec<PathBuf> {
        let s = self.current();
        let root = if s.loaded { s.root.clone() } else { library_root(&self.data_dir) };
        std::iter::once(root)
            .chain(s.cols.iter().filter(|c| c.kind == ColKind::Folder).map(|c| c.root.clone()))
            .filter(|r| r.is_dir() && trash::is_fixed_drive(r) && self.opts.hooks.slow_root.as_ref().is_none_or(|h| h(r).is_none()))
            .collect()
    }

    // ------------------------------------------------------------- changes

    /// `_lib_split`: ids grouped by collection (first seen first); unknown or unsafe ones dropped.
    fn split(&self, s: &Snapshot, ids: &[String]) -> Vec<(Collection, Vec<String>)> {
        let mut out: Vec<(Collection, Vec<String>)> = Vec::new();
        for raw in ids {
            let (cid, rel) = raw.split_once('|').unwrap_or((raw.as_str(), ""));
            let Some(col) = s.col(cid) else { continue };
            if resolve(col, rel).is_none() {
                continue;
            }
            match out.iter_mut().find(|(c, _)| c.id == col.id) {
                Some((_, rels)) => rels.push(rel.to_string()),
                None => out.push((col.clone(), vec![rel.to_string()])),
            }
        }
        out
    }

    /// `_lib_refresh_meta`: favourites and tags read again, without walking the disk.
    pub fn refresh_meta(&self) -> bool {
        let _g = self.write.lock().unwrap();
        self.refresh_meta_locked()
    }

    fn refresh_meta_locked(&self) -> bool {
        let mut s = (*self.current()).clone();
        let mut changed = false;
        for col in &s.cols {
            let meta = Meta::load(&col.meta_path);
            for it in s.items.iter_mut().filter(|i| i.col == col.id) {
                let (fav, tags) = (meta.fav(&it.rel), meta.tags(&it.rel));
                if it.fav != fav || it.tags != tags {
                    it.fav = fav;
                    it.tags = tags;
                    changed = true;
                }
            }
        }
        *self.snap.write().unwrap() = Arc::new(s);
        changed
    }

    /// `library_set_favorite`.
    pub fn set_favorite(&self, ids: &[String], value: bool) -> Value {
        let s = self.snapshot();
        let _g = self.write.lock().unwrap();
        let mut n = 0;
        for (col, rels) in self.split(&s, ids) {
            let mut meta = Meta::load(&col.meta_path);
            for rel in &rels {
                meta.update(rel, json!({"fav": value}).as_object().unwrap().clone());
                n += 1;
            }
            let _ = meta.save();
        }
        self.refresh_meta_locked();
        json!({"ok": true, "changed": n})
    }

    /// `library_tag`: add and remove tags (any case counts as the same tag).
    pub fn tag(&self, ids: &[String], add: &[String], remove: &[String]) -> Value {
        let add: Vec<String> = add.iter().map(|t| clean_tag(t)).filter(|t| !t.is_empty()).collect();
        let drop: HashSet<String> = remove.iter().map(|t| clean_tag(t).to_lowercase()).collect();
        let s = self.snapshot();
        let _g = self.write.lock().unwrap();
        for (col, rels) in self.split(&s, ids) {
            let mut meta = Meta::load(&col.meta_path);
            for rel in &rels {
                let mut tags: Vec<String> = meta.tags(rel).into_iter().filter(|t| !drop.contains(&t.to_lowercase())).collect();
                for t in &add {
                    if !tags.iter().any(|x| x.to_lowercase() == t.to_lowercase()) {
                        tags.push(t.clone());
                    }
                }
                tags.truncate(MAX_TAGS);
                meta.update(rel, json!({"tags": tags}).as_object().unwrap().clone());
            }
            let _ = meta.save();
        }
        self.refresh_meta_locked();
        json!({"ok": true})
    }

    /// `library_delete`: to the Windows Recycle Bin, remembered in «Eliminadas» (with the
    /// song's YouTube id, so it can be downloaded again).
    pub fn delete(&self, ids: &[String]) -> Value {
        let s = self.snapshot();
        let _g = self.write.lock().unwrap();
        let mut done = 0;
        let mut failed: Vec<Value> = Vec::new();
        for (col, rels) in self.split(&s, ids) {
            let mut meta = Meta::load(&col.meta_path);
            let mut any = false;
            for rel in rels {
                let p = resolve(&col, &rel).filter(|p| p.is_file());
                let Some(p) = p else {
                    failed.push(json!({"name": rel, "reason": "no se encontró"}));
                    continue;
                };
                let size = std::fs::metadata(&p).map(|m| m.len()).unwrap_or(0);
                if let Err(reason) = trash::send(&p, self.opts.fake_bin.as_deref()) {
                    failed.push(json!({"name": rel, "reason": reason}));
                    continue;
                }
                let mut rec = json!({"at": utc_now_iso(), "path": path_str(&p), "size": size});
                let id = ids::item_id(&col.id, &rel);
                if let Some(yt) = s.items.iter().find(|i| i.id == id).and_then(|i| i.audio.as_ref()).and_then(|a| a.yt_id.clone()) {
                    rec["yt_id"] = json!(yt);
                }
                meta.deleted.insert(rel, rec);
                done += 1;
                any = true;
            }
            if any {
                let _ = meta.save();
            }
        }
        self.invalidate();
        let mut msg = format!("{done} enviado{} a la Papelera de Windows.", plural(done));
        if let Some(first) = failed.first() {
            msg += &format!(" {} no: {}.", failed.len(), first["reason"].as_str().unwrap_or(""));
        }
        json!({"ok": failed.is_empty(), "deleted": done, "failed": failed, "message": msg})
    }

    /// The original path of a «Eliminadas» entry.
    fn deleted_original(col: &Collection, rel: &str, rec: &Value) -> PathBuf {
        rec.get("path")
            .and_then(Value::as_str)
            .filter(|p| !p.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(path_str(&col.root.join(rel))))
    }

    /// The Recycle Bin of the drive `original` was on, read once per drive into `bins`: None when
    /// it can't be read (a drive unplugged, a share): then nobody can say the file left it.
    fn bin_of<'a>(&self, bins: &'a mut HashMap<String, Option<HashMap<String, PathBuf>>>, original: &Path) -> Option<&'a HashMap<String, PathBuf>> {
        let drive = trash::drive(original);
        bins.entry(drive.clone())
            .or_insert_with(|| {
                if drive.is_empty() && self.opts.fake_bin.is_none() {
                    return None;
                }
                let root = trash::bin_root_of(original, self.opts.fake_bin.as_deref());
                root.is_dir().then(|| trash::recycle_bin_index(&root))
            })
            .as_ref()
    }

    /// «Eliminadas» kept in step with the Recycle Bin (QA C1023): an entry whose file left the
    /// bin outside Bakin (the bin emptied, or that file deleted from it) goes; one put back by
    /// hand (Windows' «Restaurar») goes too, and the index sees its file again. Entries on a drive
    /// whose bin can't be read stay. The number of entries dropped.
    pub fn prune_deleted(&self) -> usize {
        let s = self.snapshot();
        let _g = self.write.lock().unwrap();
        let mut bins = HashMap::new();
        let (mut n, mut back) = (0, false);
        for col in &s.cols {
            let mut meta = Meta::load(&col.meta_path);
            let mut gone: Vec<String> = Vec::new();
            for (rel, rec) in &meta.deleted {
                let original = Self::deleted_original(col, rel, rec);
                if original.is_file() {
                    gone.push(rel.clone());
                    back = true;
                    continue;
                }
                if let Some(bin) = self.bin_of(&mut bins, &original) {
                    if !bin.contains_key(&path_str(&original).to_lowercase()) {
                        gone.push(rel.clone());
                    }
                }
            }
            if !gone.is_empty() {
                for r in &gone {
                    meta.deleted.shift_remove(r.as_str());
                }
                let _ = meta.save();
                n += gone.len();
            }
        }
        if back || n > 0 {
            self.invalidate();
        }
        n
    }

    /// `library_purge` («Vaciar» in Eliminadas): these entries' files deleted for good from the
    /// Recycle Bin (its `$R` and `$I`), and the entries forgotten. What already left the bin is
    /// only forgotten.
    pub fn purge(&self, ids: &[String]) -> Value {
        let s = self.snapshot();
        let _g = self.write.lock().unwrap();
        let mut bins = HashMap::new();
        let (mut done, mut freed) = (0usize, 0u64);
        let mut failed: Vec<Value> = Vec::new();
        for (col, rels) in self.split(&s, ids) {
            let mut meta = Meta::load(&col.meta_path);
            let mut any = false;
            for rel in rels {
                let Some(rec) = meta.deleted.get(&rel).cloned() else { continue };
                let original = Self::deleted_original(&col, &rel, &rec);
                let data = self.bin_of(&mut bins, &original).and_then(|b| b.get(&path_str(&original).to_lowercase()).cloned());
                if let Some(data) = data {
                    let size = std::fs::metadata(&data).map(|m| if m.is_dir() { 0 } else { m.len() }).unwrap_or(0);
                    let r = if data.is_dir() { std::fs::remove_dir_all(&data) } else { std::fs::remove_file(&data) };
                    if let Err(e) = r {
                        failed.push(json!({"name": rel.rsplit('/').next().unwrap_or(&rel), "reason": e.to_string()}));
                        continue;
                    }
                    let name = data.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                    if let Some(rest) = name.strip_prefix("$R") {
                        let _ = std::fs::remove_file(data.with_file_name(format!("$I{rest}")));
                    }
                    freed += size;
                }
                meta.deleted.shift_remove(&rel);
                done += 1;
                any = true;
            }
            if any {
                let _ = meta.save();
            }
        }
        self.invalidate();
        json!({"ok": failed.is_empty(), "purged": done, "freed": freed, "failed": failed})
    }

    /// `library_deleted`: «Eliminadas», newest first, each saying if Windows still has it (what
    /// left the bin outside Bakin is dropped first: [`Index::prune_deleted`]).
    pub fn deleted(&self) -> Value {
        self.prune_deleted();
        let s = self.snapshot();
        let mut out: Vec<Value> = Vec::new();
        let mut bins: HashMap<String, HashMap<String, PathBuf>> = HashMap::new();
        for col in &s.cols {
            let meta = Meta::load(&col.meta_path);
            for (rel, rec) in &meta.deleted {
                let original = rec
                    .get("path")
                    .and_then(Value::as_str)
                    .filter(|p| !p.is_empty())
                    .map(PathBuf::from)
                    .unwrap_or_else(|| PathBuf::from(path_str(&col.root.join(rel))));
                let drive = trash::drive(&original);
                let bin = bins.entry(drive.clone()).or_insert_with(|| {
                    if drive.is_empty() && self.opts.fake_bin.is_none() {
                        HashMap::new()
                    } else {
                        trash::recycle_bin_index(&trash::bin_root_of(&original, self.opts.fake_bin.as_deref()))
                    }
                });
                let name = rel.rsplit(['/', '\\']).next().unwrap_or(rel).to_string();
                let yt = rec.get("yt_id").filter(|v| meta::truthy(v)).cloned().unwrap_or(json!(""));
                out.push(json!({"id": ids::item_id(&col.id, rel), "col": col.id, "collection": col.name, "rel": rel,
                                "name": name, "kind": ids::kind_of(ids::suffix(&name)),
                                "size": rec.get("size").cloned().unwrap_or(Value::Null),
                                "deleted_at": rec.get("at").cloned().unwrap_or(Value::Null), "yt_id": yt,
                                "in_recycle_bin": bin.contains_key(&path_str(&original).to_lowercase())}));
            }
        }
        let at = |r: &Value| r["deleted_at"].as_str().unwrap_or("").to_string();
        out.sort_by_key(|r| std::cmp::Reverse(at(r)));
        json!({"items": out})
    }

    /// `library_restore`: back from the Recycle Bin to where it was.
    pub fn restore(&self, ids: &[String]) -> Value {
        let s = self.snapshot();
        let _g = self.write.lock().unwrap();
        let mut done = 0;
        let mut failed: Vec<Value> = Vec::new();
        for (col, rels) in self.split(&s, ids) {
            let mut meta = Meta::load(&col.meta_path);
            let mut back = 0;
            for rel in rels {
                let (Some(_), Some(target)) = (meta.deleted.get(&rel), resolve(&col, &rel)) else { continue };
                let bin = trash::bin_root_of(&target, self.opts.fake_bin.as_deref());
                if let Err(reason) = trash::restore(&target, &bin) {
                    failed.push(json!({"name": rel.rsplit('/').next().unwrap_or(&rel), "reason": reason}));
                    continue;
                }
                meta.deleted.shift_remove(&rel);
                back += 1;
            }
            if back > 0 {
                let _ = meta.save();
                done += back;
            }
        }
        self.invalidate();
        let mut msg = format!("{done} restaurado{}.", plural(done));
        if let Some(first) = failed.first() {
            msg += &format!(" {} no: {}.", failed.len(), first["reason"].as_str().unwrap_or(""));
        }
        json!({"ok": failed.is_empty(), "restored": done, "failed": failed, "message": msg})
    }

    /// `library_forget`: drop entries from «Eliminadas» (also what the engine queued again
    /// with «Volver a bajar»: the shell, the meta's writer, drops them).
    pub fn forget(&self, ids: &[String]) -> Value {
        let s = self.snapshot();
        let _g = self.write.lock().unwrap();
        let mut n = 0;
        for (col, rels) in self.split(&s, ids) {
            let mut meta = Meta::load(&col.meta_path);
            let gone: Vec<&String> = rels.iter().filter(|r| meta.deleted.contains_key(r.as_str())).collect();
            let k = gone.len();
            for r in gone {
                meta.deleted.shift_remove(r.as_str());
            }
            if k > 0 {
                let _ = meta.save();
                n += k;
            }
        }
        json!({"ok": true, "changed": n})
    }

    /// `library_add_folder`.
    /// `space`: where the user added it from («photos»: Imágenes, «music»: Música; QA C970). A
    /// folder already in the library, added again from Imágenes, now shows there whole.
    pub fn add_folder(&self, path: &str, space: Option<&str>) -> Value {
        let p = expand_user(path.trim());
        let p = if p.is_absolute() { paths::resolve(&p) } else { p };
        let root = library_root(&self.data_dir);
        let photos = space == Some("photos");
        let same = |q: &Path| path_str(q).to_lowercase() == path_str(&p).to_lowercase();
        let known = user_folders(&self.data_dir).into_iter().find(|q| same(q)).map(|q| ids::folder_id(&q)).or_else(|| {
            collections(&root, &self.data_dir).into_iter().find(|c| c.kind == ColKind::Media && same(&c.root)).map(|c| c.id)
        });
        if let (Some(id), Some(_)) = (&known, space) {
            if let Err(e) = mark_folder_space(&self.data_dir, &p, photos) {
                return json!({"ok": false, "error": e.to_string()});
            }
            self.invalidate();
            return json!({"ok": true, "id": id, "already": true});
        }
        if let Some(why) = check_new_folder(&p, &root, &self.data_dir) {
            return json!({"ok": false, "error": why});
        }
        let mut all = user_folders(&self.data_dir);
        all.push(p.clone());
        if let Err(e) = save_user_folders(&self.data_dir, &all) {
            return json!({"ok": false, "error": e.to_string()});
        }
        if space.is_some() {
            let _ = mark_folder_space(&self.data_dir, &p, photos);
        }
        self.invalidate();
        json!({"ok": true, "id": ids::folder_id(&p)})
    }

    /// `library_remove_folder`: stop showing a folder (its files are not touched).
    pub fn remove_folder(&self, collection: &str) -> Value {
        let (gone, keep): (Vec<PathBuf>, Vec<PathBuf>) = user_folders(&self.data_dir).into_iter().partition(|p| ids::folder_id(p) == collection);
        let _ = save_user_folders(&self.data_dir, &keep);
        forget_folder_space(&self.data_dir, &gone);
        self.invalidate();
        json!({"ok": true})
    }

    /// The engine's `library_*` methods this index answers, by name (the I10 bridge, the
    /// probe). `library_open`/`library_reveal` belong to the shell (they start programs).
    pub fn call(&self, method: &str, p: &Value) -> Option<Value> {
        let flag = |k: &str| p.get(k).is_some_and(meta::truthy);
        Some(match method {
            "library_overview" => self.overview(flag("refresh")),
            "library_items" => self.items(p.get("filters").unwrap_or(&Value::Null), int(p.get("offset"), 0), int(p.get("limit"), 48)),
            "library_set_favorite" => self.set_favorite(&strs(p.get("ids")), flag("value")),
            "library_tag" => self.tag(&strs(p.get("ids")), &strs(p.get("add")), &strs(p.get("remove"))),
            "library_delete" => self.delete(&strs(p.get("ids"))),
            "library_deleted" => self.deleted(),
            "library_restore" => self.restore(&strs(p.get("ids"))),
            "library_forget" => self.forget(&strs(p.get("ids"))),
            "library_purge" => self.purge(&strs(p.get("ids"))),
            "library_add_folder" => self.add_folder(p.get("path").and_then(Value::as_str).unwrap_or(""), p.get("space").and_then(Value::as_str).filter(|s| ["photos", "music"].contains(s))),
            "library_remove_folder" => self.remove_folder(p.get("collection").and_then(Value::as_str).unwrap_or("")),
            "library_roots" => json!(self.roots()),
            _ => return None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // QA C480–C481: a test copy's library root and `~` stay inside its BAKIN_HOME
    #[test]
    fn a_test_copy_never_defaults_to_the_users_folders() {
        let t = tempfile::tempdir().unwrap();
        let (data, h) = (t.path().join("data"), t.path().join("home"));
        std::fs::create_dir_all(&data).unwrap();
        // no out_dir: the copy's Descargas, not the user's Downloads
        let root = library_root_for(&data, Some(&h));
        assert_eq!(root, paths::resolve(&h.join("Descargas")));
        assert!(paths::is_inside(&root, &h));
        // without a test copy: the user's Downloads, never inside the temp folder
        assert!(!paths::is_inside(&library_root_for(&data, None), t.path()));
        // `~` is BAKIN_HOME in a test copy, in out_dir as in any path
        assert_eq!(expand_user_for("~", Some(&h)), h);
        assert_eq!(expand_user_for("~/Música", Some(&h)), h.join("Música"));
        assert_eq!(expand_user_for(r"~\Videos\x", Some(&h)), h.join(r"Videos\x"));
        assert_eq!(expand_user_for("C:/abs", Some(&h)), PathBuf::from("C:/abs"));
        std::fs::write(data.join("ui-settings.json"), json!({"out_dir": "~/Bajadas"}).to_string()).unwrap();
        assert_eq!(library_root_for(&data, Some(&h)), paths::resolve(&h.join("Bajadas")));
        // an explicit out_dir wins
        let other = t.path().join("otra");
        std::fs::write(data.join("ui-settings.json"), json!({"out_dir": other.display().to_string()}).to_string()).unwrap();
        assert_eq!(library_root_for(&data, Some(&h)), paths::resolve(&other));
    }

    #[test]
    fn clean_tags_and_resolve_like_python() {
        assert_eq!(clean_tag("  Cosplay   rosa "), "Cosplay rosa");
        assert_eq!(clean_tag(&"x".repeat(50)).len(), 40);
        let col = Collection { id: "md:x".into(), kind: ColKind::Media, name: "x".into(), root: PathBuf::from(r"C:\dl\x"), meta_path: PathBuf::new() };
        for bad in ["", "../a.jpg", "/etc/passwd", r"\a", "C:/Windows/win.ini", "a/../../b"] {
            assert!(resolve(&col, bad).is_none(), "{bad}");
        }
        assert_eq!(resolve(&col, "Populares/a.jpg"), Some(PathBuf::from(r"C:\dl\x\Populares\a.jpg")));
    }

    #[test]
    fn utc_time_like_strftime() {
        let s = utc_now_iso();
        assert_eq!(s.len(), 20);
        assert!(s.ends_with('Z') && s.as_bytes()[10] == b'T' && s.starts_with("20"));
    }

    #[test]
    fn data_uris_are_base64() {
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("a.jpg");
        std::fs::write(&p, b"Man").unwrap();
        assert_eq!(data_uri(&p), "data:image/jpeg;base64,TWFu");
        std::fs::write(&p, b"Ma").unwrap();
        assert_eq!(data_uri(&p), "data:image/jpeg;base64,TWE=");
    }
}
