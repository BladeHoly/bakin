//! Playlists, normal and smart (`bakin/music.py`, PLAN-1.0 U1b).
//!
//! Normal playlists hold library ids in order; smart ones hold rules and are filled from the
//! library each time they're opened. All of them live in `music/playlists.json`
//! (`{"playlists": [...]}`), kept as JSON objects so fields this code doesn't know (a newer
//! Bakin's, a backup's) survive a rewrite, in their order.

use std::path::{Path, PathBuf};

use serde_json::{json, Map, Value};

use super::files::{self, float, py_float, py_int, py_str};
use super::rand::Rng;
use super::text::{casefold, strip};
use super::{Song, MAX_QUEUE};

// --------------------------------------------------------------- rules

/// Rule field → the kind of value it takes (`music.FIELDS`).
pub const FIELDS: [(&str, &str); 11] = [
    ("title", "text"), ("artist", "text"), ("album", "text"), ("name", "text"),
    ("plays", "number"), ("bitrate", "number"), ("minutes", "number"),
    ("added_days", "days"), ("played_days", "days"), ("fav", "bool"), ("codec", "text"),
];
pub const SORTS: [&str; 6] = ["new", "plays", "last_played", "title", "artist", "random"];

fn kind_of(field: &str) -> Option<&'static str> {
    FIELDS.iter().find(|(f, _)| *f == field).map(|(_, k)| *k)
}

