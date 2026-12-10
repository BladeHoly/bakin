//! Tag changes the user confirmed (`bakin/tagfix.py`, PLAN 0.14.1–0.14.2, PLAN-1.0 U1c):
//! «Limpiar títulos…» and MusicBrainz.
//!
//! Each apply is a batch: the previous tags (and cover, if it changes) of every song go to
//! `library/tags-backup.jsonl` (covers as files beside it, `tags-backup-covers/<sha1>.img`)
//! before the file is written, so «Deshacer» puts them back. Same file, same lines as Python
//! (`json.dumps(..., ensure_ascii=False)`, text mode): an undo here undoes a batch Python made,
//! and Python undoes one made here (tests/test_music_parity.py). Nothing is written without a
//! change the user ticked. The writing itself is a [`Tagger`] (lofty in `tagwrite`; a fake in
//! tests).

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use serde_json::{json, Map, Value};

use super::files::{self, float, py_str};

pub const FIELDS: [&str; 4] = ["title", "artist", "album", "year"];

/// Why a tag couldn't be read or written (`_why`).
#[derive(Clone, Debug, PartialEq)]
pub enum TagError {
    /// The file is open somewhere else (Python's PermissionError; WinError 32 too).
    InUse,
    /// Anything else, with its message.
    Other(String),
}

impl TagError {
    pub fn message(&self) -> String {
        match self {
            TagError::InUse => "El archivo está en uso (¿sonando?): se cambia la próxima vez.".into(),
            TagError::Other(m) => m.clone(),
        }
    }
}

impl From<std::io::Error> for TagError {
    fn from(e: std::io::Error) -> TagError {
        // ERROR_SHARING_VIOLATION (32) and ERROR_LOCK_VIOLATION (33) are PermissionError in Python
        if e.kind() == std::io::ErrorKind::PermissionDenied || matches!(e.raw_os_error(), Some(32 | 33)) {
            TagError::InUse
        } else {
            TagError::Other(e.to_string())
        }
    }
}

/// What tagfix needs from the audio tags (`audiotags.snapshot/write/cover/write_cover/forget`).
pub trait Tagger {
    /// The exact title / artist / album / year of a file (`""` when absent).
    fn snapshot(&self, path: &Path) -> Result<Map<String, Value>, TagError>;
    /// Write the fields given (`""` removes one); the others stay. The cover isn't touched.
    fn write(&self, path: &Path, fields: &[(&str, String)]) -> Result<(), TagError>;
    /// The embedded cover, if any.
    fn cover(&self, path: &Path) -> Option<Vec<u8>>;
    /// Embed `image` as the front cover (`None` removes it).
    fn write_cover(&self, path: &Path, image: Option<&[u8]>) -> Result<(), TagError>;
    /// Drop what's cached for a file just written.
    fn forget(&self, _path: &Path) {}
}

