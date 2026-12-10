//! Exportar / importar (`bakin/backup.py`, PLAN 0.18.1; PLAN-1.0 α7 P3): what the user built in
//! Bakin, in one zip, read and written the same way Python does (a zip from either opens in the
//! other: `tests/test_backup_parity.py` and the tests below).
//!
//! What the user wants from a backup (the general question first): to not lose what they built
//! (playlists, plays, favourites, tags, presets, follows, lyrics, shortcuts) when a disk dies or
//! they move to another PC, and to bring it back without fear. So:
//! * the zip holds an **allowlist** of small files of the data folder, never the vault, cookies,
//!   keys, tools, logs, thumbnails or caches; keys that could hold a secret are dropped;
//! * importing **merges and never deletes** (favourites and tags joined, plays added up once per
//!   copy, playlists kept unless the copy's is newer, the rest only where missing), and never
//!   turns on what acts on its own ([`NEVER_IMPORTED`], presets with cookies off);
//! * before importing, a **safety copy** (`backups/before-import-*.zip`) and an exact **undo
//!   journal** (`backups/undo-*`): «Deshacer» puts every file the import touched back as it was,
//!   and says first what changed since (C424);
//! * the preview names what would act on its own, says which version made the copy (an older or
//!   newer Bakin: what this one doesn't know is skipped, never an error), whether it was imported
//!   already, and which of its files couldn't be read (a partial copy imports the rest) (C421–C423).
//!
//! Layout of the zip:
//! ```text
//! manifest.json   {"bakin_version", "schema", "id", "created", "files",
//!                  "collections": {id: path}, "meta": {id: "meta/<x>.json"}}
//! ui-settings.json hotkeys.json mini.json (scrubbed)  media.json (cookies paths blanked)
//! library-folders.json  follows.json  queue.json  wallpapers.json
//! music/plays.json  music/plays-log.jsonl  music/skips.json  music/playlists.json
//! music/loudness.json  music/radios.json  music/lyrics/<sha1>.lrc  meta/<collection id, sanitized>.json
//! ```

use std::collections::{HashMap, HashSet};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use serde_json::{json, Map, Value};

use crate::index::{self, Collection};
use crate::mediadl::{self, py_str, truthy};
use crate::meta::Meta;
use crate::music::loudness;
use crate::music::store::Store;
use crate::pyjson;

pub const SCHEMA: i64 = 1;
pub const MANIFEST: &str = "manifest.json";
pub const MAX_ENTRIES: usize = 50_000;
/// Uncompressed bytes: a zip bomb stops here.
pub const MAX_TOTAL: u64 = 512 * 1024 * 1024;
pub const MAX_FILE: u64 = 256 * 1024 * 1024;

/// Plain files copied from the data folder (after the checks below).
pub const FIXED: [&str; 14] = [
    "ui-settings.json",
    "hotkeys.json",
    "mini.json",
    "media.json",
    "library-folders.json",
    "follows.json",
    "queue.json",
    "wallpapers.json",
    "music/plays.json",
    "music/plays-log.jsonl",
    "music/skips.json",
    "music/playlists.json",
    "music/loudness.json",
    "music/radios.json",
];

/// Settings a backup never turns on here: they open the home server, send things to a service,
/// or move where downloads go; the user turns them on by hand (security review 2026-11-07).
pub const NEVER_IMPORTED: [&str; 5] = ["lan_enabled", "lan_port", "out_dir", "musicbrainz", "lyrics_online"];

/// How many import ids `backups/imported.json` remembers.
const IMPORTED_KEEP: usize = 500;

/// A message for the user (Spanish, translated by the window).
#[derive(Debug, Clone, PartialEq)]
pub struct BackupError(pub String);

impl std::fmt::Display for BackupError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

fn err<T>(msg: &str) -> Result<T, BackupError> {
    Err(BackupError(msg.to_string()))
}

const NOT_BAKIN: &str = "Ese archivo no es una copia de Bakin.";

// ---------------------------------------------------------------- names

fn is_lyric(name: &str) -> bool {
    let Some(stem) = name.strip_prefix("music/lyrics/").and_then(|r| r.strip_suffix(".lrc")) else { return false };
    (1..=80).contains(&stem.len()) && stem.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

fn is_meta(name: &str) -> bool {
    let Some(stem) = name.strip_prefix("meta/").and_then(|r| r.strip_suffix(".json")) else { return false };
    let b = stem.as_bytes();
    !b.is_empty()
        && b.len() <= 120
        && (b[0].is_ascii_alphanumeric() || b[0] == b'_' || b[0] == b'-')
        && b.iter().all(|&c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'_' | b'-'))
}

/// Whether a zip entry name is one Bakin writes (and nothing that could escape a folder).
pub fn allowed(name: &str) -> bool {
    if name.is_empty() || name.starts_with(['/', '\\']) || name.contains(['\\', ':', '\0']) {
        return false;
    }
    if name.split('/').any(|p| p.is_empty() || p == "." || p == "..") {
        return false;
    }
    name == MANIFEST || FIXED.contains(&name) || is_lyric(name) || is_meta(name)
}

/// `_SECRETISH`: a key whose name says it might carry a secret.
fn secretish(key: &str) -> bool {
    let k = key.to_lowercase();
    ["pass", "secret", "token", "apikey", "api_key", "cookie", "session", "credential", "auth"].iter().any(|w| k.contains(w))
}

/// Every key that could hold a secret dropped, at any depth.
pub fn scrub(v: &Value) -> Value {
    match v {
        Value::Object(m) => Value::Object(m.iter().filter(|(k, _)| !secretish(k)).map(|(k, v)| (k.clone(), scrub(v))).collect()),
        Value::Array(a) => Value::Array(a.iter().map(scrub).collect()),
        other => other.clone(),
    }
}

/// `media.json` without paths to cookies files and without today's counters.
fn clean_media(data: &Map<String, Value>) -> Map<String, Value> {
    let mut out: Map<String, Value> = data.iter().filter(|(k, _)| k.as_str() != "downloads_today").map(|(k, v)| (k.clone(), v.clone())).collect();
    out.insert("cookies_imported_from".into(), json!(""));
    let presets: Vec<Value> = data
        .get("presets")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_object)
        .map(|p| {
            let mut p = p.clone();
            if p.contains_key("cookies_file") {
                p.insert("cookies_file".into(), json!(""));
            }
            Value::Object(p)
        })
        .collect();
    out.insert("presets".into(), Value::Array(presets));
    out
}

