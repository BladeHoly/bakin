//! Playlists espejo (`bakin/mirror.py`, PLAN 0.20.1, PLAN-1.0 U1d): keep a folder (a car stick,
//! a phone, another player) equal to a playlist.
//!
//! The folder gets one copy (or hard link) of each song, named after the source file, plus a
//! `playlist.m3u8` with relative paths. What Bakin put there is listed in a manifest
//! (`.bakin-mirror.json`, the same file Python writes) in the folder itself, so a later sync
//! only ever removes audio files Bakin wrote: anything else the user keeps there is never
//! touched. Two steps: [`plan`] compares (nothing is written), [`apply`] does it. Removals go
//! through a `trash` function the caller passes (the Recycle Bin in the app, a fake in tests);
//! this module never deletes a song outright.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use serde_json::{json, Map, Value};

use super::files::{self, py_str};
use super::text::casefold;
use super::Song;
use crate::ids::{AUDIO, VIDEO};

pub const MANIFEST: &str = ".bakin-mirror.json";
pub const PLAYLIST: &str = "playlist.m3u8";
pub const PLAYLIST_ALT: &str = "playlist (Bakin).m3u8";
pub const VERSION: i64 = 1;
/// FAT/exFAT sticks keep times in 2-second steps.
pub const MTIME_SLACK: f64 = 2.0;
pub const MODES: [&str; 2] = ["copy", "hardlink"];

/// A folder Bakin won't mirror into (the message is for the user).
#[derive(Clone, Debug, PartialEq)]
pub struct MirrorError(pub String);

fn err<T>(msg: &str) -> Result<T, MirrorError> {
    Err(MirrorError(msg.into()))
}

// ---------------------------------------------------------------- manifest

/// `read_manifest(folder)`: the folder's manifest, or `None` (none, or unreadable).
pub fn read_manifest(folder: &Path) -> Option<Map<String, Value>> {
    let data: Value = serde_json::from_slice(&std::fs::read(folder.join(MANIFEST)).ok()?).ok()?;
    let mut m = match data {
        Value::Object(m) if m.get("files").is_some_and(Value::is_object) => m,
        _ => return None,
    };
    m.entry("adopted").or_insert(json!([]));
    m.entry("removals").or_insert(json!(0));
    m.entry("m3u8").or_insert(json!(PLAYLIST));
    Some(m)
}

/// `json.dumps(man, ensure_ascii=False, indent=1)` with `version` and `updated` (UTC), bytes
/// written as they are (no newline translation), through a temporary file.
fn write_manifest(folder: &Path, man: &mut Map<String, Value>) -> std::io::Result<()> {
    man.insert("version".into(), json!(VERSION));
    man.insert("updated".into(), json!(chrono::Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string()));
    let text = crate::pyjson::to_string(&Value::Object(man.clone()), Some(1));
    files::write_bytes_atomic(&folder.join(MANIFEST), text.as_bytes(), ".bakin-", ".tmp")
}

/// `first_removal(folder)`: true when this mirror folder has never had a removal.
pub fn first_removal(folder: &Path) -> bool {
    read_manifest(folder).is_none_or(|m| m.get("removals").and_then(files::py_int).unwrap_or(0) == 0)
}

// ---------------------------------------------------------------- plan

/// Windows (and FAT sticks) ignore case.
fn key(name: &str) -> String {
    casefold(name)
}

fn split_name(name: &str) -> (&str, &str) {
    // Path(name).stem / .suffix: the last dot, unless the name starts with it and has no other
    match name.rfind('.') {
        Some(i) if i > 0 => (&name[..i], &name[i..]),
        _ => (name, ""),
    }
}

fn numbered(name: &str, n: usize) -> String {
    let (stem, suffix) = split_name(name);
    format!("{stem} ({n}){suffix}")
}

fn file_name(path: &str) -> String {
    Path::new(path).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

fn check_folder(folder: &Path, songs: &[Song], forbidden: &[PathBuf]) -> Result<(), MirrorError> {
    for root in forbidden {
        if crate::paths::is_inside(folder, root) {
            return err("Esa carpeta está dentro de la biblioteca de música; elige otra.");
        }
        if crate::paths::is_inside(root, folder) {
            return err("Esa carpeta contiene la biblioteca de música; elige otra.");
        }
    }
    if songs.iter().any(|s| crate::paths::is_inside(Path::new(&s.path), folder)) {
        return err("Esa carpeta contiene canciones de la lista; elige otra.");
    }
    Ok(())
}

fn src_stat(s: &Song) -> Option<(u64, f64)> {
    if let (Some(size), Some(mtime)) = (s.size, s.mtime) {
        return Some((size as u64, mtime));
    }
    let st = std::fs::metadata(&s.path).ok()?;
    Some((st.len(), mtime_of(&st)))
}

fn mtime_of(st: &std::fs::Metadata) -> f64 {
    st.modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0)
}

fn who(s: &Song) -> String {
    let parts: Vec<&str> = [s.artist.as_str(), s.title.as_str()].into_iter().filter(|x| !x.is_empty()).collect();
    if !parts.is_empty() {
        return parts.join(" - ");
    }
    let name = if s.name.is_empty() { file_name(&s.path) } else { s.name.clone() };
    split_name(&name).0.to_string()
}

