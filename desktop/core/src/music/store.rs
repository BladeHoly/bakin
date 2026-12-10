//! Plays, skips, the play log and the player's state (`bakin/music.py`, PLAN-1.0 U1a).
//!
//! * `music/plays.json`: `{id: {"n": times played, "last": unix time}}`;
//! * `music/plays-log.jsonl`: one `{"id", "at"}` per play (ASCII JSON, `at` rounded to 0.1 s);
//! * `music/skips.json`: `{id: {"n", "last"}}`, songs passed over with «next» before 30 s;
//! * `music/plays-pending.jsonl`, `skips-pending.jsonl`: what the shell counted while the
//!   Python engine slept. With the core in the shell there is no one to wait for: Rust adds
//!   them up **one last time** when it opens the store, deletes them, and from then on writes
//!   `plays.json` / `skips.json` directly (RYP §7: `*-pending` se suman por última vez).
//! * `music/player.json`: the player's state, cleaned like `clean_state`.
//!
//! The store keeps `plays.json` in memory once read (as Python's `_plays` cache); callers that
//! share it across threads put the [`Store`] behind a lock, as Python's `_lock` did.

use std::path::{Path, PathBuf};

use serde_json::{json, Map, Value};

use super::files::{self, float, py_float, py_int, py_max, py_round, py_str};
use super::MAX_QUEUE;

pub const REPEAT: [&str; 3] = ["off", "all", "one"];

/// One entry of `plays.json` or `skips.json`, read the way Python reads it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Count {
    pub n: i64,
    pub last: f64,
}

impl Count {
    fn of(v: &Value) -> Count {
        Count {
            n: v.get("n").and_then(py_int).unwrap_or(0),
            last: v.get("last").and_then(py_float).unwrap_or(0.0),
        }
    }
}

pub struct Store {
    dir: PathBuf,
    plays: Option<Map<String, Value>>,
}

impl Store {
    /// The store over `<data folder>/music`.
    pub fn open(data_dir: &Path) -> Store {
        Store { dir: data_dir.join("music"), plays: None }
    }

    pub fn file(&self, name: &str) -> PathBuf {
        self.dir.join(name)
    }

    /// Forget what's cached (`reset_memory_cache`): the next read goes to the file.
    pub fn reset(&mut self) {
        self.plays = None;
    }

    // ------------------------------------------------------------- plays

    /// `plays()`: the whole `plays.json`, pending plays added once.
    pub fn plays(&mut self) -> &Map<String, Value> {
        self.loaded()
    }

    fn loaded(&mut self) -> &mut Map<String, Value> {
        if self.plays.is_none() {
            let mut data: Map<String, Value> =
                files::read_dict(&self.file("plays.json")).into_iter().filter(|(_, v)| v.is_object()).collect();
            if self.merge_pending(&mut data) {
                let _ = files::write_dict(&self.file("plays.json"), &data);
            }
            self.plays = Some(data);
        }
        self.plays.get_or_insert_with(Map::new)
    }

    /// The plays of one song.
    pub fn count(&mut self, id: &str) -> Count {
        self.plays().get(id).map(Count::of).unwrap_or_default()
    }

    /// `_merge_pending`: `plays-pending.jsonl` added to `data` (and to the log), then deleted.
    fn merge_pending(&self, data: &mut Map<String, Value>) -> bool {
        let path = self.file("plays-pending.jsonl");
        let Some(lines) = files::lines(&path) else { return false };
        let mut changed = false;
        for line in lines {
            let Some((id, at)) = pending_line(&line) else { continue };
            bump(data, &id, at);
            if at != 0.0 {
                let _ = self.log_play(&id, at);
            }
            changed = true;
        }
        let _ = std::fs::remove_file(&path);
        changed
    }

    /// `merge_pending_plays()`: drop the cache and read again (the pending file included).
    pub fn merge_pending_plays(&mut self) {
        self.plays = None;
        self.loaded();
    }

    /// `record_play(id)`: one more play at `now` (the player decides when a song counts).
    pub fn record_play(&mut self, id: &str, now: f64) -> Count {
        let data = self.loaded();
        let entry = data.entry(id.to_string()).or_insert_with(|| json!({"n": 0, "last": 0}));
        let n = entry.get("n").and_then(py_int).unwrap_or(0) + 1;
        if let Some(e) = entry.as_object_mut() {
            e.insert("n".into(), n.into());
            e.insert("last".into(), float(now));
        }
        let snapshot = data.clone();
        let _ = files::write_dict(&self.file("plays.json"), &snapshot);
        let _ = self.log_play(id, now);
        Count { n, last: now }
    }