/// `json.dumps(ensure_ascii=False, indent=1)` as bytes (what goes inside the zip).
fn dumps(v: &Value) -> Vec<u8> {
    pyjson::to_string(v, Some(1)).into_bytes()
}

fn read_json(path: &Path) -> Option<Value> {
    std::fs::read(path).ok().and_then(|b| serde_json::from_slice(&b).ok())
}

fn read_obj(path: &Path) -> Map<String, Value> {
    read_json(path).and_then(|v| v.as_object().cloned()).unwrap_or_default()
}

fn meta_name(col_id: &str, taken: &mut HashSet<String>) -> String {
    let base: String = col_id.chars().map(|c| if c.is_ascii_alphanumeric() || c == '_' || c == '-' { c } else { '_' }).take(100).collect();
    let base = if base.is_empty() { "col".to_string() } else { base };
    let (mut name, mut n) = (base.clone(), 2);
    while taken.contains(&name.to_lowercase()) {
        name = format!("{base}-{n}");
        n += 1;
    }
    taken.insert(name.to_lowercase());
    format!("meta/{name}.json")
}

/// Where the zip goes: `dest` itself when it ends in .zip, else a dated name inside `dest`
/// that doesn't replace an earlier one.
pub fn target(dest: &Path) -> PathBuf {
    if dest.extension().is_some_and(|e| e.eq_ignore_ascii_case("zip")) {
        return dest.to_path_buf();
    }
    let name = format!("Bakin-respaldo-{}", chrono::Local::now().format("%Y-%m-%d"));
    let mut out = dest.join(format!("{name}.zip"));
    let mut n = 2;
    while out.exists() {
        out = dest.join(format!("{name} ({n}).zip"));
        n += 1;
    }
    out
}

fn random_hex(n: usize) -> String {
    let mut s = String::new();
    let mut buf = [0u8; 16];
    while s.len() < n {
        if getrandom::fill(&mut buf).is_err() {
            use std::hash::{BuildHasher, Hasher};
            let mut h = std::collections::hash_map::RandomState::new().build_hasher();
            h.write_u128(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0));
            buf[..8].copy_from_slice(&h.finish().to_le_bytes());
        }
        for b in buf {
            s.push_str(&format!("{b:02x}"));
        }
    }
    s.truncate(n);
    s
}

// ----------------------------------------------------------------- export

/// What [`export`] wrote.
#[derive(Debug, Clone, PartialEq)]
pub struct Exported {
    pub path: PathBuf,
    pub files: usize,
    pub size: u64,
}

impl Exported {
    pub fn to_json(&self) -> Value {
        json!({"path": self.path.to_string_lossy(), "files": self.files, "size": self.size})
    }
}

/// The zip's entries (name → bytes) and its manifest, from the data folder.
fn collect(data_dir: &Path, download_root: &Path, version: &str) -> (Vec<(String, Vec<u8>)>, Value) {
    // what was counted while nobody wrote the files goes into them first
    {
        let mut store = Store::open(data_dir);
        let _ = store.plays();
        let _ = store.skips();
    }
    let mut entries: Vec<(String, Vec<u8>)> = Vec::new();
    for name in FIXED {
        let p = data_dir.join(name);
        let Ok(raw) = std::fs::read(&p) else { continue };
        let raw = if name.ends_with(".json") {
            let Ok(data) = serde_json::from_slice::<Value>(&raw) else { continue };
            match (name, &data) {
                ("media.json", Value::Object(m)) => dumps(&Value::Object(clean_media(m))),
                ("library-folders.json", Value::Object(m)) => {
                    let folders: Vec<Value> = m.get("folders").and_then(Value::as_array).into_iter().flatten().filter(|f| f.is_string()).cloned().collect();
                    dumps(&json!({"folders": folders}))
                }
                ("ui-settings.json" | "hotkeys.json" | "mini.json" | "follows.json" | "queue.json" | "wallpapers.json", _) => dumps(&scrub(&data)),
                _ => raw,
            }
        } else {
            raw
        };
        entries.push((name.to_string(), raw));
    }
    if let Ok(rd) = std::fs::read_dir(data_dir.join("music").join("lyrics")) {
        let mut lyr: Vec<(String, PathBuf)> = rd.flatten().map(|e| (format!("music/lyrics/{}", e.file_name().to_string_lossy()), e.path())).collect();
        lyr.sort();
        for (name, p) in lyr {
            if p.is_file() && is_lyric(&name) {
                if let Ok(b) = std::fs::read(&p) {
                    entries.push((name, b));
                }
            }
        }
    }
    let (mut cols, mut metas, mut taken) = (Map::new(), Map::new(), HashSet::new());
    for col in index::collections(download_root, data_dir) {
        if !col.meta_path.is_file() {
            continue;
        }
        let meta = Meta::load(&col.meta_path);
        if meta.items.is_empty() && meta.deleted.is_empty() {
            continue;
        }
        let name = meta_name(&col.id, &mut taken);
        entries.push((name.clone(), dumps(&json!({"schema": 1, "items": meta.items, "deleted": meta.deleted}))));
        cols.insert(col.id.clone(), json!(col.root.to_string_lossy()));
        metas.insert(col.id.clone(), json!(name));
    }
    entries.sort_by(|a, b| a.0.cmp(&b.0));
    let manifest = json!({
        "bakin_version": version,
        "schema": SCHEMA,
        "id": random_hex(32),
        "created": chrono::Local::now().format("%Y-%m-%dT%H:%M:%S%z").to_string(),
        "files": entries.iter().map(|e| e.0.clone()).collect::<Vec<_>>(),
        "collections": cols,
        "meta": metas,
    });
    (entries, manifest)
}

/// Writes the backup zip into the folder `dest` (`Bakin-respaldo-YYYY-MM-DD.zip`) or to `dest`
/// itself if it ends in .zip. `version` is this Bakin's, for the manifest.
pub fn export(data_dir: &Path, dest: &Path, version: &str) -> Result<Exported, BackupError> {
    export_from(data_dir, &index::library_root(data_dir), dest, version)
}