/// One file to place: `{"id", "src", "dst"}`.
#[derive(Clone, Debug, PartialEq)]
pub struct Job {
    pub id: String,
    pub src: String,
    pub dst: String,
}

/// What a sync would do (`plan()`'s dict).
#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    pub folder: String,
    pub mode: String,
    pub copy: Vec<Job>,
    pub update: Vec<Job>,
    pub remove: Vec<String>,
    pub keep: usize,
    /// (id, path) of songs whose file isn't there.
    pub missing: Vec<(String, String)>,
    pub m3u8: String,
    pub m3u8_name: Option<String>,
    pub m3u8_changed: bool,
    /// name in the folder → (id, source path), in playlist order.
    pub entries: Vec<(String, String, String)>,
    pub adopted: Vec<String>,
    pub order: Vec<String>,
    pub first_removal: bool,
}

impl Plan {
    /// `is_empty(plan)`: nothing to do, the folder already matches the playlist.
    pub fn is_empty(&self) -> bool {
        self.copy.is_empty() && self.update.is_empty() && self.remove.is_empty() && !self.m3u8_changed
    }

    pub fn to_json(&self) -> Value {
        let jobs = |v: &[Job]| v.iter().map(|j| json!({"id": j.id, "src": j.src, "dst": j.dst})).collect::<Vec<_>>();
        let entries: Map<String, Value> =
            self.entries.iter().map(|(n, id, src)| (n.clone(), json!({"id": id, "src": src}))).collect();
        json!({"folder": self.folder, "mode": self.mode, "copy": jobs(&self.copy), "update": jobs(&self.update),
               "remove": self.remove, "keep": self.keep,
               "missing": self.missing.iter().map(|(id, f)| json!({"id": id, "file": f})).collect::<Vec<_>>(),
               "m3u8": self.m3u8, "m3u8_name": self.m3u8_name, "m3u8_changed": self.m3u8_changed,
               "entries": entries, "adopted": self.adopted, "order": self.order, "first_removal": self.first_removal})
    }
}

