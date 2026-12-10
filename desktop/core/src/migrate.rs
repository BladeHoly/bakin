//! Versioned data files and their migrations: the framework of `bakin/migrate.py`
//! (PLAN 0.18.2), ported for the shell (RYP §7 rule 1, PLAN-1.0 A2).
//!
//! Each JSON file in the data folder may carry a top-level `"_v": N`; without
//! it the file is version 0. [`run`] brings every registered file up to its
//! newest version, one step at a time:
//!
//! * a copy of the file as it was is kept next to it, `<stem>.before-<old v>.json`,
//!   written once per version and never overwritten (the first is the original);
//! * the new file is written atomically (a temporary file, then a rename),
//!   byte for byte like Python writes it (`indent=1`, `_v` first);
//! * a file that can't be read, isn't a JSON object, has a bad `_v`, says it
//!   is from a newer Bakin, or whose step fails, is left exactly as it is;
//! * a second run changes nothing (steps are idempotent).
//!
//! The registry is the same as Python's. While a file's owner is still the
//! engine, the engine migrates it first (it runs `migrate.run()` when it
//! starts); a step Rust doesn't have yet ([`Step::Engine`]) leaves an old
//! file alone instead of guessing. When a file moves to the shell its entry
//! is deleted from Python's `MIGRATIONS` and its step is ported here.
//! Rust writers always stamp `_v` ([`stamp`]).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde_json::{json, Map, Value};

use crate::meta::truthy;

pub const VERSION_KEY: &str = "_v";

pub type Data = Map<String, Value>;

/// One migration step: the file's data (without `_v`) → the next version's.
#[derive(Clone, Copy)]
pub enum Step {
    Rust(fn(Data) -> Result<Data, String>),
    /// Only Python's engine has this step (its owner today): an older file
    /// is left for the engine, which migrates it when it starts.
    Engine(&'static str),
}

pub type Steps = Vec<(u64, Step)>;

/// Keyed by the file's path relative to the data folder, with `/`. Versions
/// start at 1 and go up by one; the last is the file's current version.
pub fn registry() -> Vec<(&'static str, Steps)> {
    vec![
        ("ui-settings.json", vec![(1, Step::Rust(ui_settings_1))]),
        ("media.json", vec![(1, Step::Engine("mediadl.clean_preset"))]),
        ("queue.json", vec![(1, Step::Rust(queue_1))]),
        ("follows.json", vec![(1, Step::Rust(follows_1))]),
        // the shell's own (PLAN-1.0 A12, crate::ui_state); Python never had it
        ("ui-state.json", vec![(1, Step::Rust(ui_state_1))]),
    ]
}

// ------------------------------------------------------------------ steps

/// ui-settings.json v1: the same keys; only the version is stamped.
fn ui_settings_1(data: Data) -> Result<Data, String> {
    Ok(data)
}

/// ui-state.json v1: the first version (a file without `_v` was written before the stamp).
fn ui_state_1(data: Data) -> Result<Data, String> {
    Ok(data)
}

const QUEUE_KINDS: [&str; 4] = ["media", "expand", "convert", "wallhaven"];
const LANES: [&str; 3] = ["media", "wallhaven", "convert"];
const OLD_PAUSE_KEYS: [&str; 4] = ["paused", "scope", "reason", "paused_until"];

/// queue.json v1: the single pause of 0.13 and before becomes per-lane
/// `holds`; jobs of kinds Bakin no longer runs go.
fn queue_1(mut data: Data) -> Result<Data, String> {
    if let Some(Value::Array(items)) = data.get_mut("items") {
        items.retain(|d| d.get("kind").and_then(Value::as_str).is_some_and(|k| QUEUE_KINDS.contains(&k)));
    }
    let has_holds = data.get("holds").is_some_and(Value::is_object);
    if !has_holds && data.get("paused").is_some_and(truthy) {
        let scope = data.get("scope").and_then(Value::as_str).filter(|s| LANES.contains(s));
        let lanes: Vec<&str> = match scope {
            Some(s) => vec![s],
            None => LANES.to_vec(),
        };
        let reason = match data.get("reason") {
            Some(v) if truthy(v) => py_str(v),
            _ => String::new(),
        };
        let hold = json!({"until": data.get("paused_until").cloned().unwrap_or(Value::Null), "reason": reason});
        let holds: Data = lanes.into_iter().map(|l| (l.to_string(), hold.clone())).collect();
        data.insert("holds".into(), Value::Object(holds));
    }
    for k in OLD_PAUSE_KEYS {
        data.shift_remove(k);
    }
    Ok(data)
}

const FOLLOW_KINDS: [&str; 2] = ["media", "wallhaven"];

/// follows.json v1: follows of kinds Bakin no longer checks go.
fn follows_1(mut data: Data) -> Result<Data, String> {
    if let Some(Value::Array(follows)) = data.get_mut("follows") {
        follows.retain(|f| match f.as_object() {
            None => true,
            Some(o) => match o.get("kind") {
                None | Some(Value::Null) => true,
                Some(Value::String(k)) => FOLLOW_KINDS.contains(&k.as_str()),
                Some(_) => false,
            },
        });
    }
    Ok(data)
}

/// Python's `str(v)` for the values a JSON file can hold.
fn py_str(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Bool(b) => (if *b { "True" } else { "False" }).into(),
        Value::Null => "None".into(),
        Value::Number(n) => match n.as_i64().map(|i| i.to_string()).or_else(|| n.as_u64().map(|u| u.to_string())) {
            Some(s) => s,
            None => crate::pyjson::float_repr(n.as_f64().unwrap_or(0.0)),
        },
        other => other.to_string(),
    }
}