/// [`export`] with the download folder given (tests).
pub fn export_from(data_dir: &Path, download_root: &Path, dest: &Path, version: &str) -> Result<Exported, BackupError> {
    let (entries, manifest) = collect(data_dir, download_root, version);
    let out = target(dest);
    let dir = out.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let fail = |e: &dyn std::fmt::Display| BackupError(format!("No se pudo guardar la copia ({e})."));
    std::fs::create_dir_all(dir).map_err(|e| fail(&e))?;
    let tmp = tempfile::Builder::new().prefix(".bakin-backup-").suffix(".tmp").tempfile_in(dir).map_err(|e| fail(&e))?;
    {
        let mut z = zip::ZipWriter::new(tmp.as_file());
        let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        z.start_file(MANIFEST, opts).map_err(|e| fail(&e))?;
        z.write_all(&dumps(&manifest)).map_err(|e| fail(&e))?;
        for (name, data) in &entries {
            z.start_file(name.as_str(), opts).map_err(|e| fail(&e))?;
            z.write_all(data).map_err(|e| fail(&e))?;
        }
        z.finish().map_err(|e| fail(&e))?;
    }
    tmp.persist(&out).map_err(|e| fail(&e.error))?;
    let size = std::fs::metadata(&out).map(|m| m.len()).unwrap_or(0);
    Ok(Exported { path: out, files: entries.len(), size })
}

// ----------------------------------------------------------------- reading

/// A checked backup zip, read into memory (it's small: no media, only lists and numbers).
pub struct Backup {
    pub files: HashMap<String, Vec<u8>>,
    pub manifest: Map<String, Value>,
}

impl Backup {
    pub fn open(zip_path: &Path) -> Result<Backup, BackupError> {
        let f = std::fs::File::open(zip_path).map_err(|_| BackupError(NOT_BAKIN.into()))?;
        let mut z = zip::ZipArchive::new(f).map_err(|_| BackupError(NOT_BAKIN.into()))?;
        let mut names = Vec::with_capacity(z.len());
        let (mut total, mut biggest) = (0u64, 0u64);
        for i in 0..z.len() {
            let e = z.by_index_raw(i).map_err(|_| BackupError("La copia está dañada; no se importó nada.".into()))?;
            total = total.saturating_add(e.size());
            biggest = biggest.max(e.size());
            names.push(e.name().map(|n| n.into_owned()).map_err(|_| BackupError("La copia trae archivos que Bakin no reconoce; no se importó nada.".into()))?);
        }
        if !names.iter().any(|n| n == MANIFEST) {
            return err(NOT_BAKIN);
        }
        let unique: HashSet<&String> = names.iter().collect();
        if names.len() > MAX_ENTRIES || unique.len() != names.len() || total > MAX_TOTAL || biggest > MAX_FILE {
            return err("La copia es demasiado grande o está dañada; no se importó nada.");
        }
        if names.iter().any(|n| !allowed(n)) {
            return err("La copia trae archivos que Bakin no reconoce; no se importó nada.");
        }
        let mut files = HashMap::new();
        let mut read = 0u64;
        for i in 0..z.len() {
            let mut e = z.by_index(i).map_err(|_| BackupError("La copia está dañada; no se importó nada.".into()))?;
            let name = e.name().map(|n| n.into_owned()).unwrap_or_default();
            let declared = e.size();
            let mut buf = Vec::with_capacity(declared.min(MAX_FILE) as usize);
            // never more than the header says, counted on the bytes really read (B5, QA C587): a
            // header that lies about its size is refused, and the real total keeps its cap
            (&mut e).take(declared.min(MAX_FILE) + 1).read_to_end(&mut buf).map_err(|_| BackupError("La copia está dañada; no se importó nada.".into()))?;
            read = read.saturating_add(buf.len() as u64);
            if buf.len() as u64 != declared || buf.len() as u64 > MAX_FILE || read > MAX_TOTAL {
                return err("La copia es demasiado grande o está dañada; no se importó nada.");
            }
            files.insert(name, buf);
        }
        let manifest = files.get(MANIFEST).and_then(|b| serde_json::from_slice::<Value>(b).ok()).and_then(|v| v.as_object().cloned());
        let Some(manifest) = manifest else { return err(NOT_BAKIN) };
        match manifest.get("schema").and_then(Value::as_f64) {
            Some(s) if s == SCHEMA as f64 => {}
            // a newer Bakin's layout: say so instead of «not a backup»
            Some(s) if s > SCHEMA as f64 => return err("Esta copia es de una versión más nueva de Bakin, con otro formato: actualiza Bakin para importarla."),
            _ => return err(NOT_BAKIN),
        }
        Ok(Backup { files, manifest })
    }

    pub fn json(&self, name: &str) -> Option<Value> {
        self.files.get(name).and_then(|b| serde_json::from_slice(b).ok())
    }

    pub fn dict(&self, name: &str) -> Map<String, Value> {
        self.json(name).and_then(|v| v.as_object().cloned()).unwrap_or_default()
    }

    /// (collection id, its path there, its meta) for each collection in the backup.
    pub fn metas(&self) -> Vec<(String, String, Map<String, Value>)> {
        let cols = self.manifest.get("collections").and_then(Value::as_object).cloned().unwrap_or_default();
        let mut out = Vec::new();
        for (cid, name) in self.manifest.get("meta").and_then(Value::as_object).into_iter().flatten() {
            let name = py_str(name);
            let data = if allowed(&name) { self.dict(&name) } else { Map::new() };
            if !data.is_empty() {
                out.push((cid.clone(), cols.get(cid).filter(|v| truthy(v)).map(py_str).unwrap_or_default(), data));
            }
        }
        out
    }

    pub fn plays(&self) -> Map<String, Value> {
        self.dict("music/plays.json").into_iter().filter(|(_, v)| v.is_object()).collect()
    }