fn ops(kind: &str) -> &'static [&'static str] {
    match kind {
        "text" => &["contains", "not_contains", "is"],
        "number" => &["gte", "lte"],
        "days" => &["within", "not_within"],
        _ => &["is"],
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum RuleValue {
    Text(String),
    Num(f64),
    Bool(bool),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Rule {
    pub field: String,
    pub op: String,
    pub value: RuleValue,
}

/// A smart playlist's rules, cleaned (`clean_rules`).
#[derive(Clone, Debug, PartialEq)]
pub struct Rules {
    pub any: bool,
    pub rules: Vec<Rule>,
    pub sort: String,
    pub limit: usize,
}

impl Rules {
    /// `clean_rules(raw)`: unknown fields, wrong operators and empty values are dropped.
    pub fn clean(raw: &Value) -> Rules {
        let empty = Map::new();
        let raw = raw.as_object().unwrap_or(&empty);
        let mut rules = vec![];
        for r in raw.get("rules").and_then(Value::as_array).into_iter().flatten().take(20) {
            let Some(r) = r.as_object() else { continue };
            let Some(field) = r.get("field").and_then(Value::as_str) else { continue };
            let Some(kind) = kind_of(field) else { continue };
            let Some(op) = r.get("op").and_then(Value::as_str).filter(|o| ops(kind).contains(o)) else { continue };
            let v = r.get("value").unwrap_or(&Value::Null);
            let value = match kind {
                "text" => {
                    let s = if files::truthy(v) { py_str(v) } else { String::new() };
                    let s: String = strip(&s).chars().take(100).collect();
                    if s.is_empty() {
                        continue;
                    }
                    RuleValue::Text(s)
                }
                "bool" => RuleValue::Bool(files::truthy(v)),
                _ => match py_float(v) {
                    Some(f) => RuleValue::Num(f),
                    None => continue,
                },
            };
            rules.push(Rule { field: field.into(), op: op.into(), value });
        }
        let limit = match raw.get("limit") {
            Some(v) if files::truthy(v) => py_int(v).unwrap_or(0).clamp(0, 5000) as usize,
            _ => 0,
        };
        let sort = raw.get("sort").and_then(Value::as_str).filter(|s| SORTS.contains(s)).unwrap_or("new");
        Rules { any: raw.get("match").and_then(Value::as_str) == Some("any"), rules, sort: sort.into(), limit }
    }

    pub fn to_json(&self) -> Value {
        let rules: Vec<Value> = self
            .rules
            .iter()
            .map(|r| {
                let v = match &r.value {
                    RuleValue::Text(s) => json!(s),
                    RuleValue::Num(f) => float(*f),
                    RuleValue::Bool(b) => json!(b),
                };
                json!({"field": r.field, "op": r.op, "value": v})
            })
            .collect();
        json!({"match": if self.any { "any" } else { "all" }, "rules": rules, "sort": self.sort, "limit": self.limit})
    }
}

fn text_field<'a>(s: &'a Song, field: &str) -> &'a str {
    match field {
        "title" => &s.title,
        "artist" => &s.artist,
        "album" => &s.album,
        "name" => &s.name,
        _ => &s.codec,
    }
}

/// `_rule_ok(item, rule, now)`.
fn rule_ok(s: &Song, r: &Rule, now: f64) -> bool {
    match &r.value {
        RuleValue::Text(want) => {
            let have = text_field(s, &r.field).to_lowercase();
            let want = want.to_lowercase();
            match r.op.as_str() {
                "contains" => have.contains(&want),
                "not_contains" => !have.contains(&want),
                _ => have == want,
            }
        }
        RuleValue::Bool(b) => s.fav == *b,
        RuleValue::Num(v) if r.field.ends_with("_days") => {
            let stamp = if r.field == "added_days" { s.date } else { s.last_played };
            let recent = stamp != 0.0 && now - stamp <= v * 86400.0;
            if r.op == "within" { recent } else { !recent }
        }
        RuleValue::Num(v) => {
            let have = match r.field.as_str() {
                "plays" => s.plays as f64,
                "bitrate" => s.bitrate.unwrap_or(0.0),
                _ => s.duration.unwrap_or(0.0) / 60.0,
            };
            if r.op == "gte" { have >= *v } else { have <= *v }
        }
    }
}

/// `sort_items(items, sort, seed)`. «random» is seeded (the day) but with Rust's generator,
/// not Python's: see [`super::rand`].
pub fn sort_items(mut items: Vec<Song>, sort: &str, seed: &str) -> Vec<Song> {
    use std::cmp::Ordering;
    let cmp_f = |a: f64, b: f64| a.partial_cmp(&b).unwrap_or(Ordering::Equal);
    match sort {
        "plays" => items.sort_by(|a, b| b.plays.cmp(&a.plays).then(cmp_f(b.last_played, a.last_played))),
        "last_played" => items.sort_by(|a, b| cmp_f(b.last_played, a.last_played)),
        "title" | "artist" => {
            let key = |s: &Song| {
                let v = if sort == "title" { &s.title } else { &s.artist };
                (v.is_empty(), casefold(if v.is_empty() { &s.name } else { v }))
            };
            items.sort_by_cached_key(key);
        }
        "random" => Rng::new(seed).shuffle(&mut items),
        _ => items.sort_by(|a, b| cmp_f(b.date, a.date).then_with(|| a.rel.cmp(&b.rel))),
    }
    items
}

/// `apply_rules(items, rules, now)`: what a smart playlist holds now, sorted and limited.
pub fn apply_rules(items: &[Song], rules: &Value, now: f64) -> Vec<Song> {
    let rules = Rules::clean(rules);
    let out: Vec<Song> = items
        .iter()
        .filter(|it| {
            rules.rules.is_empty()
                || if rules.any {
                    rules.rules.iter().any(|r| rule_ok(it, r, now))
                } else {
                    rules.rules.iter().all(|r| rule_ok(it, r, now))
                }
        })
        .cloned()
        .collect();
    let mut out = sort_items(out, &rules.sort, &super::local_day(now));
    if rules.limit > 0 {
        out.truncate(rules.limit);
    }
    out
}

// --------------------------------------------------------------- the file

/// A playlist as the views use it (the JSON object stays in the file as it was).
#[derive(Clone, Debug, PartialEq)]
pub struct Playlist {
    pub id: String,
    pub name: String,
    /// "list" or "smart".
    pub kind: String,
    pub ids: Vec<String>,
    pub rules: Value,
    /// `{"folder", "mode", "remove_ok", "adopt"}` of its mirror folder, if any.
    pub mirror: Option<Map<String, Value>>,
    pub raw: Map<String, Value>,
}

impl Playlist {
    fn of(m: &Map<String, Value>) -> Playlist {
        Playlist {
            id: m.get("id").map(py_str).unwrap_or_default(),
            name: m.get("name").map(py_str).unwrap_or_default(),
            kind: m.get("kind").and_then(Value::as_str).unwrap_or("list").into(),
            ids: m.get("ids").and_then(Value::as_array).map(|a| a.iter().map(py_str).collect()).unwrap_or_default(),
            rules: m.get("rules").cloned().unwrap_or(Value::Null),
            mirror: m.get("mirror").and_then(Value::as_object).cloned(),
            raw: m.clone(),
        }
    }

    pub fn is_smart(&self) -> bool {
        self.kind == "smart"
    }
}

pub struct Playlists {
    file: PathBuf,
}

impl Playlists {
    /// `<data folder>/music/playlists.json`.
    pub fn open(data_dir: &Path) -> Playlists {
        Playlists { file: data_dir.join("music").join("playlists.json") }
    }

    /// The valid entries (dicts with an id and a name), as JSON objects.
    fn load(&self) -> Vec<Map<String, Value>> {
        files::read_dict(&self.file)
            .get("playlists")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|p| p.as_object())
            .filter(|p| p.get("id").is_some_and(files::truthy) && p.get("name").is_some_and(files::truthy))
            .cloned()
            .collect()
    }

    fn save_all(&self, items: Vec<Map<String, Value>>) -> std::io::Result<()> {
        let mut root = Map::new();
        root.insert("playlists".into(), Value::Array(items.into_iter().map(Value::Object).collect()));
        files::write_dict(&self.file, &root)
    }

    pub fn list(&self) -> Vec<Playlist> {
        self.load().iter().map(Playlist::of).collect()
    }

    pub fn get(&self, pid: &str) -> Option<Playlist> {
        self.list().into_iter().find(|p| p.id == pid)
    }

    /// `playlist_save(pid, name, kind, rules, ids)` at time `now`; a new one gets `new_id`
    /// (or a random 10-hex-digit id, like `uuid4().hex[:10]`).
    pub fn save(
        &self,
        pid: Option<&str>,
        name: &str,
        kind: &str,
        rules: Option<&Value>,
        ids: Option<&[String]>,
        now: f64,
    ) -> Result<Playlist, String> {
        let name: String = strip(name).chars().take(80).collect();
        if name.is_empty() {
            return Err("Ponle un nombre a la playlist.".into());
        }
        let mut items = self.load();
        let at = pid.and_then(|pid| items.iter().position(|p| p.get("id").map(py_str).as_deref() == Some(pid)));
        let at = match at {
            Some(i) => i,
            None => {
                let mut cur = Map::new();
                cur.insert("id".into(), json!(new_id()));
                cur.insert("kind".into(), json!(if kind == "smart" { "smart" } else { "list" }));
                cur.insert("ids".into(), json!([]));
                cur.insert("created".into(), float(now));
                items.push(cur);
                items.len() - 1
            }
        };
        let cur = &mut items[at];
        cur.insert("name".into(), json!(name));
        cur.insert("updated".into(), float(now)); // a backup's newer copy wins on import (PLAN 0.18.1)
        if cur.get("kind").and_then(Value::as_str) == Some("smart") {
            cur.insert("rules".into(), Rules::clean(rules.unwrap_or(&Value::Null)).to_json());
            cur.shift_remove("ids");
        } else if let Some(ids) = ids {
            cur.insert("ids".into(), json!(ids.iter().take(MAX_QUEUE).collect::<Vec<_>>()));
        }
        let out = Playlist::of(cur);
        self.save_all(items).map_err(|e| e.to_string())?;
        Ok(out)
    }

    fn find_list(items: &mut [Map<String, Value>], pid: &str) -> Option<usize> {
        items.iter().position(|p| {
            p.get("id").map(py_str).as_deref() == Some(pid) && p.get("kind").and_then(Value::as_str) == Some("list")
        })
    }

    /// `playlist_add(pid, ids)`: how many were new (each id once, also within this call).
    pub fn add(&self, pid: &str, ids: &[String]) -> Result<usize, String> {
        let mut items = self.load();
        let Some(at) = Self::find_list(&mut items, pid) else {
            return Err("Esa playlist ya no existe.".into());
        };
        let mut cur: Vec<String> = Playlist::of(&items[at]).ids;
        let mut have: std::collections::HashSet<String> = cur.iter().cloned().collect();
        let mut new = 0;
        for i in ids {
            if have.insert(i.clone()) {
                cur.push(i.clone());
                new += 1;
            }
        }
        cur.truncate(MAX_QUEUE);
        items[at].insert("ids".into(), json!(cur));
        self.save_all(items).map_err(|e| e.to_string())?;
        Ok(new)
    }

    /// `playlist_remove(pid, ids)`: how many went.
    pub fn remove(&self, pid: &str, ids: &[String]) -> usize {
        let mut items = self.load();
        let Some(at) = Self::find_list(&mut items, pid) else { return 0 };
        let cur = Playlist::of(&items[at]).ids;
        let drop: std::collections::HashSet<&String> = ids.iter().collect();
        let keep: Vec<&String> = cur.iter().filter(|i| !drop.contains(i)).collect();
        let gone = cur.len() - keep.len();
        items[at].insert("ids".into(), json!(keep));
        let _ = self.save_all(items);
        gone
    }

    /// `playlist_mirror(pid, conf)`: set (or with `None`, stop) its mirror folder.
    pub fn set_mirror(&self, pid: &str, conf: Option<Map<String, Value>>) -> bool {
        let mut items = self.load();
        let Some(cur) = items.iter_mut().find(|p| p.get("id").map(py_str).as_deref() == Some(pid)) else {
            return false;
        };
        match conf.filter(|c| !c.is_empty()) {
            Some(c) => {
                cur.insert("mirror".into(), Value::Object(c));
            }
            None => {
                cur.shift_remove("mirror");
            }
        }
        self.save_all(items).is_ok()
    }

    /// `playlist_delete(pid)`.
    pub fn delete(&self, pid: &str) -> bool {
        let items = self.load();
        let n = items.len();
        let keep: Vec<_> = items.into_iter().filter(|p| p.get("id").map(py_str).as_deref() != Some(pid)).collect();
        let gone = keep.len() < n;
        let _ = self.save_all(keep);
        gone
    }

    /// `rename_ids(old, new)`: a song replaced by a better copy keeps its place in playlists.
    pub fn rename_ids(&self, old_id: &str, new_id: &str) {
        let mut items = self.load();
        let mut changed = false;
        for p in items.iter_mut() {
            if p.get("kind").and_then(Value::as_str) != Some("list") {
                continue;
            }
            let ids = Playlist::of(p).ids;
            if ids.iter().any(|i| i == old_id) {
                let ids: Vec<&str> = ids.iter().map(|i| if i == old_id { new_id } else { i.as_str() }).collect();
                p.insert("ids".into(), json!(ids));
                changed = true;
            }
        }
        if changed {
            let _ = self.save_all(items);
        }
    }
}