/// `plan(songs, folder, mode, forbidden, adopt)`: what a sync would do; nothing is written.
///
/// `songs`: the playlist in order (id, path, name, size, mtime, title, artist, duration).
/// `forbidden`: the library's music folders (the mirror can't be inside one, nor contain
/// one). A non-empty folder without a manifest is refused unless `adopt`: then what's
/// already there is left alone for good.
pub fn plan(songs: &[Song], folder: &Path, mode: &str, forbidden: &[PathBuf], adopt: bool) -> Result<Plan, MirrorError> {
    if !MODES.contains(&mode) {
        return err("Modo desconocido.");
    }
    if folder.exists() && !folder.is_dir() {
        return err("Eso no es una carpeta.");
    }
    check_folder(folder, songs, forbidden)?;

    let man = read_manifest(folder);
    let mut present: HashMap<String, String> = HashMap::new();
    if folder.is_dir() {
        let entries = std::fs::read_dir(folder).map_err(|e| MirrorError(format!("No se pudo leer la carpeta: {e}")))?;
        for e in entries.flatten() {
            let n = e.file_name().to_string_lossy().into_owned();
            present.insert(key(&n), n);
        }
    }
    let (man_files, adopted, m3u8_from_man): (Map<String, Value>, Vec<String>, String) = match &man {
        None => {
            if !present.is_empty() && !adopt {
                return err("La carpeta no está vacía. Elige una vacía, o úsala igual: lo que ya tiene no se va a tocar nunca.");
            }
            let mut adopted: Vec<String> = present.values().cloned().collect();
            adopted.sort();
            (Map::new(), adopted, PLAYLIST.into())
        }
        Some(m) => (
            m.get("files").and_then(Value::as_object).cloned().unwrap_or_default(),
            m.get("adopted").and_then(Value::as_array).map(|a| a.iter().map(py_str).collect()).unwrap_or_default(),
            m.get("m3u8").filter(|v| files::truthy(v)).map(py_str).unwrap_or_else(|| PLAYLIST.into()),
        ),
    };
    let ours: HashMap<String, String> = man_files.keys().map(|n| (key(n), n.clone())).collect();
    // names Bakin must never take: whatever is in the folder and isn't ours
    let adopted_keys: HashSet<String> = adopted.iter().map(|n| key(n)).collect();
    let mut foreign: HashSet<String> = present.keys().filter(|k| !ours.contains_key(*k)).cloned().collect();
    foreign.extend(adopted_keys.iter().cloned());
    foreign.remove(&key(MANIFEST));
    let mut m3u8_name = Some(m3u8_from_man);
    if !adopted_keys.contains(&key(m3u8_name.as_deref().unwrap_or(""))) {
        foreign.remove(&key(m3u8_name.as_deref().unwrap_or(""))); // our own playlist file from the last sync
    }
    if foreign.contains(&key(m3u8_name.as_deref().unwrap_or(""))) {
        m3u8_name = (!foreign.contains(&key(PLAYLIST_ALT))).then(|| PLAYLIST_ALT.to_string());
    }
    let mut taken: HashSet<String> = foreign.clone();
    taken.insert(key(MANIFEST));
    if let Some(n) = &m3u8_name {
        taken.insert(key(n));
    }

    // 1) a song keeps the name it already has in the folder
    let mut by_id: HashMap<String, String> = HashMap::new();
    for (name, e) in &man_files {
        by_id.entry(e.get("id").map(py_str).unwrap_or_else(|| "None".into())).or_insert_with(|| name.clone());
    }
    let mut names: HashMap<usize, String> = HashMap::new();
    for (i, s) in songs.iter().enumerate() {
        let base = file_name(&s.path);
        if let Some(old) = by_id.get(&s.id) {
            let (os, osuf) = split_name(old);
            let (bs, bsuf) = split_name(&base);
            if !taken.contains(&key(old)) && (*old == base || (osuf == bsuf && os.starts_with(&format!("{bs} (")))) {
                names.insert(i, old.clone());
                taken.insert(key(old));
            }
        }
    }
    // 2) the others get the source's name, or "name (2)" and on
    for (i, s) in songs.iter().enumerate() {
        if names.contains_key(&i) {
            continue;
        }
        let base = file_name(&s.path);
        let (mut name, mut n) = (base.clone(), 1);
        while taken.contains(&key(&name)) {
            n += 1;
            name = numbered(&base, n);
        }
        taken.insert(key(&name));
        names.insert(i, name);
    }

    let (mut copy, mut update, mut missing, mut entries) = (vec![], vec![], vec![], vec![]);
    let mut keep = 0;
    for (i, s) in songs.iter().enumerate() {
        let name = &names[&i];
        let Some((size, mtime)) = src_stat(s) else {
            missing.push((s.id.clone(), s.path.clone()));
            continue;
        };
        let dst = folder.join(name);
        let job = Job { id: s.id.clone(), src: s.path.clone(), dst: dst.to_string_lossy().into_owned() };
        entries.push((name.clone(), s.id.clone(), s.path.clone()));
        match std::fs::metadata(&dst) {
            Err(_) => copy.push(job),
            Ok(_) if !ours.contains_key(&key(name)) => copy.push(job), // never overwrite a stranger
            Ok(d) if d.len() != size || mtime_of(&d) < mtime - MTIME_SLACK => update.push(job),
            Ok(_) => keep += 1,
        }
    }

    let keep_keys: HashSet<String> = entries.iter().map(|(n, _, _)| key(n)).collect();
    let mut remove = vec![];
    for name in man_files.keys() {
        let k = key(name);
        let ext = split_name(name).1.to_lowercase();
        let ext = ext.trim_start_matches('.');
        if keep_keys.contains(&k) || foreign.contains(&k) || !(AUDIO.contains(&ext) || VIDEO.contains(&ext)) {
            continue;
        }
        let p = folder.join(name);
        if p.is_file() {
            remove.push(p.to_string_lossy().into_owned());
        }
    }

    let entry_names: HashSet<&str> = entries.iter().map(|(n, _, _)| n.as_str()).collect();
    let mut lines = vec!["#EXTM3U".to_string()];
    for (i, s) in songs.iter().enumerate() {
        if entry_names.contains(names[&i].as_str()) {
            let secs = match s.duration {
                Some(d) if d != 0.0 => d.trunc() as i64,
                _ => -1,
            };
            lines.push(format!("#EXTINF:{secs},{}", who(s)));
            lines.push(names[&i].clone());
        }
    }
    let m3u8 = lines.join("\n") + "\n";
    let m3u8_changed = match &m3u8_name {
        Some(n) => match std::fs::read(folder.join(n)) {
            Ok(b) => String::from_utf8_lossy(&b).replace("\r\n", "\n") != m3u8,
            Err(_) => true,
        },
        None => false,
    };
    let order = (0..songs.len()).map(|i| names[&i].clone()).filter(|n| entry_names.contains(n.as_str())).collect();
    let first = first_removal(folder) && !remove.is_empty();
    Ok(Plan {
        folder: folder.to_string_lossy().into_owned(),
        mode: mode.into(),
        copy,
        update,
        remove,
        keep,
        missing,
        m3u8,
        m3u8_name,
        m3u8_changed,
        entries,
        adopted,
        order,
        first_removal: first,
    })
}

// ---------------------------------------------------------------- apply

#[cfg(test)]
thread_local! {
    /// Tests: hard links fail as on another drive (Python's monkeypatched os.link).
    static NO_LINKS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn link(src: &Path, dst: &Path) -> std::io::Result<()> {
    #[cfg(test)]
    if NO_LINKS.with(|c| c.get()) {
        return Err(std::io::Error::other("Cannot create a link to a file on a different drive"));
    }
    std::fs::hard_link(src, dst)
}

/// `_place(src, dst, mode)`: src at dst atomically (a temporary file in the folder, then a
/// rename over); a hard link when asked and possible, else a copy that keeps the times.
fn place(src: &Path, dst: &Path, mode: &str) -> std::io::Result<()> {
    let dir = dst.parent().unwrap_or(Path::new("."));
    let tmp = tempfile::Builder::new().prefix(".bakin-").suffix(".part").tempfile_in(dir)?.into_temp_path();
    let tmp_path = tmp.to_path_buf();
    let mut linked = false;
    if mode == "hardlink" {
        std::fs::remove_file(&tmp_path)?;
        linked = link(src, &tmp_path).is_ok(); // another drive, FAT, no rights: copy instead
    }
    if !linked {
        std::fs::copy(src, &tmp_path)?;
        let st = std::fs::metadata(src)?;
        let f = std::fs::OpenOptions::new().write(true).open(&tmp_path)?;
        let mut times = std::fs::FileTimes::new();
        if let Ok(m) = st.modified() {
            times = times.set_modified(m);
        }
        if let Ok(a) = st.accessed() {
            times = times.set_accessed(a);
        }
        f.set_times(times)?;
    }
    tmp.persist(dst).map_err(|e| e.error)?;
    Ok(())
}

/// What `apply` did.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MirrorResult {
    pub copied: usize,
    pub updated: usize,
    pub removed: usize,
    /// (file, error)
    pub failed: Vec<(String, String)>,
    pub cancelled: bool,
}