    pub fn playlists(&self) -> Vec<Map<String, Value>> {
        self.dict("music/playlists.json")
            .get("playlists")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_object)
            .filter(|p| p.get("id").is_some_and(truthy) && p.get("name").is_some_and(truthy))
            .cloned()
            .collect()
    }

    pub fn presets(&self) -> Vec<Map<String, Value>> {
        self.dict("media.json").get("presets").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_object).filter(|p| p.get("id").is_some_and(truthy)).cloned().collect()
    }

    pub fn follows(&self) -> Vec<Map<String, Value>> {
        self.dict("follows.json").get("follows").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_object).filter(|f| f.get("url").is_some_and(truthy)).cloned().collect()
    }

    pub fn folders(&self) -> Vec<String> {
        self.dict("library-folders.json").get("folders").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).map(str::to_string).collect()
    }

    pub fn lyrics(&self) -> Vec<String> {
        let mut v: Vec<String> = self.files.keys().filter(|n| is_lyric(n)).cloned().collect();
        v.sort();
        v
    }

    pub fn id(&self) -> String {
        self.manifest.get("id").filter(|v| truthy(v)).map(py_str).unwrap_or_default()
    }

    pub fn version(&self) -> String {
        self.manifest.get("bakin_version").filter(|v| truthy(v)).map(py_str).unwrap_or_default()
    }

    /// Files the manifest names that the zip doesn't carry or that aren't valid JSON (a copy cut
    /// short or damaged: the rest still imports).
    pub fn unreadable(&self) -> Vec<String> {
        let mut out = Vec::new();
        for f in self.manifest.get("files").and_then(Value::as_array).into_iter().flatten().map(py_str) {
            match self.files.get(&f) {
                None => out.push(f),
                Some(b) if f.ends_with(".json") && serde_json::from_slice::<Value>(b).is_err() => out.push(f),
                _ => {}
            }
        }
        out
    }
}

fn n_of(v: Option<&Value>) -> i64 {
    match v {
        Some(Value::Number(n)) => n.as_i64().or_else(|| n.as_f64().map(|f| f as i64)).unwrap_or(0),
        Some(Value::String(s)) => s.trim().parse().unwrap_or(0),
        Some(Value::Bool(b)) => *b as i64,
        _ => 0,
    }
}

fn f_of(v: Option<&Value>) -> f64 {
    match v {
        Some(Value::Number(n)) => n.as_f64().unwrap_or(0.0),
        Some(Value::String(s)) => s.trim().parse().unwrap_or(0.0),
        Some(Value::Bool(b)) => *b as i64 as f64,
        _ => 0.0,
    }
}

fn thousands(n: i64) -> String {
    let s = n.abs().to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push('.');
        }
        out.push(c);
    }
    if n < 0 {
        format!("-{out}")
    } else {
        out
    }
}

fn plural(n: i64, one: &str, many: &str) -> String {
    format!("{} {}", thousands(n), if n == 1 { one } else { many })
}

/// Whether `a` is a newer version than `b` (`1.2.10` > `1.2.9`; anything unreadable: no).
fn newer(a: &str, b: &str) -> Option<std::cmp::Ordering> {
    let parse = |v: &str| -> Option<Vec<u64>> { v.trim().trim_start_matches('v').split(['-', '+']).next()?.split('.').map(|x| x.parse().ok()).collect() };
    Some(parse(a)?.cmp(&parse(b)?))
}

fn imported_file(data_dir: &Path) -> PathBuf {
    data_dir.join("backups").join("imported.json")
}

fn imported_ids(data_dir: &Path) -> Vec<String> {
    read_obj(&imported_file(data_dir)).get("ids").and_then(Value::as_array).into_iter().flatten().map(py_str).collect()
}

/// What a backup holds, without changing anything: `{"manifest", "counts", "lines", "review",
/// "warnings", "already_imported", "unreadable"}` (`lines` and `warnings` are Spanish, ready for
/// the preview). `this_version` is this Bakin's.
pub fn inspect(zip_path: &Path, data_dir: &Path, this_version: &str) -> Result<Value, BackupError> {
    let b = Backup::open(zip_path)?;
    let plays = b.plays();
    let (mut favs, mut tagged) = (0i64, 0i64);
    let mut tags: HashSet<String> = HashSet::new();
    let metas = b.metas();
    for (_, _, meta) in &metas {
        for rec in meta.get("items").and_then(Value::as_object).into_iter().flatten().map(|(_, v)| v) {
            let Some(rec) = rec.as_object() else { continue };
            favs += rec.get("fav").is_some_and(truthy) as i64;
            let t: Vec<String> = rec.get("tags").and_then(Value::as_array).into_iter().flatten().map(py_str).collect();
            tagged += (!t.is_empty()) as i64;
            tags.extend(t.iter().map(|x| x.to_lowercase()));
        }
    }
    let folders = b.folders();
    let counts = json!({
        "playlists": b.playlists().len(),
        "plays": plays.values().map(|v| n_of(v.get("n"))).sum::<i64>(),
        "songs_played": plays.values().filter(|v| n_of(v.get("n")) > 0).count(),
        "favourites": favs, "tags": tags.len(), "tagged": tagged,
        "presets": b.presets().len(), "follows": b.follows().len(), "lyrics": b.lyrics().len(),
        "collections": metas.len(), "folders": folders.len(),
        "settings": !b.dict("ui-settings.json").is_empty(),
    });
    let c = |k: &str| counts[k].as_i64().unwrap_or(0);
    let lines = vec![
        plural(c("playlists"), "playlist", "playlists"),
        format!("{} de {}", plural(c("plays"), "reproducción", "reproducciones"), plural(c("songs_played"), "tema", "temas")),
        plural(c("favourites"), "favorito", "favoritos"),
        plural(c("tags"), "etiqueta", "etiquetas"),
        plural(c("presets"), "preset", "presets"),
        plural(c("follows"), "seguimiento", "seguimientos"),
        plural(c("lyrics"), "letra", "letras"),
    ];
    // what it would add that does something on its own, by name: folders shown in the library
    // (and to paired phones), follows that download, presets and where they save
    let follows: Vec<String> = b.follows().iter().map(|f| py_str(f.get("label").filter(|v| truthy(v)).or(f.get("url")).unwrap_or(&Value::Null))).collect();
    let presets: Vec<String> = b
        .presets()
        .iter()
        .map(|p| {
            let name = p.get("name").filter(|v| truthy(v)).or(p.get("id")).map(py_str).unwrap_or_default();
            let folder = p.get("folder").filter(|v| truthy(v)).map(py_str).unwrap_or_else(|| "Música".into());
            format!("{name} → {folder}")
        })
        .collect();
    let version = b.version();
    let id = b.id();
    let already = !id.is_empty() && imported_ids(data_dir).contains(&id);
    let unreadable = b.unreadable();
    let mut warnings = Vec::new();
    match newer(&version, this_version) {
        Some(std::cmp::Ordering::Greater) => warnings.push(format!("La hizo una versión más nueva de Bakin ({version}): lo que esta versión no conoce se deja de lado.")),
        Some(std::cmp::Ordering::Less) => warnings.push(format!("La hizo Bakin {version}, una versión anterior: se importa igual.")),
        _ if version.is_empty() => warnings.push("No dice qué versión de Bakin la hizo: se importa lo que se reconoce.".into()),
        _ => {}
    }
    if already {
        warnings.push("Ya importaste esta copia: se puede volver a importar, pero las reproducciones no se suman otra vez.".into());
    }
    if !unreadable.is_empty() {
        warnings.push(format!("{} de la copia no se pudieron leer (la copia está incompleta o dañada): se importa el resto.", plural(unreadable.len() as i64, "archivo", "archivos")));
    }
    let m = &b.manifest;
    Ok(json!({
        "review": {"folders": folders, "follows": follows, "presets": presets},
        "manifest": {
            "bakin_version": version,
            "schema": m.get("schema").cloned().unwrap_or(Value::Null),
            "id": id,
            "created": m.get("created").filter(|v| truthy(v)).map(py_str).unwrap_or_default(),
            "files": m.get("files").and_then(Value::as_array).into_iter().flatten().map(py_str).collect::<Vec<_>>(),
            "collections": m.get("collections").and_then(Value::as_object).into_iter().flatten().map(|(k, v)| (k.clone(), json!(py_str(v)))).collect::<Map<_, _>>(),
        },
        "counts": counts,
        "lines": lines,
        "warnings": warnings,
        "already_imported": already,
        "unreadable": unreadable,
    }))
}