// ------------------------------------------------------------------ framework

pub fn target_version(rel: &str) -> u64 {
    registry().into_iter().find(|(r, _)| *r == rel).and_then(|(_, s)| s.last().map(|x| x.0)).unwrap_or(0)
}

/// `data` with the file's current version, for a writer (Rust writers always stamp).
pub fn stamp(rel: &str, mut data: Data) -> Data {
    let v = target_version(rel);
    if v > 0 {
        data.insert(VERSION_KEY.into(), json!(v));
    }
    data
}

pub fn check_registry(reg: &[(&str, Steps)]) -> Result<(), String> {
    for (rel, steps) in reg {
        let versions: Vec<u64> = steps.iter().map(|x| x.0).collect();
        if versions != (1..=versions.len() as u64).collect::<Vec<_>>() {
            return Err(format!("migrations for {rel} must be numbered 1, 2, 3…: {versions:?}"));
        }
    }
    Ok(())
}

pub fn backup_path(path: &Path, version: u64) -> PathBuf {
    let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    path.with_file_name(format!("{stem}.before-{version}.json"))
}

/// Why a file was left as it was (Python logs these).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LeftAlone {
    Unreadable,
    NotAnObject,
    BadVersion,
    Newer { file: u64, ours: u64 },
    StepFailed(String),
    EngineStep(&'static str),
    WriteFailed,
}

/// Bring one file up to date. `Ok(Some((old, new)))` if it was rewritten,
/// `Ok(None)` if there was nothing to do, `Err` if it was left alone.
pub fn migrate_file(path: &Path, steps: &[(u64, Step)]) -> Result<Option<(u64, u64)>, LeftAlone> {
    let Some(&(target, _)) = steps.last() else { return Ok(None) };
    if !path.is_file() {
        return Ok(None);
    }
    let bytes = std::fs::read(path).map_err(|_| LeftAlone::Unreadable)?;
    // encoding="utf-8-sig": a BOM is allowed
    let text = std::str::from_utf8(&bytes).map_err(|_| LeftAlone::Unreadable)?;
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let data: Value = serde_json::from_str(text).map_err(|_| LeftAlone::Unreadable)?;
    let Value::Object(data) = data else { return Err(LeftAlone::NotAnObject) };
    let old = match data.get(VERSION_KEY) {
        None => 0,
        Some(v) => v.as_u64().ok_or(LeftAlone::BadVersion)?, // bool, float, text, < 0
    };
    if old >= target {
        return if old > target { Err(LeftAlone::Newer { file: old, ours: target }) } else { Ok(None) };
    }
    let mut cur: Data = data.into_iter().filter(|(k, _)| k != VERSION_KEY).collect();
    for &(v, step) in steps {
        if v <= old {
            continue;
        }
        cur = match step {
            Step::Rust(f) => f(cur).map_err(LeftAlone::StepFailed)?,
            Step::Engine(what) => return Err(LeftAlone::EngineStep(what)),
        };
    }
    let mut out = Data::new();
    out.insert(VERSION_KEY.into(), json!(target));
    out.extend(cur.into_iter().filter(|(k, _)| k != VERSION_KEY));
    let backup = backup_path(path, old);
    if !backup.exists() {
        std::fs::copy(path, &backup).map_err(|_| LeftAlone::WriteFailed)?;
    }
    crate::write_json_atomic(path, &Value::Object(out), Some(1)).map_err(|_| LeftAlone::WriteFailed)?;
    Ok(Some((old, target)))
}