/// Ten random hex digits (`uuid.uuid4().hex[:10]`).
fn new_id() -> String {
    use std::hash::{BuildHasher, Hasher};
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    h.write_u128(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0));
    format!("{:016x}", h.finish())[..10].to_string()
}

/// `m3u8(items)`: an .m3u8 playlist (absolute paths) other players and phones can read.
pub fn m3u8(items: &[Song]) -> String {
    let mut lines = vec!["#EXTM3U".to_string()];
    for it in items {
        let who: Vec<&str> = [it.artist.as_str(), it.title.as_str()].into_iter().filter(|x| !x.is_empty()).collect();
        let who = if who.is_empty() { it.name.clone() } else { who.join(" - ") };
        let secs = match it.duration {
            Some(d) if d != 0.0 => d.trunc() as i64,
            _ => -1,
        };
        lines.push(format!("#EXTINF:{secs},{who}"));
        lines.push(it.path.clone());
    }
    lines.join("\n") + "\n"
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub const NOW: f64 = 1_800_000_000.0;
    pub const DAY: f64 = 86400.0;

    /// `test_music_views.song(n, **kw)`.
    pub fn song(n: u32) -> Song {
        Song {
            id: format!("c|{n}.opus"),
            name: format!("{n}.opus"),
            rel: format!("{n}.opus"),
            path: format!("C:/m/{n}.opus"),
            date: NOW - n as f64 * DAY,
            title: format!("Tema {n}"),
            duration: Some(200.0),
            bitrate: Some(130.0),
            codec: "opus".into(),
            ..Song::default()
        }
    }

    fn ids(v: &[Song]) -> Vec<&str> {
        v.iter().map(|s| s.id.as_str()).collect()
    }

    // test_music_views.py::test_rules_match_all_or_any_sort_and_limit
    #[test]
    fn rules_match_all_or_any_sort_and_limit() {
        let items = vec![
            Song { artist: "Daft Punk".into(), plays: 5, last_played: NOW - DAY, ..song(1) },
            Song { artist: "Daft Punk".into(), plays: 0, ..song(2) },
            Song { artist: "Justice".into(), plays: 9, last_played: NOW - 90.0 * DAY, fav: true, ..song(3) },
            Song { artist: "Moderat".into(), duration: Some(600.0), ..song(40) },
        ];
        let rules = json!({"match": "all", "rules": [{"field": "artist", "op": "contains", "value": "daft"},
                                                     {"field": "plays", "op": "gte", "value": 1}]});
        assert_eq!(ids(&apply_rules(&items, &rules, NOW)), ["c|1.opus"]);
        let anyr = json!({"match": "any", "sort": "plays", "rules": [{"field": "fav", "op": "is", "value": true},
                                                                     {"field": "minutes", "op": "gte", "value": 8}]});
        assert_eq!(ids(&apply_rules(&items, &anyr, NOW)), ["c|3.opus", "c|40.opus"]);
        let stale = json!({"rules": [{"field": "played_days", "op": "not_within", "value": 30}], "sort": "new", "limit": 2});
        assert_eq!(ids(&apply_rules(&items, &stale, NOW)), ["c|2.opus", "c|3.opus"]);
        let added = json!({"rules": [{"field": "added_days", "op": "within", "value": 3}]});
        let got = apply_rules(&items, &added, NOW);
        let mut got = ids(&got);
        got.sort();
        assert_eq!(got, ["c|1.opus", "c|2.opus", "c|3.opus"]);
        let junk = Rules::clean(&json!({"rules": [{"field": "path", "op": "is", "value": "x"},
                                                  {"field": "plays", "op": "contains", "value": 1},
                                                  {"field": "artist", "op": "is", "value": "  "}],
                                        "limit": "lots", "sort": "nope"}));
        assert_eq!(junk.to_json(), json!({"match": "all", "rules": [], "sort": "new", "limit": 0}));
    }

    // test_music_views.py::test_playlists_crud_and_upgrade_rename
    #[test]
    fn playlists_crud_and_upgrade_rename() {
        let t = tempfile::tempdir().unwrap();
        let pls = Playlists::open(t.path());
        let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        let pl = pls.save(None, "  Viaje  ", "list", None, None, NOW).unwrap();
        assert_eq!((pl.name.as_str(), pl.ids.len()), ("Viaje", 0));
        assert_eq!(pls.add(&pl.id, &s(&["a", "b", "a"])), Ok(2));
        assert_eq!(pls.add(&pl.id, &s(&["b", "c"])), Ok(1));
        assert_eq!(pls.get(&pl.id).unwrap().ids, ["a", "b", "c"]);
        pls.rename_ids("b", "b2");
        assert_eq!(pls.get(&pl.id).unwrap().ids, ["a", "b2", "c"]);
        assert_eq!(pls.remove(&pl.id, &s(&["a", "zz"])), 1);
        let smart = pls
            .save(None, "Lo mejor", "smart", Some(&json!({"rules": [{"field": "plays", "op": "gte", "value": 3}]})), None, NOW)
            .unwrap();
        assert!(smart.is_smart());
        assert_eq!(files::json(&smart.rules["rules"][0]["value"]), "3.0");
        assert!(!smart.raw.contains_key("ids"));
        assert!(pls.add(&smart.id, &s(&["a"])).is_err()); // smart ones fill themselves
        assert!(pls.save(None, "   ", "list", None, None, NOW).is_err());
        assert!(pls.delete(&pl.id) && pls.get(&pl.id).is_none());
        assert_eq!(pls.list().iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["Lo mejor"]);
    }

    #[test]
    fn the_file_keeps_pythons_layout_and_unknown_fields() {
        let t = tempfile::tempdir().unwrap();
        let pls = Playlists::open(t.path());
        std::fs::create_dir_all(t.path().join("music")).unwrap();
        let start = r#"{"playlists": [{"id": "abc", "kind": "list", "ids": ["x"], "created": 1.5, "name": "Uno", "updated": 2.5, "extra": {"k": 1}}, {"id": "", "name": "sin id"}, {"id": "s1", "kind": "smart", "created": 1.0, "name": "Ñ", "updated": 1.0, "rules": {"match": "all", "rules": [], "sort": "new", "limit": 0}}]}"#;
        std::fs::write(t.path().join("music/playlists.json"), start).unwrap();
        pls.add("abc", &["y".to_string()]).unwrap();
        pls.set_mirror("s1", Some(json!({"folder": "E:\\auto", "mode": "copy"}).as_object().unwrap().clone()));
        let got = std::fs::read_to_string(t.path().join("music/playlists.json")).unwrap();
        // what Python writes for the same steps (invalid entries dropped, keys in place)
        assert_eq!(
            got,
            r#"{"playlists": [{"id": "abc", "kind": "list", "ids": ["x", "y"], "created": 1.5, "name": "Uno", "updated": 2.5, "extra": {"k": 1}}, {"id": "s1", "kind": "smart", "created": 1.0, "name": "Ñ", "updated": 1.0, "rules": {"match": "all", "rules": [], "sort": "new", "limit": 0}, "mirror": {"folder": "E:\\auto", "mode": "copy"}}]}"#
        );
        assert_eq!(pls.get("s1").unwrap().mirror.unwrap()["mode"], "copy");
        assert!(pls.set_mirror("s1", None));
        assert!(pls.get("s1").unwrap().mirror.is_none());
        assert!(!pls.set_mirror("nope", None));
    }

    #[test]
    fn m3u8_lines() {
        let a = Song { artist: "Él".into(), title: "Canción".into(), duration: Some(215.7), path: "C:/m/a.mp3".into(), ..song(1) };
        let b = Song { title: String::new(), duration: None, name: "b.mp3".into(), path: "C:/m/b.mp3".into(), ..song(2) };
        assert_eq!(m3u8(&[a, b]), "#EXTM3U\n#EXTINF:215,Él - Canción\nC:/m/a.mp3\n#EXTINF:-1,b.mp3\nC:/m/b.mp3\n");
    }

    #[test]
    fn sorting_by_title_puts_untitled_last_and_random_is_daily() {
        let items = vec![
            Song { title: String::new(), name: "a.opus".into(), ..song(1) },
            Song { title: "beta".into(), ..song(2) },
            Song { title: "Álamo".into(), ..song(3) },
            Song { title: "Alfa".into(), ..song(4) },
        ];
        assert_eq!(ids(&sort_items(items.clone(), "title", "")), ["c|4.opus", "c|2.opus", "c|3.opus", "c|1.opus"]);
        let r1 = sort_items(items.clone(), "random", "2027-01-01");
        assert_eq!(r1, sort_items(items.clone(), "random", "2027-01-01"));
        assert_eq!(ids(&sort_items(items, "new", "")), ["c|1.opus", "c|2.opus", "c|3.opus", "c|4.opus"]);
    }
}