// ----------------------------------------------------------------- the undo journal

const JOURNAL: &str = "journal.json";
const LAST_IMPORT: &str = "last-import.json";

/// Every file an import writes, as it was before (its bytes, or that it didn't exist), so
/// «Deshacer» can put them all back exactly.
struct Journal {
    dir: PathBuf,
    entries: Vec<Value>,
    seen: HashSet<PathBuf>,
}

impl Journal {
    fn new(data_dir: &Path, stamp: &str) -> std::io::Result<Journal> {
        let dir = data_dir.join("backups").join(format!("undo-{stamp}"));
        std::fs::create_dir_all(&dir)?;
        Ok(Journal { dir, entries: Vec::new(), seen: HashSet::new() })
    }

    /// Before writing `path` the first time.
    fn touch(&mut self, path: &Path) -> std::io::Result<()> {
        if !self.seen.insert(path.to_path_buf()) {
            return Ok(());
        }
        let saved = match std::fs::read(path) {
            Ok(bytes) => {
                let name = format!("{:04}.bin", self.entries.len());
                std::fs::write(self.dir.join(&name), bytes)?;
                json!(name)
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Value::Null,
            Err(e) => return Err(e),
        };
        self.entries.push(json!({"path": path.to_string_lossy(), "saved": saved}));
        Ok(())
    }

    /// After the import: what each file looks like now (to tell later what changed since).
    fn close(mut self, extra: Value) -> std::io::Result<PathBuf> {
        for e in self.entries.iter_mut() {
            let p = PathBuf::from(e["path"].as_str().unwrap_or(""));
            e["after"] = stamp_of(&p);
        }
        let mut doc = json!({"entries": self.entries});
        if let (Some(d), Some(x)) = (doc.as_object_mut(), extra.as_object()) {
            for (k, v) in x {
                d.insert(k.clone(), v.clone());
            }
        }
        crate::write_json_atomic(&self.dir.join(JOURNAL), &doc, Some(1))?;
        Ok(self.dir)
    }
}

/// (size, mtime in ms) of a file, or null when it doesn't exist.
fn stamp_of(p: &Path) -> Value {
    match std::fs::metadata(p) {
        Ok(m) => json!([m.len(), m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_millis() as u64).unwrap_or(0)]),
        Err(_) => Value::Null,
    }
}

/// A path the journal may write back: inside the data folder, or a collection's own meta file.
fn restorable(p: &Path, data_dir: &Path) -> bool {
    crate::paths::is_inside(p, data_dir) || p.file_name().is_some_and(|n| n == crate::ids::META_FILE)
}

/// The last import that can be undone: `{"journal", "at", "zip", "safety", "id"}`.
pub fn last_import(data_dir: &Path) -> Option<Value> {
    let v = read_json(&data_dir.join("backups").join(LAST_IMPORT))?;
    let dir = PathBuf::from(v.get("journal")?.as_str()?);
    (crate::paths::is_inside(&dir, &data_dir.join("backups")) && dir.join(JOURNAL).is_file()).then_some(v)
}

/// What changed since the last import, file by file (their names): undoing puts those back too,
/// so the window asks first.
pub fn undo_check(data_dir: &Path) -> Result<Vec<String>, BackupError> {
    let last = last_import(data_dir).ok_or_else(|| BackupError("No hay una importación para deshacer.".into()))?;
    let j = read_obj(&PathBuf::from(last["journal"].as_str().unwrap_or("")).join(JOURNAL));
    let mut changed = Vec::new();
    for e in j.get("entries").and_then(Value::as_array).into_iter().flatten() {
        let p = PathBuf::from(e["path"].as_str().unwrap_or(""));
        if stamp_of(&p) != e["after"] {
            changed.push(p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default());
        }
    }
    Ok(changed)
}