/// One confirmed change (`{"id", "path", "title"?, "artist"?, "album"?, "year"?, "cover"?}`):
/// a `None` field is left as it is.
#[derive(Clone, Debug, Default)]
pub struct Change {
    pub id: Value,
    pub path: String,
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub year: Option<String>,
    pub cover: Option<Vec<u8>>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ApplyResult {
    pub batch: Option<String>,
    pub done: Vec<Value>,
    pub failed: Vec<(Value, String)>,
    pub skipped: Vec<Value>,
}

impl ApplyResult {
    pub fn to_json(&self) -> Value {
        json!({"batch": self.batch, "done": self.done,
               "failed": self.failed.iter().map(|(id, e)| json!({"id": id, "error": e})).collect::<Vec<_>>(),
               "skipped": self.skipped})
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct UndoResult {
    pub done: Vec<Value>,
    pub failed: Vec<(Value, String)>,
}

impl UndoResult {
    pub fn to_json(&self) -> Value {
        json!({"done": self.done,
               "failed": self.failed.iter().map(|(id, e)| json!({"id": id, "error": e})).collect::<Vec<_>>()})
    }
}

/// `{"batch", "at", "count"}` of the last change that can be undone.
#[derive(Clone, Debug, PartialEq)]
pub struct LastBatch {
    pub batch: String,
    pub at: f64,
    pub count: usize,
}

pub struct TagFix {
    dir: PathBuf,
}

impl TagFix {
    /// Over `<data folder>/library`.
    pub fn open(data_dir: &Path) -> TagFix {
        TagFix { dir: data_dir.join("library") }
    }

    pub fn backup_file(&self) -> PathBuf {
        self.dir.join("tags-backup.jsonl")
    }

    fn covers_dir(&self) -> PathBuf {
        self.dir.join("tags-backup-covers")
    }

    /// `apply(changes, skip_paths)` at time `now`. Songs in `skip_paths` (the one playing:
    /// Windows keeps it open) are left for later.
    pub fn apply(&self, tags: &dyn Tagger, changes: &[Change], skip_paths: &HashSet<String>, now: f64) -> ApplyResult {
        let batch = batch_id();
        let mut out = ApplyResult { batch: None, done: vec![], failed: vec![], skipped: vec![] };
        let _ = std::fs::create_dir_all(&self.dir);
        for ch in changes {
            if skip_paths.contains(&ch.path) {
                out.skipped.push(ch.id.clone());
                continue;
            }
            match self.apply_one(tags, ch, &batch, now) {
                Ok(()) => out.done.push(ch.id.clone()),
                Err(e) => out.failed.push((ch.id.clone(), e.message())),
            }
        }
        if !out.done.is_empty() {
            out.batch = Some(batch);
        }
        out
    }

    fn apply_one(&self, tags: &dyn Tagger, ch: &Change, batch: &str, now: f64) -> Result<(), TagError> {
        let path = Path::new(&ch.path);
        let mut fields: Vec<(&str, String)> = vec![];
        for (k, v) in [("title", &ch.title), ("artist", &ch.artist), ("album", &ch.album), ("year", &ch.year)] {
            if let Some(v) = v {
                fields.push((k, v.clone()));
            }
        }
        let before = tags.snapshot(path)?;
        let mut cover_file: Option<PathBuf> = None;
        let new_cover = ch.cover.as_deref().filter(|c| !c.is_empty());
        if new_cover.is_some() {
            if let Some(old) = tags.cover(path).filter(|c| !c.is_empty()) {
                std::fs::create_dir_all(self.covers_dir())?;
                let f = self.covers_dir().join(format!("{}.img", sha1_smol::Sha1::from(&old).digest()));
                if !f.exists() {
                    std::fs::write(&f, &old)?;
                }
                cover_file = Some(f);
            }
        }
        let mut rec = Map::new();
        rec.insert("batch".into(), json!(batch));
        rec.insert("at".into(), float(now));
        rec.insert("id".into(), ch.id.clone());
        rec.insert("path".into(), json!(ch.path));
        rec.insert("before".into(), Value::Object(before));
        rec.insert("cover".into(), cover_file.map(|f| json!(f.to_string_lossy())).unwrap_or(Value::Null));
        rec.insert("cover_changed".into(), json!(new_cover.is_some()));
        files::append_line(&self.backup_file(), &files::json(&Value::Object(rec)))?;
        tags.write(path, &fields)?;
        if let Some(c) = new_cover {
            tags.write_cover(path, Some(c))?;
        }
        tags.forget(path);
        Ok(())
    }

    /// `_records()`: the backup's lines (a damaged one is skipped).
    fn records(&self) -> Vec<Map<String, Value>> {
        files::lines(&self.backup_file())
            .unwrap_or_default()
            .iter()
            .filter_map(|l| serde_json::from_str::<Value>(l).ok())
            .filter_map(|v| match v {
                Value::Object(m) => Some(m),
                _ => None,
            })
            .collect()
    }

    /// `last_batch()`.
    pub fn last_batch(&self) -> Option<LastBatch> {
        let recs: Vec<Map<String, Value>> = self.records().into_iter().filter(|r| !r.get("undone").is_some_and(files::truthy)).collect();
        let b = recs.last()?.get("batch").cloned().unwrap_or(Value::Null);
        let mine: Vec<&Map<String, Value>> = recs.iter().filter(|r| r.get("batch") == Some(&b)).collect();
        Some(LastBatch {
            batch: py_str(&b),
            at: mine.last().and_then(|r| r.get("at")).and_then(files::py_float).unwrap_or(0.0),
            count: mine.len(),
        })
    }

    /// `undo(batch)`: puts back the tags (and covers) a batch changed; the last one by default.
    pub fn undo(&self, tags: &dyn Tagger, batch: Option<&str>) -> UndoResult {
        let mut recs = self.records();
        let batch = match batch {
            Some(b) => Some(b.to_string()),
            None => self.last_batch().map(|b| b.batch),
        };
        let mut out = UndoResult { done: vec![], failed: vec![] };
        let mine: Vec<usize> = recs
            .iter()
            .enumerate()
            .filter(|(_, r)| {
                batch.is_some()
                    && r.get("batch").and_then(Value::as_str) == batch.as_deref()
                    && !r.get("undone").is_some_and(files::truthy)
            })
            .map(|(i, _)| i)
            .collect();
        for &i in mine.iter().rev() {
            let r = &recs[i];
            let id = r.get("id").cloned().unwrap_or(Value::Null);
            match undo_one(tags, r) {
                Ok(()) => {
                    recs[i].insert("undone".into(), json!(true));
                    out.done.push(id);
                }
                Err(e) => out.failed.push((id, e.message())),
            }
        }
        if !out.done.is_empty() {
            let text: String =
                recs.iter().map(|r| files::json(&Value::Object(r.clone())) + files::NEWLINE).collect();
            let tmp = self.backup_file().with_extension("tmp");
            if std::fs::write(&tmp, text).is_ok() {
                let _ = std::fs::rename(&tmp, self.backup_file());
            }
        }
        out
    }
}

fn undo_one(tags: &dyn Tagger, r: &Map<String, Value>) -> Result<(), TagError> {
    let path = PathBuf::from(r.get("path").map(py_str).unwrap_or_default());
    let before = r.get("before").and_then(Value::as_object).cloned().unwrap_or_default();
    let fields: Vec<(&str, String)> =
        FIELDS.iter().map(|k| (*k, before.get(*k).map(py_str).unwrap_or_default())).collect();
    tags.write(&path, &fields)?;
    if r.get("cover_changed").is_some_and(files::truthy) {
        let old = match r.get("cover") {
            Some(v) if files::truthy(v) => Some(std::fs::read(py_str(v))?),
            _ => None,
        };
        tags.write_cover(&path, old.as_deref())?;
    }
    tags.forget(&path);
    Ok(())
}

/// Twelve random hex digits (`uuid.uuid4().hex[:12]`).
fn batch_id() -> String {
    use std::hash::{BuildHasher, Hasher};
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    h.write_u128(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0));
    format!("{:016x}", h.finish())[..12].to_string()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::collections::HashMap;

    /// test_tagfix.FakeTags: tags and covers in a map keyed by path; `locked` acts like a file in use.
    #[derive(Default)]
    pub struct FakeTags {
        pub tags: RefCell<HashMap<String, Map<String, Value>>>,
        pub covers: RefCell<HashMap<String, Option<Vec<u8>>>>,
        pub locked: RefCell<HashSet<String>>,
    }

    impl Tagger for FakeTags {
        fn snapshot(&self, path: &Path) -> Result<Map<String, Value>, TagError> {
            self.tags.borrow().get(&path.to_string_lossy().to_string()).cloned().ok_or(TagError::Other("not audio".into()))
        }
        fn write(&self, path: &Path, fields: &[(&str, String)]) -> Result<(), TagError> {
            let p = path.to_string_lossy().to_string();
            if self.locked.borrow().contains(&p) {
                return Err(TagError::InUse);
            }
            let mut tags = self.tags.borrow_mut();
            let t = tags.get_mut(&p).ok_or(TagError::Other("not audio".into()))?;
            for (k, v) in fields {
                t.insert(k.to_string(), json!(v));
            }
            Ok(())
        }
        fn cover(&self, path: &Path) -> Option<Vec<u8>> {
            self.covers.borrow().get(&path.to_string_lossy().to_string()).cloned().flatten()
        }
        fn write_cover(&self, path: &Path, image: Option<&[u8]>) -> Result<(), TagError> {
            self.covers.borrow_mut().insert(path.to_string_lossy().to_string(), image.map(<[u8]>::to_vec));
            Ok(())
        }
    }

    fn setup() -> (tempfile::TempDir, TagFix, FakeTags, [String; 3]) {
        let t = tempfile::tempdir().unwrap();
        let fix = TagFix::open(&t.path().join("data"));
        let fake = FakeTags::default();
        let paths = ["a", "b", "c"].map(|n| t.path().join(format!("{n}.opus")).to_string_lossy().to_string());
        for (n, p) in ["a", "b", "c"].iter().zip(&paths) {
            let m = json!({"title": n.to_uppercase(), "artist": "X", "album": "", "year": ""});
            fake.tags.borrow_mut().insert(p.clone(), m.as_object().unwrap().clone());
        }
        (t, fix, fake, paths)
    }

    fn change(id: i64, path: &str) -> Change {
        Change { id: json!(id), path: path.into(), ..Change::default() }
    }

    fn title(fake: &FakeTags, p: &str, k: &str) -> Value {
        fake.tags.borrow()[p][k].clone()
    }

    // test_tagfix.py::test_apply_skips_the_playing_song_and_reports_failures
    #[test]
    fn apply_skips_the_playing_song_and_reports_failures() {
        let (t, fix, fake, [a, b, c]) = setup();
        fake.locked.borrow_mut().insert(b.clone());
        let gone = t.path().join("gone.opus").to_string_lossy().to_string();
        let r = fix.apply(
            &fake,
            &[
                Change { title: Some("Nuevo".into()), artist: None, ..change(1, &a) },
                Change { title: Some("Otro".into()), ..change(2, &b) },
                Change { title: Some("Tercero".into()), ..change(3, &c) },
                Change { title: Some("?".into()), ..change(4, &gone) },
            ],
            &HashSet::from([c.clone()]),
            1.0,
        );
        assert_eq!((r.done.clone(), r.skipped.clone()), (vec![json!(1)], vec![json!(3)]));
        assert!(r.batch.is_some());
        let failed: HashMap<i64, String> = r.failed.iter().map(|(id, e)| (id.as_i64().unwrap(), e.clone())).collect();
        assert!(failed[&2].contains("en uso"));
        assert_eq!(failed[&4], "not audio");
        assert_eq!(title(&fake, &a, "title"), "Nuevo");
        assert_eq!(title(&fake, &a, "artist"), "X"); // None means «leave it»
    }

    // test_tagfix.py::test_nothing_done_means_no_batch
    #[test]
    fn nothing_done_means_no_batch() {
        let (_t, fix, fake, [a, ..]) = setup();
        let r = fix.apply(&fake, &[change(1, &a)], &HashSet::from([a.clone()]), 1.0);
        assert_eq!(r.to_json(), json!({"batch": null, "done": [], "failed": [], "skipped": [1]}));
        assert_eq!(fix.last_batch(), None);
    }

    // test_tagfix.py::test_undo_puts_tags_and_covers_back
    #[test]
    fn undo_puts_tags_and_covers_back() {
        let (_t, fix, fake, [a, b, _]) = setup();
        fake.covers.borrow_mut().insert(a.clone(), Some(b"old cover".to_vec()));
        let first = fix.apply(&fake, &[Change { title: Some("B2".into()), ..change(1, &b) }], &HashSet::new(), 1.0).batch.unwrap();
        let second = fix
            .apply(
                &fake,
                &[
                    Change { title: Some("A2".into()), cover: Some(b"new cover".to_vec()), ..change(1, &a) },
                    Change { album: Some("Disco".into()), cover: Some(b"new cover".to_vec()), ..change(2, &b) },
                ],
                &HashSet::new(),
                2.0,
            )
            .batch
            .unwrap();
        assert_eq!(fake.cover(Path::new(&b)), Some(b"new cover".to_vec()));
        let last = fix.last_batch().unwrap();
        assert_eq!((last.batch.as_str(), last.count), (second.as_str(), 2));
        assert_eq!(fix.undo(&fake, None).to_json(), json!({"done": [2, 1], "failed": []}));
        assert_eq!(title(&fake, &a, "title"), "A");
        assert_eq!(fake.cover(Path::new(&a)), Some(b"old cover".to_vec()));
        assert_eq!(title(&fake, &b, "album"), "");
        assert_eq!(fake.cover(Path::new(&b)), None); // it had none: removed again
        assert_eq!(title(&fake, &b, "title"), "B2"); // the earlier batch stays
        assert_eq!(fix.last_batch().unwrap().batch, first); // the one undone isn't offered again
        fix.undo(&fake, None);
        assert_eq!(title(&fake, &b, "title"), "B");
        assert_eq!(fix.last_batch(), None);
    }

    // test_tagfix.py::test_undo_keeps_what_it_could_not_write
    #[test]
    fn undo_keeps_what_it_could_not_write() {
        let (_t, fix, fake, [a, ..]) = setup();
        fix.apply(&fake, &[Change { title: Some("A2".into()), ..change(1, &a) }], &HashSet::new(), 1.0);
        fake.locked.borrow_mut().insert(a.clone());
        let r = fix.undo(&fake, None);
        assert!(r.done.is_empty() && r.failed[0].1.contains("en uso"));
        fake.locked.borrow_mut().clear();
        assert_eq!(fix.undo(&fake, None).done, [json!(1)]); // still there to try again
    }

    // test_tagfix.py::test_a_damaged_backup_line_is_skipped
    #[test]
    fn a_damaged_backup_line_is_skipped() {
        let (_t, fix, fake, [a, ..]) = setup();
        fix.apply(&fake, &[Change { title: Some("A2".into()), ..change(1, &a) }], &HashSet::new(), 1.0);
        let log = fix.backup_file();
        let text = std::fs::read_to_string(&log).unwrap();
        std::fs::write(&log, format!("{{half a line\n{text}")).unwrap();
        assert_eq!(fix.last_batch().unwrap().count, 1);
        assert_eq!(fix.undo(&fake, None).done, [json!(1)]);
        let lines = std::fs::read_to_string(&log).unwrap();
        assert!(lines.lines().all(|l| serde_json::from_str::<Value>(l).unwrap()["undone"] == true));
    }

    // test_tagfix.py::test_why_without_a_message (an error always says something)
    #[test]
    fn why_without_a_message() {
        let e: TagError = std::io::Error::from(std::io::ErrorKind::PermissionDenied).into();
        assert_eq!(e, TagError::InUse);
        let e: TagError = std::io::Error::from_raw_os_error(32).into();
        assert_eq!(e, TagError::InUse);
        let e: TagError = std::io::Error::from(std::io::ErrorKind::NotFound).into();
        assert!(!e.message().is_empty());
    }

    #[test]
    fn the_backup_line_is_pythons() {
        let (_t, fix, fake, [a, ..]) = setup();
        fix.apply(&fake, &[Change { title: Some("Tití".into()), ..change(1, &a) }], &HashSet::new(), 1762700000.25);
        let text = std::fs::read_to_string(fix.backup_file()).unwrap();
        let batch = fix.last_batch().unwrap().batch;
        // json.dumps({...}, ensure_ascii=False) + "\n", in text mode
        let want = format!(
            r#"{{"batch": "{batch}", "at": 1762700000.25, "id": 1, "path": {}, "before": {{"title": "A", "artist": "X", "album": "", "year": ""}}, "cover": null, "cover_changed": false}}{}"#,
            files::json(&json!(a)),
            files::NEWLINE
        );
        assert_eq!(text, want);
    }
}