impl MirrorResult {
    pub fn to_json(&self) -> Value {
        json!({"copied": self.copied, "updated": self.updated, "removed": self.removed,
               "failed": self.failed.iter().map(|(f, e)| json!({"file": f, "error": e})).collect::<Vec<_>>(),
               "cancelled": self.cancelled})
    }
}

/// `apply(plan, folder, trash, progress, cancel)`: removals first (frees room on a full stick),
/// then copies and updates, then the playlist file. The manifest is rewritten after every
/// file, so it always matches what's in the folder, also when cancelled (`cancel()` is checked
/// between files). `trash(paths)` must send those files somewhere recoverable (or fail);
/// whatever still exists afterwards counts as failed.
pub fn apply(
    plan: &Plan,
    folder: &Path,
    trash: &mut dyn FnMut(&[PathBuf]) -> Result<(), String>,
    progress: &mut dyn FnMut(usize, usize, &str),
    cancel: &dyn Fn() -> bool,
) -> Result<MirrorResult, MirrorError> {
    if Path::new(&plan.folder) != folder {
        return err("El plan es de otra carpeta.");
    }
    std::fs::create_dir_all(folder).map_err(|e| MirrorError(e.to_string()))?;
    let mut man = read_manifest(folder).unwrap_or_else(|| {
        json!({"files": {}, "adopted": plan.adopted, "removals": 0,
               "m3u8": plan.m3u8_name.clone().unwrap_or_else(|| PLAYLIST.into())})
        .as_object()
        .cloned()
        .unwrap_or_default()
    });
    let mut files_map: Map<String, Value> = man.get("files").and_then(Value::as_object).cloned().unwrap_or_default();
    // forget entries the user already deleted by hand
    files_map.retain(|n, _| folder.join(n).exists());
    let save = |man: &mut Map<String, Value>, files_map: &Map<String, Value>| {
        man.insert("files".into(), Value::Object(files_map.clone()));
        write_manifest(folder, man).map_err(|e| MirrorError(e.to_string()))
    };
    save(&mut man, &files_map)?;

    let mut out = MirrorResult::default();
    let jobs: Vec<(&str, &Job)> =
        plan.copy.iter().map(|j| ("copy", j)).chain(plan.update.iter().map(|j| ("update", j))).collect();
    let total = jobs.len() + usize::from(!plan.remove.is_empty());
    let mut step = 0;
    let stopped = |out: &mut MirrorResult| {
        if cancel() {
            out.cancelled = true;
        }
        out.cancelled
    };

    if !plan.remove.is_empty() && !stopped(&mut out) {
        // never anything outside the folder or not ours, whatever the plan says
        let own: HashMap<String, String> = files_map.keys().map(|n| (key(n), n.clone())).collect();
        let paths: Vec<PathBuf> = plan
            .remove
            .iter()
            .map(PathBuf::from)
            .filter(|p| p.parent() == Some(folder) && own.contains_key(&key(&p.file_name().unwrap_or_default().to_string_lossy())))
            .collect();
        progress(step, total, "");
        let error = match trash(&paths) {
            Err(e) if !e.is_empty() => e,
            _ => "no se pudo enviar a la Papelera".into(),
        };
        let mut gone = 0;
        for p in &paths {
            if p.exists() {
                out.failed.push((p.to_string_lossy().into_owned(), error.clone()));
            } else {
                if let Some(n) = own.get(&key(&p.file_name().unwrap_or_default().to_string_lossy())) {
                    files_map.shift_remove(n);
                }
                gone += 1;
            }
        }
        out.removed = gone;
        if gone > 0 {
            let n = man.get("removals").and_then(files::py_int).unwrap_or(0) + 1;
            man.insert("removals".into(), json!(n));
        }
        save(&mut man, &files_map)?;
        step += 1;
    }

    for (kind, job) in jobs {
        if stopped(&mut out) {
            break;
        }
        let (src, dst) = (PathBuf::from(&job.src), PathBuf::from(&job.dst));
        let name = dst.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        progress(step, total, &name);
        let placed = if dst.parent() != Some(folder) {
            Err("destino fuera de la carpeta".to_string())
        } else {
            place(&src, &dst, &plan.mode).map_err(|e| e.to_string())
        };
        match placed {
            Err(e) => out.failed.push((job.src.clone(), e)),
            Ok(()) => {
                files_map.insert(name, json!({"id": job.id, "src": job.src}));
                if kind == "copy" {
                    out.copied += 1;
                } else {
                    out.updated += 1;
                }
                save(&mut man, &files_map)?;
            }
        }
        step += 1;
    }

    // the playlist lists only what's really there (all of it, unless cancelled)
    if let Some(name) = &plan.m3u8_name {
        let have: HashSet<String> = files_map.keys().map(|n| key(n)).collect();
        let mut lines = vec!["#EXTM3U".to_string()];
        let src: Vec<&str> = plan.m3u8.lines().skip(1).collect();
        for pair in src.chunks(2) {
            if let [info, entry] = pair {
                if have.contains(&key(entry)) {
                    lines.push(info.to_string());
                    lines.push(entry.to_string());
                }
            }
        }
        let text = lines.join("\n") + "\n";
        match files::write_bytes_atomic(&folder.join(name), text.as_bytes(), ".bakin-", ".tmp") {
            Ok(()) => {
                man.insert("m3u8".into(), json!(name));
            }
            Err(e) => out.failed.push((folder.join(name).to_string_lossy().into_owned(), e.to_string())),
        }
    }
    save(&mut man, &files_map)?;
    progress(total, total, "");
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    /// FakeTrash: records what would go to the Recycle Bin and moves it aside.
    struct FakeTrash {
        bin: PathBuf,
        calls: RefCell<Vec<Vec<PathBuf>>>,
    }

    impl FakeTrash {
        fn new(bin: PathBuf) -> FakeTrash {
            std::fs::create_dir_all(&bin).unwrap();
            FakeTrash { bin, calls: RefCell::new(vec![]) }
        }
        fn all(&self) -> Vec<PathBuf> {
            self.calls.borrow().iter().flatten().cloned().collect()
        }
        fn f(&self) -> impl FnMut(&[PathBuf]) -> Result<(), String> + '_ {
            |paths: &[PathBuf]| {
                self.calls.borrow_mut().push(paths.to_vec());
                let n = self.calls.borrow().len();
                for p in paths {
                    std::fs::rename(p, self.bin.join(format!("{n}-{}", p.file_name().unwrap().to_string_lossy()))).unwrap();
                }
                Ok(())
            }
        }
    }

    struct Env {
        t: tempfile::TempDir,
        lib: PathBuf,
        trash: FakeTrash,
    }

    fn env() -> Env {
        let t = tempfile::tempdir().unwrap();
        let lib = t.path().join("Music");
        std::fs::create_dir_all(&lib).unwrap();
        let trash = FakeTrash::new(t.path().join("bin"));
        Env { t, lib, trash }
    }

    fn song(root: &Path, rel: &str, data: &[u8]) -> Song {
        let p = root.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        if !p.exists() {
            std::fs::write(&p, data).unwrap();
        }
        let st = std::fs::metadata(&p).unwrap();
        Song {
            id: rel.into(),
            path: p.to_string_lossy().into_owned(),
            name: p.file_name().unwrap().to_string_lossy().into_owned(),
            size: Some(st.len() as f64),
            mtime: Some(mtime_of(&st)),
            ..Song::default()
        }
    }

    fn x100() -> Vec<u8> {
        vec![b'x'; 100]
    }

    fn plan_in(e: &Env, songs: &[Song], out: &Path) -> Plan {
        plan(songs, out, "copy", std::slice::from_ref(&e.lib), false).unwrap()
    }

    fn sync(e: &Env, songs: &[Song], out: &Path, mode: &str, adopt: bool) -> (Plan, MirrorResult) {
        let p = plan(songs, out, mode, std::slice::from_ref(&e.lib), adopt).unwrap();
        let r = apply(&p, out, &mut e.trash.f(), &mut |_, _, _| {}, &|| false).unwrap();
        (p, r)
    }

    fn manifest(folder: &Path) -> Value {
        serde_json::from_slice(&std::fs::read(folder.join(MANIFEST)).unwrap()).unwrap()
    }

    fn names(jobs: &[Job]) -> Vec<String> {
        jobs.iter().map(|j| file_name(&j.dst)).collect()
    }

    fn manifest_files(folder: &Path) -> HashSet<String> {
        manifest(folder)["files"].as_object().unwrap().keys().cloned().collect()
    }

    // test_mirror.py::test_add_then_second_plan_is_empty
    #[test]
    fn add_then_second_plan_is_empty() {
        let e = env();
        let out = e.t.path().join("stick");
        let songs = vec![Song { title: "A".into(), artist: "X".into(), ..song(&e.lib, "a.mp3", &x100()) }, song(&e.lib, "b.flac", &x100())];
        let (p, r) = sync(&e, &songs, &out, "copy", false);
        assert_eq!(names(&p.copy), ["a.mp3", "b.flac"]);
        assert_eq!(r, MirrorResult { copied: 2, ..MirrorResult::default() });
        assert_eq!(std::fs::read(out.join("a.mp3")).unwrap(), x100());
        // the copy kept the time
        assert!((mtime_of(&std::fs::metadata(out.join("a.mp3")).unwrap()) - songs[0].mtime.unwrap()).abs() < 0.01);
        let again = plan_in(&e, &songs, &out);
        assert!(again.copy.is_empty() && again.update.is_empty() && again.remove.is_empty());
        assert_eq!(again.keep, 2);
        assert!(!again.m3u8_changed && again.is_empty());
        assert!(e.trash.all().is_empty());
    }

    // test_mirror.py::test_update_when_size_differs_or_older
    #[test]
    fn update_when_size_differs_or_older() {
        let e = env();
        let out = e.t.path().join("stick");
        let songs = vec![song(&e.lib, "a.mp3", &x100()), song(&e.lib, "b.mp3", &x100())];
        sync(&e, &songs, &out, "copy", false);
        std::fs::write(e.lib.join("a.mp3"), vec![b'y'; 150]).unwrap(); // bigger
        let newer = std::time::UNIX_EPOCH + std::time::Duration::from_secs_f64(songs[1].mtime.unwrap() + 100.0);
        let f = std::fs::OpenOptions::new().write(true).open(e.lib.join("b.mp3")).unwrap();
        f.set_modified(newer).unwrap(); // same size, newer source
        drop(f);
        let songs = vec![song(&e.lib, "a.mp3", b""), song(&e.lib, "b.mp3", b"")];
        let (p, r) = sync(&e, &songs, &out, "copy", false);
        assert!(p.copy.is_empty());
        assert_eq!((p.update.len(), r.updated), (2, 2));
        assert_eq!(std::fs::read(out.join("a.mp3")).unwrap(), vec![b'y'; 150]);
        assert!(plan_in(&e, &songs, &out).is_empty());
    }

    // test_mirror.py::test_remove_only_what_bakin_put_there
    #[test]
    fn remove_only_what_bakin_put_there() {
        let e = env();
        let out = e.t.path().join("stick");
        let (a, b, c) = (song(&e.lib, "a.mp3", &x100()), song(&e.lib, "b.mp3", &x100()), song(&e.lib, "c.mp3", &x100()));
        sync(&e, &[a.clone(), b, c.clone()], &out, "copy", false);
        std::fs::write(out.join("mine.mp3"), b"user's own").unwrap(); // the user's, never touched
        std::fs::write(out.join("notes.txt"), "hola").unwrap();
        assert!(first_removal(&out));
        let (p, r) = sync(&e, &[a.clone(), c.clone()], &out, "copy", false);
        assert_eq!(p.remove, [out.join("b.mp3").to_string_lossy()]);
        assert!(p.first_removal);
        assert_eq!(e.trash.all(), [out.join("b.mp3")]);
        assert_eq!(r.removed, 1);
        assert!(!out.join("b.mp3").exists());
        assert_eq!(std::fs::read(out.join("mine.mp3")).unwrap(), b"user's own");
        assert!(out.join("notes.txt").exists());
        assert!(!first_removal(&out));
        assert_eq!(manifest_files(&out), HashSet::from(["a.mp3".to_string(), "c.mp3".to_string()]));
        // emptying the playlist still leaves the user's files
        let (p, _) = sync(&e, &[], &out, "copy", false);
        let mut gone: Vec<String> = p.remove.iter().map(|x| file_name(x)).collect();
        gone.sort();
        assert_eq!(gone, ["a.mp3", "c.mp3"]);
        assert!(out.join("mine.mp3").exists() && out.join("notes.txt").exists());
    }

    // test_mirror.py::test_trash_failure_keeps_file_in_manifest
    #[test]
    fn trash_failure_keeps_file_in_manifest() {
        let e = env();
        let out = e.t.path().join("stick");
        let (a, b) = (song(&e.lib, "a.mp3", &x100()), song(&e.lib, "b.mp3", &x100()));
        let p = plan_in(&e, &[a.clone(), b], &out);
        apply(&p, &out, &mut |_: &[PathBuf]| Ok(()), &mut |_, _, _| {}, &|| false).unwrap();
        let p = plan_in(&e, std::slice::from_ref(&a), &out);
        let mut refuse = |_: &[PathBuf]| Err("esta unidad no tiene Papelera de reciclaje; no se borró".to_string());
        let r = apply(&p, &out, &mut refuse, &mut |_, _, _| {}, &|| false).unwrap();
        assert_eq!(r.removed, 0);
        assert_eq!(
            r.failed,
            [(out.join("b.mp3").to_string_lossy().into_owned(), "esta unidad no tiene Papelera de reciclaje; no se borró".to_string())]
        );
        assert!(manifest_files(&out).contains("b.mp3"));
        assert!(first_removal(&out));
        // and it's offered again next time
        assert_eq!(plan_in(&e, &[a], &out).remove, [out.join("b.mp3").to_string_lossy()]);
    }

    // test_mirror.py::test_names_colliding
    #[test]
    fn names_colliding() {
        let e = env();
        let out = e.t.path().join("stick");
        let songs = vec![song(&e.lib, "x/Song.mp3", b"1"), song(&e.lib, "y/song.mp3", b"22"), song(&e.lib, "z/Song.mp3", b"333")];
        let (p, _) = sync(&e, &songs, &out, "copy", false);
        assert_eq!(names(&p.copy), ["Song.mp3", "song (2).mp3", "Song (3).mp3"]);
        assert_eq!(std::fs::read(out.join("song (2).mp3")).unwrap(), b"22");
        assert_eq!(std::fs::read(out.join("Song (3).mp3")).unwrap(), b"333");
        // reordering keeps the names (nothing copied again)
        let rev: Vec<Song> = songs.iter().rev().cloned().collect();
        let p2 = plan_in(&e, &rev, &out);
        assert!(p2.copy.is_empty() && p2.update.is_empty() && p2.remove.is_empty());
        assert!(p2.m3u8_changed);
        // a user file with the same name pushes ours aside
        let out2 = e.t.path().join("phone");
        std::fs::create_dir_all(&out2).unwrap();
        std::fs::write(out2.join("Song.mp3"), b"user").unwrap();
        let (p3, _) = sync(&e, &songs[..1], &out2, "copy", true);
        assert_eq!(file_name(&p3.copy[0].dst), "Song (2).mp3");
        assert_eq!(std::fs::read(out2.join("Song.mp3")).unwrap(), b"user");
    }

    // test_mirror.py::test_m3u8_content
    #[test]
    fn m3u8_content() {
        let e = env();
        let out = e.t.path().join("stick");
        let songs = vec![
            Song { title: "Canción".into(), artist: "Él".into(), duration: Some(215.7), ..song(&e.lib, "Ñandú.mp3", &x100()) },
            song(&e.lib, "b.mp3", &x100()),
            Song { title: "Solo título".into(), ..song(&e.lib, "c/b.mp3", b"zz") },
        ];
        sync(&e, &songs, &out, "copy", false);
        let raw = std::fs::read(out.join("playlist.m3u8")).unwrap();
        assert_eq!(
            String::from_utf8(raw).unwrap(),
            "#EXTM3U\n#EXTINF:215,Él - Canción\nÑandú.mp3\n#EXTINF:-1,b\nb.mp3\n#EXTINF:-1,Solo título\nb (2).mp3\n"
        );
        assert!(!manifest_files(&out).contains("playlist.m3u8")); // not a song: never trashed
        assert_eq!(manifest(&out)["m3u8"], "playlist.m3u8");
    }

    // test_mirror.py::test_users_playlist_m3u8_not_overwritten
    #[test]
    fn users_playlist_m3u8_not_overwritten() {
        let e = env();
        let out = e.t.path().join("phone");
        std::fs::create_dir_all(&out).unwrap();
        std::fs::write(out.join("playlist.m3u8"), "mine").unwrap();
        let (p, _) = sync(&e, &[song(&e.lib, "a.mp3", &x100())], &out, "copy", true);
        assert_eq!(p.m3u8_name.as_deref(), Some("playlist (Bakin).m3u8"));
        assert_eq!(std::fs::read_to_string(out.join("playlist.m3u8")).unwrap(), "mine");
        assert!(out.join("playlist (Bakin).m3u8").exists());
        assert!(plan_in(&e, &[song(&e.lib, "a.mp3", b"")], &out).is_empty());
    }

    // test_mirror.py::test_hardlink_mode
    #[test]
    fn hardlink_mode() {
        let e = env();
        let out = e.t.path().join("linked");
        let songs = vec![song(&e.lib, "a.mp3", &x100())];
        sync(&e, &songs, &out, "hardlink", false);
        assert!(same_file(&out.join("a.mp3"), &e.lib.join("a.mp3")));
        assert!(plan(&songs, &out, "hardlink", std::slice::from_ref(&e.lib), false).unwrap().is_empty());
    }

    // test_mirror.py::test_hardlink_falls_back_to_copy
    #[test]
    fn hardlink_falls_back_to_copy() {
        let e = env();
        NO_LINKS.with(|c| c.set(true));
        let out = e.t.path().join("other");
        let (_, r) = sync(&e, &[song(&e.lib, "a.mp3", &x100())], &out, "hardlink", false);
        NO_LINKS.with(|c| c.set(false));
        assert_eq!((r.copied, r.failed.len()), (1, 0));
        assert!(!same_file(&out.join("a.mp3"), &e.lib.join("a.mp3")));
        assert_eq!(std::fs::read(out.join("a.mp3")).unwrap(), x100());
        assert!(leftovers(&out).is_empty());
    }

    /// Two paths that are the same file (a hard link): writing through one shows in the other.
    fn same_file(a: &Path, b: &Path) -> bool {
        let before = std::fs::read(b).unwrap();
        std::fs::write(a, b"probe").unwrap();
        let same = std::fs::read(b).unwrap() == b"probe";
        std::fs::write(a, &before).unwrap();
        if !same {
            std::fs::write(b, &before).unwrap();
        }
        same
    }

    fn leftovers(out: &Path) -> Vec<String> {
        std::fs::read_dir(out)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n.ends_with(".part") || n.ends_with(".tmp"))
            .collect()
    }

    // test_mirror.py::test_forbidden_folders
    #[test]
    fn forbidden_folders() {
        let e = env();
        let songs = vec![song(&e.lib, "a.mp3", &x100())];
        let f = std::slice::from_ref(&e.lib);
        let msg = |r: Result<Plan, MirrorError>| r.unwrap_err().0;
        assert!(msg(plan(&songs, &e.lib.join("espejo"), "copy", f, false)).contains("dentro de la biblioteca"));
        assert!(msg(plan(&songs, e.t.path(), "copy", f, false)).contains("contiene la biblioteca"));
        assert!(plan(&songs, &e.lib, "copy", f, false).is_err());
        // a song from outside the library roots, under the chosen folder
        let other = e.t.path().join("loose");
        let s = song(&other, "sub/z.mp3", &x100());
        assert!(msg(plan(&[s], &other, "copy", f, false)).contains("contiene canciones"));
        assert!(plan(&songs, &e.t.path().join("x"), "move", f, false).is_err());
    }

    // test_mirror.py::test_non_empty_folder_needs_adopt
    #[test]
    fn non_empty_folder_needs_adopt() {
        let e = env();
        let out = e.t.path().join("phone");
        std::fs::create_dir_all(&out).unwrap();
        std::fs::write(out.join("old.mp3"), b"old").unwrap();
        let songs = vec![song(&e.lib, "a.mp3", &x100())];
        assert!(plan(&songs, &out, "copy", std::slice::from_ref(&e.lib), false).unwrap_err().0.contains("no está vacía"));
        let (p, _) = sync(&e, &songs, &out, "copy", true);
        assert_eq!((p.adopted.clone(), p.remove.len()), (vec!["old.mp3".to_string()], 0));
        assert_eq!(manifest(&out)["adopted"], json!(["old.mp3"]));
        // adopted files are never removed, even after the playlist empties
        let (p, _) = sync(&e, &[], &out, "copy", false);
        assert_eq!(p.remove, [out.join("a.mp3").to_string_lossy()]);
        assert_eq!(std::fs::read(out.join("old.mp3")).unwrap(), b"old");
        // a folder with a manifest no longer needs adopt
        plan_in(&e, &songs, &out);
    }

    // test_mirror.py::test_cancel_midway_keeps_manifest_consistent
    #[test]
    fn cancel_midway_keeps_manifest_consistent() {
        let e = env();
        let out = e.t.path().join("stick");
        let songs: Vec<Song> = "abcde".chars().map(|n| song(&e.lib, &format!("{n}.mp3"), &x100())).collect();
        let seen = RefCell::new(vec![]);
        let p = plan_in(&e, &songs, &out);
        let r = apply(&p, &out, &mut e.trash.f(), &mut |_, _, n| seen.borrow_mut().push(n.to_string()), &|| seen.borrow().len() >= 2)
            .unwrap();
        assert!(r.cancelled);
        assert_eq!(r.copied, 2);
        let there: HashSet<String> = std::fs::read_dir(&out)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n.ends_with(".mp3"))
            .collect();
        assert_eq!(there, HashSet::from(["a.mp3".to_string(), "b.mp3".to_string()]));
        assert_eq!(manifest_files(&out), there);
        assert_eq!(std::fs::read_to_string(out.join("playlist.m3u8")).unwrap().matches(".mp3").count(), 2);
        assert!(leftovers(&out).is_empty());
        // the next sync picks up where it stopped
        let (p2, r2) = sync(&e, &songs, &out, "copy", false);
        assert_eq!(names(&p2.copy), ["c.mp3", "d.mp3", "e.mp3"]);
        assert_eq!((p2.keep, r2.copied), (2, 3));
        assert!(plan_in(&e, &songs, &out).is_empty());
    }

    // test_mirror.py::test_copy_failure_reported
    #[test]
    fn copy_failure_reported() {
        let e = env();
        let out = e.t.path().join("stick");
        let (a, b) = (song(&e.lib, "a.mp3", &x100()), song(&e.lib, "b.mp3", &x100()));
        let p = plan_in(&e, &[a.clone(), b], &out);
        std::fs::remove_file(e.lib.join("a.mp3")).unwrap(); // gone between plan and apply
        let r = apply(&p, &out, &mut e.trash.f(), &mut |_, _, _| {}, &|| false).unwrap();
        assert_eq!((r.copied, r.failed.len()), (1, 1));
        assert_eq!(r.failed[0].0, a.path);
        assert_eq!(manifest_files(&out), HashSet::from(["b.mp3".to_string()]));
        assert_eq!(std::fs::read_to_string(out.join("playlist.m3u8")).unwrap().matches(".mp3").count(), 1);
    }

    // test_mirror.py::test_file_deleted_by_hand_is_copied_again
    #[test]
    fn file_deleted_by_hand_is_copied_again() {
        let e = env();
        let out = e.t.path().join("stick");
        let songs = vec![song(&e.lib, "a.mp3", &x100())];
        sync(&e, &songs, &out, "copy", false);
        std::fs::remove_file(out.join("a.mp3")).unwrap();
        let (p, r) = sync(&e, &songs, &out, "copy", false);
        assert_eq!((p.copy.len(), r.copied), (1, 1));
        assert!(e.trash.all().is_empty());
    }

    #[test]
    fn the_manifest_is_pythons_layout() {
        let e = env();
        let out = e.t.path().join("stick");
        sync(&e, &[song(&e.lib, "Ñ.mp3", &x100())], &out, "copy", false);
        let text = std::fs::read_to_string(out.join(MANIFEST)).unwrap();
        let src = e.lib.join("Ñ.mp3").to_string_lossy().into_owned();
        let updated = manifest(&out)["updated"].as_str().unwrap().to_string();
        // json.dumps(man, ensure_ascii=False, indent=1), LF newlines
        let want = format!(
            "{{\n \"files\": {{\n  \"Ñ.mp3\": {{\n   \"id\": \"Ñ.mp3\",\n   \"src\": {}\n  }}\n }},\n \"adopted\": [],\n \"removals\": 0,\n \"m3u8\": \"playlist.m3u8\",\n \"version\": 1,\n \"updated\": \"{updated}\"\n}}",
            files::json(&json!(src))
        );
        assert_eq!(text, want);
    }
}