/// «Deshacer la importación»: every file the last import wrote goes back to how it was (files
/// it created go away). Returns how many files were put back.
pub fn undo(data_dir: &Path) -> Result<Value, BackupError> {
    let last = last_import(data_dir).ok_or_else(|| BackupError("No hay una importación para deshacer.".into()))?;
    let dir = PathBuf::from(last["journal"].as_str().unwrap_or(""));
    let j = read_obj(&dir.join(JOURNAL));
    let mut restored = 0;
    let mut failed = Vec::new();
    for e in j.get("entries").and_then(Value::as_array).into_iter().flatten() {
        let p = PathBuf::from(e["path"].as_str().unwrap_or(""));
        if p.as_os_str().is_empty() || !restorable(&p, data_dir) {
            continue;
        }
        let r = match e["saved"].as_str() {
            Some(name) if !name.contains(['/', '\\']) => std::fs::read(dir.join(name)).and_then(|b| crate::write_bytes_atomic(&p, &b)),
            Some(_) => continue,
            None => match std::fs::remove_file(&p) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
                _ => Ok(()),
            },
        };
        match r {
            Ok(()) => restored += 1,
            Err(_) => failed.push(p.to_string_lossy().into_owned()),
        }
    }
    if !failed.is_empty() {
        return Err(BackupError(format!("No se pudo deshacer del todo: {} quedaron como estaban después de importar.", failed.join(", "))));
    }
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_file(data_dir.join("backups").join(LAST_IMPORT));
    Ok(json!({"ok": true, "restored": restored}))
}

// ----------------------------------------------------------------- import

/// Writes, each one put in the journal first.
struct Out<'a> {
    journal: &'a mut Journal,
}

impl Out<'_> {
    fn json(&mut self, path: &Path, v: &Value, indent: Option<usize>) -> Result<(), BackupError> {
        self.journal.touch(path).map_err(io)?;
        crate::write_json_atomic(path, v, indent).map_err(io)
    }
    fn bytes(&mut self, path: &Path, b: &[u8]) -> Result<(), BackupError> {
        self.journal.touch(path).map_err(io)?;
        crate::write_bytes_atomic(path, b).map_err(io)
    }
}

fn io(e: std::io::Error) -> BackupError {
    BackupError(format!("No se pudo escribir ({e}); lo que faltaba quedó sin importar y «Deshacer» lo vuelve atrás."))
}

fn merge_settings(b: &Backup, data_dir: &Path, w: &mut Out, out: &mut Map<String, Value>) -> Result<(), BackupError> {
    // the shortcuts and the mini's layout ride along (pulido P2 #21); like the rest, what this
    // Bakin already set stays: only what it never chose comes from the copy
    for name in ["ui-settings.json", "hotkeys.json", "mini.json"] {
        let new = match scrub(&Value::Object(b.dict(name))) {
            Value::Object(m) => m,
            _ => continue,
        };
        if new.is_empty() {
            continue;
        }
        let path = data_dir.join(name);
        let cur = read_obj(&path);
        let add: Map<String, Value> = new.into_iter().filter(|(k, _)| !cur.contains_key(k) && !(name == "ui-settings.json" && NEVER_IMPORTED.contains(&k.as_str()))).collect();
        if !add.is_empty() {
            let n = add.len();
            let mut all = cur;
            all.extend(add);
            w.json(&path, &Value::Object(all), Some(1))?;
            bump(out, "settings", n as i64);
        }
    }

    let media = b.dict("media.json");
    if !media.is_empty() {
        let mut ms = mediadl::load_settings(data_dir);
        let mut presets: Vec<Value> = ms.get("presets").and_then(Value::as_array).cloned().unwrap_or_default();
        let mut have: Vec<String> = presets.iter().filter_map(|p| p.get("id").map(py_str)).collect();
        let mut changed = false;
        for p in media.get("presets").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_object) {
            if !p.get("id").is_some_and(truthy) {
                continue;
            }
            let mut p = mediadl::clean_preset(p);
            let id = py_str(&p["id"]);
            if have.contains(&id) {
                continue;
            }
            p.insert("cookies_file".into(), json!(""));
            // a preset from elsewhere never reads this PC's browser or vault on its own: cookies
            // are turned on by hand, preset by preset
            p.insert("cookies_mode".into(), json!("off"));
            if matches!(p.get("cookies_source").and_then(Value::as_str), Some("file" | "vault")) {
                p.insert("cookies_source".into(), json!("browser"));
            }
            let folder = PathBuf::from(py_str(&p["folder"]));
            if folder.is_absolute() && !folder.is_dir() {
                p.insert("folder".into(), json!("Música")); // a folder of the other PC
            }
            presets.push(Value::Object(p));
            have.push(id);
            bump(out, "presets", 1);
            changed = true;
        }
        let mut prefs = ms.get("site_prefs").and_then(Value::as_object).cloned().unwrap_or_default();
        for (site, pid) in media.get("site_prefs").and_then(Value::as_object).into_iter().flatten() {
            if !prefs.contains_key(site) && have.contains(&py_str(pid)) {
                prefs.insert(site.clone(), json!(py_str(pid)));
                changed = true;
            }
        }
        if changed {
            ms.insert("presets".into(), Value::Array(presets));
            ms.insert("site_prefs".into(), Value::Object(prefs));
            let path = mediadl::settings_path(data_dir);
            w.journal.touch(&path).map_err(io)?;
            mediadl::save_settings(data_dir, &ms).map_err(io)?;
        }
    }

    let follows = b.follows();
    if !follows.is_empty() {
        let path = data_dir.join("follows.json");
        let data = read_obj(&path);
        let mut mine: Vec<Value> = data.get("follows").and_then(Value::as_array).into_iter().flatten().filter(|f| f.get("url").is_some_and(truthy)).cloned().collect();
        let key = |u: &Value| py_str(u).trim_end_matches('/').to_lowercase();
        let mut urls: HashSet<String> = mine.iter().map(|f| key(&f["url"])).collect();
        let mut ids: HashSet<String> = mine.iter().filter_map(|f| f.get("id").map(py_str)).collect();
        let mut added = 0;
        for f in follows {
            let k = key(&f["url"]);
            if urls.contains(&k) {
                continue;
            }
            let mut f = match scrub(&Value::Object(f)) {
                Value::Object(m) => m,
                _ => continue,
            };
            let id = f.get("id").filter(|v| truthy(v)).map(py_str);
            if id.as_ref().is_none_or(|i| ids.contains(i)) {
                f.insert("id".into(), json!(random_hex(10)));
            }
            ids.insert(py_str(&f["id"]));
            urls.insert(k);
            mine.push(Value::Object(f));
            added += 1;
        }
        if added > 0 {
            let mut all = data;
            all.insert("follows".into(), Value::Array(mine));
            w.json(&path, &Value::Object(all), Some(1))?;
            bump(out, "follows", added);
        }
    }

    let wp = data_dir.join("wallpapers.json");
    if b.files.contains_key("wallpapers.json") && !wp.exists() {
        w.json(&wp, &scrub(&b.json("wallpapers.json").unwrap_or(json!({}))), Some(1))?;
    }
    Ok(())
}