    /// `move_plays(old, new)`: a song replaced by a better copy keeps its history.
    pub fn move_plays(&mut self, old_id: &str, new_id: &str) {
        let data = self.loaded();
        let Some(old) = data.shift_remove(old_id) else { return };
        let cur = data.entry(new_id.to_string()).or_insert_with(|| json!({"n": 0, "last": 0}));
        let n = cur.get("n").and_then(py_int).unwrap_or(0) + old.get("n").and_then(py_int).unwrap_or(0);
        let zero = json!(0);
        let last = py_max(cur.get("last").unwrap_or(&zero), old.get("last").unwrap_or(&zero));
        if let Some(c) = cur.as_object_mut() {
            c.insert("n".into(), n.into());
            c.insert("last".into(), last);
        }
        let snapshot = data.clone();
        let _ = files::write_dict(&self.file("plays.json"), &snapshot);
    }

    // ------------------------------------------------------------- log

    /// `_log_play`: one line in `plays-log.jsonl`.
    fn log_play(&self, id: &str, at: f64) -> std::io::Result<()> {
        let line = files::json_ascii(&json!({"id": id, "at": float(py_round(at, 1))}));
        files::append_line(&self.file("plays-log.jsonl"), &line)
    }

    /// `play_log(since)`: (id, unix time) of each play logged, oldest first.
    pub fn play_log(&self, since: f64) -> Vec<(String, f64)> {
        let Some(lines) = files::lines(&self.file("plays-log.jsonl")) else { return vec![] };
        lines
            .iter()
            .filter_map(|l| {
                let rec: Value = serde_json::from_str(l).ok()?;
                let at = py_float(rec.get("at")?)?;
                let id = rec.get("id")?;
                (at >= since).then(|| (py_str(id), at))
            })
            .collect()
    }

    // ------------------------------------------------------------- skips

    /// `skips()`: `skips.json` with `skips-pending.jsonl` added (once: the file goes).
    pub fn skips(&self) -> Map<String, Value> {
        let mut data: Map<String, Value> =
            files::read_dict(&self.file("skips.json")).into_iter().filter(|(_, v)| v.is_object()).collect();
        let path = self.file("skips-pending.jsonl");
        let Some(lines) = files::lines(&path) else { return data };
        for line in lines {
            if let Some((id, at)) = pending_line(&line) {
                bump(&mut data, &id, at);
            }
        }
        let _ = files::write_dict(&self.file("skips.json"), &data);
        let _ = std::fs::remove_file(&path);
        data
    }

    /// A skip the player saw, written straight to `skips.json` (the shell used to append it
    /// to `skips-pending.jsonl` for the engine).
    pub fn record_skip(&self, id: &str, at: f64) -> Count {
        let mut data = self.skips();
        let c = bump(&mut data, id, at);
        let _ = files::write_dict(&self.file("skips.json"), &data);
        c
    }

    /// `{id: n}` of the skips, what the mixes weigh.
    pub fn skip_counts(&self) -> std::collections::HashMap<String, i64> {
        self.skips().iter().map(|(k, v)| (k.clone(), Count::of(v).n)).collect()
    }

    // ------------------------------------------------------------- state

    pub fn load_state(&self) -> Map<String, Value> {
        clean_state(&Value::Object(files::read_dict(&self.file("player.json"))))
    }

    pub fn save_state(&self, raw: &Value) -> std::io::Result<Map<String, Value>> {
        let state = clean_state(raw);
        files::write_dict(&self.file("player.json"), &state)?;
        Ok(state)
    }
}

/// `{"id", "at"}` of a pending line, as Python reads it (`at` missing or empty → 0).
fn pending_line(line: &str) -> Option<(String, f64)> {
    let rec: Value = serde_json::from_str(line).ok()?;
    let id = py_str(rec.get("id")?);
    let at = match rec.get("at") {
        Some(v) if files::truthy(v) => py_float(v)?,
        _ => 0.0,
    };
    Some((id, at))
}