/// What one run did: the files rewritten (old, new) and the ones left alone.
#[derive(Debug, Default)]
pub struct Report {
    pub changed: BTreeMap<String, (u64, u64)>,
    pub left_alone: BTreeMap<String, LeftAlone>,
}

/// Migrate every registered file that exists under `base` (the data folder).
pub fn run(base: &Path) -> Result<Report, String> {
    run_with(base, &registry())
}

pub fn run_with(base: &Path, reg: &[(&str, Steps)]) -> Result<Report, String> {
    check_registry(reg)?;
    let mut report = Report::default();
    for (rel, steps) in reg {
        let path = rel.split('/').fold(base.to_path_buf(), |p, part| p.join(part));
        match migrate_file(&path, steps) {
            Ok(Some(r)) => {
                report.changed.insert(rel.to_string(), r);
            }
            Ok(None) => {}
            Err(why) => {
                report.left_alone.insert(rel.to_string(), why);
            }
        }
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn put(base: &Path, rel: &str, text: &str) {
        let p = base.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }

    fn get(base: &Path, rel: &str) -> Value {
        serde_json::from_slice(&std::fs::read(base.join(rel)).unwrap()).unwrap()
    }

    const OLD_QUEUE: &str = r#"{"items": [{"kind": "media", "title": "x", "mode": "download", "url": "https://soundcloud.com/a/b", "preset": "mine", "root": "D:\\Bajadas", "retry_on_partial": false}, {"kind": "retired", "title": "@someone", "mode": "download", "target": "someone"}], "paused": true, "paused_until": 5e9, "reason": "límite", "scope": "media"}"#;

    #[test]
    fn registry_is_numbered_from_one() {
        check_registry(&registry()).unwrap();
        for (rel, _) in registry() {
            assert!(target_version(rel) >= 1);
        }
    }

    #[test]
    fn nothing_to_do_without_files() {
        let t = tempfile::tempdir().unwrap();
        let r = run(t.path()).unwrap();
        assert!(r.changed.is_empty() && r.left_alone.is_empty());
    }

    #[test]
    fn queue_gets_holds_and_a_backup_once() {
        let t = tempfile::tempdir().unwrap();
        put(t.path(), "queue.json", OLD_QUEUE);
        assert_eq!(run(t.path()).unwrap().changed["queue.json"], (0, 1));
        let q = get(t.path(), "queue.json");
        assert_eq!(q["_v"], 1);
        assert_eq!(q["holds"], json!({"media": {"until": 5e9, "reason": "límite"}}));
        assert!(q.get("paused").is_none() && q.get("scope").is_none());
        assert_eq!(q["items"].as_array().unwrap().len(), 1);
        let backup = t.path().join("queue.before-0.json");
        assert_eq!(std::fs::read_to_string(&backup).unwrap(), OLD_QUEUE);
        // a writer that drops _v: stamped again, the first backup kept
        put(t.path(), "queue.json", r#"{"items": [], "holds": {}}"#);
        assert_eq!(run(t.path()).unwrap().changed["queue.json"], (0, 1));
        assert_eq!(std::fs::read_to_string(&backup).unwrap(), OLD_QUEUE);
    }

    #[test]
    fn second_run_changes_nothing() {
        let t = tempfile::tempdir().unwrap();
        put(t.path(), "queue.json", OLD_QUEUE);
        put(t.path(), "ui-settings.json", r#"{"out_dir": "D:\\Bajadas"}"#);
        run(t.path()).unwrap();
        let snap = |p: &Path| {
            let mut v: Vec<_> = std::fs::read_dir(p).unwrap().flatten().map(|e| (e.file_name(), std::fs::read(e.path()).unwrap())).collect();
            v.sort();
            v
        };
        let before = snap(t.path());
        assert!(run(t.path()).unwrap().changed.is_empty());
        assert_eq!(snap(t.path()), before);
    }

    #[test]
    fn files_it_cannot_handle_are_left_alone() {
        for content in ["{not json", "[1, 2, 3]", r#"{"_v": "one", "x": 1}"#, r#"{"_v": 7, "x": 1}"#, r#"{"_v": true}"#, r#"{"_v": 1.0}"#, r#"{"_v": -1}"#] {
            let t = tempfile::tempdir().unwrap();
            put(t.path(), "follows.json", content);
            let r = run(t.path()).unwrap();
            assert!(r.changed.is_empty(), "{content}");
            assert_eq!(std::fs::read_to_string(t.path().join("follows.json")).unwrap(), content);
            assert!(!t.path().join("follows.before-0.json").exists());
        }
    }

    #[test]
    fn an_engine_step_leaves_an_old_file_for_the_engine() {
        let t = tempfile::tempdir().unwrap();
        put(t.path(), "media.json", r#"{"presets": []}"#);
        let r = run(t.path()).unwrap();
        assert_eq!(r.left_alone["media.json"], LeftAlone::EngineStep("mediadl.clean_preset"));
        assert!(!t.path().join("media.before-0.json").exists());
        put(t.path(), "media.json", r#"{"_v": 1, "presets": []}"#); // migrated by the engine: current
        assert!(run(t.path()).unwrap().left_alone.is_empty());
    }

    fn boom(_: Data) -> Result<Data, String> {
        Err("nope".into())
    }

    #[test]
    fn a_failing_step_leaves_the_file_alone() {
        let t = tempfile::tempdir().unwrap();
        put(t.path(), "follows.json", r#"{"follows": []}"#);
        let r = run_with(t.path(), &[("follows.json", vec![(1, Step::Rust(boom))])]).unwrap();
        assert!(matches!(r.left_alone["follows.json"], LeftAlone::StepFailed(_)));
        assert_eq!(std::fs::read_to_string(t.path().join("follows.json")).unwrap(), r#"{"follows": []}"#);
    }

    fn one(mut d: Data) -> Result<Data, String> {
        d.insert("one".into(), json!(true));
        Ok(d)
    }
    fn two(mut d: Data) -> Result<Data, String> {
        let a = d["a"].as_i64().unwrap();
        d.insert("two".into(), json!(a + 1));
        Ok(d)
    }
    fn three(mut d: Data) -> Result<Data, String> {
        let two = d["two"].as_i64().unwrap();
        d.insert("three".into(), json!(two * 10));
        Ok(d)
    }

    #[test]
    fn steps_run_in_order_from_the_files_version() {
        let t = tempfile::tempdir().unwrap();
        put(t.path(), "sub/thing.json", r#"{"_v": 1, "a": 1}"#);
        let reg = [("sub/thing.json", vec![(1, Step::Rust(one)), (2, Step::Rust(two)), (3, Step::Rust(three))])];
        assert_eq!(run_with(t.path(), &reg).unwrap().changed["sub/thing.json"], (1, 3));
        assert_eq!(get(t.path(), "sub/thing.json"), json!({"_v": 3, "a": 1, "two": 2, "three": 20}));
        assert!(t.path().join("sub").join("thing.before-1.json").is_file());
    }

    #[test]
    fn bad_registry_is_refused() {
        let t = tempfile::tempdir().unwrap();
        assert!(run_with(t.path(), &[("x.json", vec![(2, Step::Rust(one))])]).is_err());
    }

    #[test]
    fn stamp_adds_the_version() {
        let d = |v: Value| v.as_object().unwrap().clone();
        assert_eq!(Value::Object(stamp("queue.json", d(json!({"items": []})))), json!({"items": [], "_v": 1}));
        assert_eq!(Value::Object(stamp("nope.json", d(json!({"a": 1})))), json!({"a": 1}));
    }
}