/// Folders added to the library there that exist here too (so their favourites come along).
fn merge_folders(b: &Backup, data_dir: &Path, root: &Path, w: &mut Out, out: &mut Map<String, Value>) -> Result<(), BackupError> {
    let mut have: HashSet<String> = index::user_folders(data_dir).iter().map(|p| p.to_string_lossy().to_lowercase()).collect();
    for f in b.folders() {
        let p = PathBuf::from(&f);
        if have.contains(&p.to_string_lossy().to_lowercase()) {
            continue;
        }
        if index::check_new_folder(&p, root, data_dir).is_none() {
            let mut all = index::user_folders(data_dir);
            all.push(p.clone());
            w.journal.touch(&data_dir.join("library-folders.json")).map_err(io)?;
            index::save_user_folders(data_dir, &all).map_err(io)?;
            have.insert(p.to_string_lossy().to_lowercase());
            bump(out, "folders", 1);
        }
    }
    Ok(())
}

fn norm(p: &str) -> String {
    p.to_lowercase().trim_end_matches(['\\', '/']).to_string()
}

fn merge_meta(b: &Backup, cols: &[Collection], w: &mut Out, out: &mut Map<String, Value>) -> Result<(), BackupError> {
    for (cid, path, data) in b.metas() {
        let col = cols.iter().find(|c| c.id == cid).or_else(|| cols.iter().find(|c| norm(&c.root.to_string_lossy()) == norm(&path)));
        let Some(col) = col else {
            if let Some(Value::Array(a)) = out.get_mut("collections_skipped") {
                a.push(json!(if path.is_empty() { cid } else { path }));
            }
            continue;
        };
        let mut meta = Meta::load(&col.meta_path);
        let mut changed = false;
        for (rel, rec) in data.get("items").and_then(Value::as_object).into_iter().flatten() {
            let Some(rec) = rec.as_object() else { continue };
            if index::resolve(col, rel).is_none() {
                continue;
            }
            let mut cur = meta.get(rel);
            let before = Value::Object(cur.clone());
            if rec.get("fav").is_some_and(truthy) && !cur.get("fav").is_some_and(truthy) {
                cur.insert("fav".into(), json!(true));
                bump(out, "favourites", 1);
            }
            let mut tags: Vec<Value> = cur.get("tags").and_then(Value::as_array).cloned().unwrap_or_default();
            let mut seen: HashSet<String> = tags.iter().map(|t| py_str(t).to_lowercase()).collect();
            for t in rec.get("tags").and_then(Value::as_array).into_iter().flatten() {
                let t = index::clean_tag(&py_str(t));
                if !t.is_empty() && !seen.contains(&t.to_lowercase()) && tags.len() < index::MAX_TAGS {
                    seen.insert(t.to_lowercase());
                    tags.push(json!(t));
                    bump(out, "tags", 1);
                }
            }
            if !tags.is_empty() {
                cur.insert("tags".into(), Value::Array(tags));
            }
            for (k, v) in rec {
                // anything else a newer Bakin keeps per item
                if k != "fav" && k != "tags" && !cur.contains_key(k) && truthy(v) {
                    cur.insert(k.clone(), v.clone());
                }
            }
            if Value::Object(cur.clone()) != before {
                meta.items.insert(rel.clone(), Value::Object(cur));
                changed = true;
            }
        }
        if changed {
            w.json(&meta.path.clone(), &meta.to_value(), Some(1))?;
        }
    }
    Ok(())
}

fn add_counts(mine: &mut Map<String, Value>, new: &Map<String, Value>) -> i64 {
    let mut added = 0;
    for (id, rec) in new {
        let n = n_of(rec.get("n"));
        if n <= 0 {
            continue;
        }
        let cur = mine.entry(id.clone()).or_insert_with(|| json!({"n": 0, "last": 0}));
        let total = n_of(cur.get("n")) + n;
        let last = f_of(cur.get("last")).max(f_of(rec.get("last")));
        if let Some(c) = cur.as_object_mut() {
            c.insert("n".into(), json!(total));
            c.insert("last".into(), json!(last));
        }
        added += n;
    }
    added
}

fn round1(x: f64) -> f64 {
    (x * 10.0).round() / 10.0
}