/// `n + 1`, `last = max(float(last), at)` (a float from then on, as in Python).
fn bump(data: &mut Map<String, Value>, id: &str, at: f64) -> Count {
    let e = data.entry(id.to_string()).or_insert_with(|| json!({"n": 0, "last": 0}));
    let c = Count::of(e);
    let n = c.n + 1;
    let last = if at > c.last { at } else { c.last };
    if let Some(m) = e.as_object_mut() {
        m.insert("n".into(), n.into());
        m.insert("last".into(), float(last));
    }
    Count { n, last }
}

/// Python's `_num(v, lo, hi, default)`: `min(hi, max(lo, float(v)))`, keeping which operand
/// won (an int bound stays an int, as in Python), or the default when `v` isn't a number.
fn num(v: Option<&Value>, lo: Value, hi: Value, default: Value) -> Value {
    let x = match v.and_then(py_float_strict) {
        Some(x) => x,
        None => return default,
    };
    let lo_f = lo.as_f64().unwrap_or(0.0);
    let hi_f = hi.as_f64().unwrap_or(0.0);
    let after_max = if x > lo_f { float(x) } else { lo };
    let am = after_max.as_f64().unwrap_or(0.0);
    if am < hi_f { after_max } else { hi }
}

/// `float(v)` accepting what Python's float() accepts (not None, lists or dicts).
fn py_float_strict(v: &Value) -> Option<f64> {
    py_float(v)
}

/// `clean_state(raw)`: the player's state with every field checked.
pub fn clean_state(raw: &Value) -> Map<String, Value> {
    let empty = Map::new();
    let raw = raw.as_object().unwrap_or(&empty);
    let ids: Vec<String> = raw
        .get("ids")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(|i| i.as_str().filter(|s| !s.is_empty()).map(str::to_string)).take(MAX_QUEUE).collect())
        .unwrap_or_default();
    let order = match raw.get("order").and_then(Value::as_array) {
        Some(o) if is_permutation(o, ids.len()) => Value::Array(o.clone()),
        _ => Value::Array((0..ids.len()).map(|i| json!(i)).collect()),
    };
    let last = ids.len().saturating_sub(1);
    let pos = num(raw.get("pos"), json!(0), json!(last), json!(0));
    let pos = py_int(&pos).unwrap_or(0);
    let repeat = raw.get("repeat").and_then(Value::as_str).filter(|r| REPEAT.contains(r)).unwrap_or("off");
    let crossfade = py_int(&num(raw.get("crossfade"), json!(0), json!(12), json!(0))).unwrap_or(0);
    let source = match raw.get("source") {
        Some(v) if files::truthy(v) => py_str(v),
        _ => String::new(),
    };
    let mut out = Map::new();
    out.insert("ids".into(), json!(ids));
    out.insert("order".into(), order);
    out.insert("pos".into(), json!(pos));
    out.insert("time".into(), num(raw.get("time"), json!(0), json!(24 * 3600), json!(0)));
    out.insert("shuffle".into(), json!(raw.get("shuffle").is_some_and(files::truthy)));
    out.insert("repeat".into(), json!(repeat));
    out.insert("volume".into(), num(raw.get("volume"), json!(0), json!(1), json!(0.8)));
    out.insert("muted".into(), json!(raw.get("muted").is_some_and(files::truthy)));
    out.insert("crossfade".into(), json!(crossfade));
    out.insert("speed".into(), num(raw.get("speed"), json!(0.5), json!(2), json!(1)));
    out.insert("source".into(), json!(source.chars().take(120).collect::<String>()));
    out
}

/// `sorted(order) == list(range(n))`.
fn is_permutation(order: &[Value], n: usize) -> bool {
    if order.len() != n {
        return false;
    }
    let mut seen = vec![false; n];
    for v in order {
        let Some(f) = v.as_f64() else { return false };
        if f.fract() != 0.0 || f < 0.0 || f as usize >= n || seen[f as usize] {
            return false;
        }
        seen[f as usize] = true;
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store() -> (tempfile::TempDir, Store) {
        let t = tempfile::tempdir().unwrap();
        let s = Store::open(t.path());
        (t, s)
    }

    // test_mixes.py::test_plays_and_skips_are_logged_and_added_up
    #[test]
    fn plays_and_skips_are_logged_and_added_up() {
        let (_t, mut s) = store();
        s.record_play("a", 1_800_000_000.0);
        s.record_play("a", 1_800_000_001.0);
        assert_eq!(s.play_log(0.0).iter().map(|(i, _)| i.as_str()).collect::<Vec<_>>(), ["a", "a"]);
        let pending = s.file("skips-pending.jsonl");
        let line = r#"{"id": "b", "at": 5}"#;
        std::fs::write(&pending, [line, line, line].join("\n")).unwrap();
        assert_eq!(Count::of(&s.skips()["b"]).n, 3);
        assert!(!pending.exists());
        assert_eq!(Count::of(&s.skips()["b"]).n, 3); // added once
    }

    // test_service.py::test_plays_counted_while_the_engine_slept_are_merged
    #[test]
    fn pending_plays_are_merged_once() {
        let (_t, mut s) = store();
        let p = s.file("plays-pending.jsonl");
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, "{\"id\": \"s1\", \"at\": 100}\n{\"id\": \"s1\", \"at\": 200}\nnot json\n{\"id\": \"s2\", \"at\": 50}\n").unwrap();
        s.merge_pending_plays();
        assert_eq!(s.plays()["s1"], json!({"n": 2, "last": 200.0}));
        assert_eq!(Count::of(&s.plays()["s2"]).n, 1);
        assert!(!p.exists());
        let on_disk: Value = serde_json::from_slice(&std::fs::read(s.file("plays.json")).unwrap()).unwrap();
        assert_eq!(on_disk["s1"]["n"], 2);
        assert_eq!(s.play_log(0.0).len(), 3); // logged too
    }

    // test_player.py::test_player_state_is_cleaned_and_kept
    #[test]
    fn player_state_is_cleaned_and_kept() {
        let (_t, s) = store();
        let st = s
            .save_state(&json!({"ids": ["a|1", "a|2", "a|3", 7], "order": [2, 0, 1], "pos": 9, "time": -4,
                                "volume": 3, "repeat": "loop", "speed": 9, "crossfade": 40, "shuffle": 1}))
            .unwrap();
        assert_eq!(st["ids"], json!(["a|1", "a|2", "a|3"]));
        assert_eq!(st["order"], json!([2, 0, 1]));
        let got = [&st["pos"], &st["time"], &st["volume"], &st["repeat"], &st["speed"], &st["crossfade"], &st["shuffle"]];
        assert_eq!(got, [&json!(2), &json!(0), &json!(1), &json!("off"), &json!(2), &json!(12), &json!(true)]);
        assert_eq!(s.load_state(), st);
        assert_eq!(clean_state(&json!({"ids": ["x", "y"], "order": [0, 0]}))["order"], json!([0, 1])); // rebuilt
        assert_eq!(s.load_state(), st);
    }

    // test_player.py::test_plays_are_counted_and_follow_an_upgrade (the plays part)
    #[test]
    fn plays_follow_an_upgrade() {
        let (t, mut s) = store();
        assert_eq!(s.record_play("c|Tres.mp3", 10.0).n, 1);
        assert_eq!(s.record_play("c|Tres.mp3", 20.0).n, 2);
        s.move_plays("c|Tres.mp3", "c|Tres.opus");
        s.reset();
        let plays: Value = serde_json::from_slice(&std::fs::read(t.path().join("music/plays.json")).unwrap()).unwrap();
        assert!(plays.get("c|Tres.mp3").is_none());
        assert_eq!(plays["c|Tres.opus"]["n"], 2);
        s.move_plays("gone", "c|Tres.opus"); // nothing to move
        assert_eq!(s.count("c|Tres.opus"), Count { n: 2, last: 20.0 });
    }

    #[test]
    fn state_defaults_and_python_number_types() {
        let st = clean_state(&json!(null));
        assert_eq!(
            files::json(&Value::Object(st)),
            r#"{"ids": [], "order": [], "pos": 0, "time": 0, "shuffle": false, "repeat": "off", "volume": 0.8, "muted": false, "crossfade": 0, "speed": 1, "source": ""}"#
        );
        let st = clean_state(&json!({"ids": ["a"], "time": 12.5, "volume": "0.5", "speed": 0.25, "source": "Mix del día"}));
        assert_eq!((&st["time"], &st["volume"], &st["speed"], &st["source"]), (&json!(12.5), &json!(0.5), &json!(0.5), &json!("Mix del día")));
    }

    #[test]
    fn a_skip_from_the_player_is_written_directly() {
        let (_t, s) = store();
        assert_eq!(s.record_skip("x", 7.0), Count { n: 1, last: 7.0 });
        assert_eq!(s.record_skip("x", 3.0), Count { n: 2, last: 7.0 });
        assert_eq!(s.skip_counts()["x"], 2);
    }
}