fn merge_music(b: &Backup, data_dir: &Path, w: &mut Out, out: &mut Map<String, Value>, count_plays: bool) -> Result<(), BackupError> {
    let mdir = data_dir.join("music");
    let mut store = Store::open(data_dir);
    if count_plays {
        let new = b.plays();
        if !new.is_empty() {
            let mut data = store.plays().clone();
            let n = add_counts(&mut data, &new);
            w.json(&mdir.join("plays.json"), &Value::Object(data), None)?;
            bump(out, "plays", n);
        }
        let skips: Map<String, Value> = b.dict("music/skips.json").into_iter().filter(|(_, v)| v.is_object()).collect();
        if !skips.is_empty() {
            let mut data = store.skips();
            let n = add_counts(&mut data, &skips);
            w.json(&mdir.join("skips.json"), &Value::Object(data), None)?;
            bump(out, "skips", n);
        }
    }

    if let Some(raw) = b.files.get("music/plays-log.jsonl").filter(|r| !r.is_empty()) {
        let have: HashSet<(String, i64)> = store.play_log(f64::MIN).into_iter().map(|(i, at)| (i, (round1(at) * 10.0).round() as i64)).collect();
        let mut add: Vec<(String, f64)> = Vec::new();
        for line in String::from_utf8_lossy(raw).lines() {
            let Ok(rec) = serde_json::from_str::<Value>(line) else { continue };
            let (Some(id), Some(at)) = (rec.get("id"), rec.get("at").and_then(Value::as_f64)) else { continue };
            let key = (py_str(id), (round1(at) * 10.0).round() as i64);
            // only against what's here: two plays in the same instant there both count
            if !have.contains(&key) {
                add.push((key.0, round1(at)));
            }
        }
        if !add.is_empty() {
            add.sort_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal));
            let path = mdir.join("plays-log.jsonl");
            let mut cur = std::fs::read(&path).unwrap_or_default();
            if !cur.is_empty() && !cur.ends_with(b"\n") {
                cur.push(b'\n');
            }
            for (i, at) in &add {
                cur.extend(crate::music::json_ascii(&json!({"id": i, "at": at})).as_bytes());
                cur.push(b'\n');
            }
            w.bytes(&path, &cur)?;
            bump(out, "plays_log", add.len() as i64);
        }
    }

    let lists = b.playlists();
    if !lists.is_empty() {
        let path = mdir.join("playlists.json");
        let mut mine: Vec<Map<String, Value>> = read_obj(&path)
            .get("playlists")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_object)
            .filter(|p| p.get("id").is_some_and(truthy) && p.get("name").is_some_and(truthy))
            .cloned()
            .collect();
        let stamp = |p: &Map<String, Value>| f_of(p.get("updated")).max(f_of(p.get("modified"))).max(f_of(p.get("created")));
        let mut changed = false;
        for p in lists {
            let id = py_str(&p["id"]);
            match mine.iter().position(|m| m.get("id").map(py_str).as_deref() == Some(id.as_str())) {
                None => {
                    mine.push(p);
                    bump(out, "playlists_added", 1);
                    changed = true;
                }
                Some(i) if stamp(&p) > stamp(&mine[i]) => {
                    mine[i] = p;
                    bump(out, "playlists_updated", 1);
                    changed = true;
                }
                _ => {}
            }
        }
        if changed {
            w.json(&path, &json!({"playlists": mine}), None)?;
        }
    }

    let loud: Map<String, Value> = b.dict("music/loudness.json").into_iter().filter(|(_, v)| v.is_object()).collect();
    if !loud.is_empty() {
        let mut data = loudness::load(data_dir);
        let new: Vec<(String, Value)> = loud.into_iter().filter(|(k, _)| !data.contains_key(k)).collect();
        if !new.is_empty() {
            let n = new.len();
            data.extend(new);
            w.json(&mdir.join("loudness.json"), &Value::Object(data), None)?;
            bump(out, "loudness", n as i64);
        }
    }

    for name in b.lyrics() {
        let dest = data_dir.join(&name);
        if !dest.exists() {
            w.bytes(&dest, &b.files[&name])?;
            bump(out, "lyrics", 1);
        }
    }
    Ok(())
}

fn bump(out: &mut Map<String, Value>, k: &str, n: i64) {
    let cur = out.get(k).and_then(Value::as_i64).unwrap_or(0);
    out.insert(k.into(), json!(cur + n));
}

/// Merges a backup into this Bakin (never deletes anything). A safety copy of the current state
/// goes to `backups/before-import-<time>.zip` and the undo journal to `backups/undo-<time>/`
/// first. Returns what changed.
pub fn import(zip_path: &Path, data_dir: &Path, version: &str) -> Result<Value, BackupError> {
    import_from(zip_path, data_dir, &index::library_root(data_dir), version)
}

/// [`import`] with the download folder given (tests).
pub fn import_from(zip_path: &Path, data_dir: &Path, root: &Path, version: &str) -> Result<Value, BackupError> {
    let b = Backup::open(zip_path)?;
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S").to_string();
    let backups = data_dir.join("backups");
    let safety = export_from(data_dir, root, &unique(&backups, &format!("before-import-{stamp}"), ".zip"), version)?;
    let dir_stamp = unique(&backups, &format!("undo-{stamp}"), "").file_name().map(|n| n.to_string_lossy().trim_start_matches("undo-").to_string()).unwrap_or(stamp);
    let mut journal = Journal::new(data_dir, &dir_stamp).map_err(io)?;
    let mut out = match json!({
        "safety": safety.path.to_string_lossy(), "already_imported": false, "favourites": 0, "tags": 0,
        "plays": 0, "plays_log": 0, "skips": 0, "playlists_added": 0, "playlists_updated": 0,
        "presets": 0, "follows": 0, "lyrics": 0, "settings": 0, "loudness": 0, "folders": 0,
        "collections_skipped": [],
    }) {
        Value::Object(m) => m,
        _ => unreachable!(),
    };
    // the same copy imported twice must not count its plays twice (the rest is idempotent anyway)
    let seen = imported_ids(data_dir);
    let bid = b.id();
    let already = !bid.is_empty() && seen.contains(&bid);
    out.insert("already_imported".into(), json!(already));
    let result = (|| -> Result<(), BackupError> {
        let mut w = Out { journal: &mut journal };
        merge_settings(&b, data_dir, &mut w, &mut out)?;
        merge_folders(&b, data_dir, root, &mut w, &mut out)?;
        let cols = index::collections(root, data_dir);
        merge_meta(&b, &cols, &mut w, &mut out)?;
        merge_music(&b, data_dir, &mut w, &mut out, !already)?;
        if !bid.is_empty() && !already {
            let mut ids = seen.clone();
            ids.push(bid.clone());
            let keep = ids.len().saturating_sub(IMPORTED_KEEP);
            w.json(&imported_file(data_dir), &json!({"ids": ids[keep..].to_vec()}), Some(1))?;
        }
        Ok(())
    })();
    // even a half-done import can be undone
    let jdir = journal.close(json!({"zip": zip_path.to_string_lossy(), "id": bid})).map_err(io)?;
    let last = json!({"journal": jdir.to_string_lossy(), "at": chrono::Local::now().format("%Y-%m-%dT%H:%M:%S%z").to_string(),
                      "zip": zip_path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
                      "safety": safety.path.to_string_lossy()});
    let _ = crate::write_json_atomic(&backups.join(LAST_IMPORT), &last, Some(1));
    result?;
    out.insert("undo".into(), json!(true));
    Ok(Value::Object(out))
}

/// `<dir>/<base><ext>`, or `<base>-2<ext>`… when it's taken.
fn unique(dir: &Path, base: &str, ext: &str) -> PathBuf {
    let mut p = dir.join(format!("{base}{ext}"));
    let mut n = 2;
    while p.exists() {
        p = dir.join(format!("{base}-{n}{ext}"));
        n += 1;
    }
    p
}

#[cfg(test)]
mod tests;
