//! `.bakin-meta.json`, schema 1 (`bakin/library.py` `Meta`): the favourites,
//! tags and deletions of one collection, keyed by the file's `rel`.
//!
//! ```json
//! {"schema": 1, "items": {"<rel>": {"fav": true, "tags": ["…"]}},
//!  "deleted": {"<rel>": {"at": "2026-…Z", …}}}
//! ```
//!
//! Inside one of Bakin's own folders (so it travels with the downloads), or in
//! `BakinData/library/<hash>.json` for the user's own folders (Bakin never
//! writes into those). Read leniently (anything unreadable is empty), written
//! atomically and byte for byte like Python writes it.

use std::path::{Path, PathBuf};

use serde_json::{json, Map, Value};

use crate::ids::META_FILE;

pub const SCHEMA: u64 = 1;

/// Where a collection's meta lives: `md:` folders inside the folder; `dir:`
/// folders in the data folder's `library/`.
pub fn meta_path(col_id: &str, root: &Path, data_dir: &Path) -> PathBuf {
    if col_id.starts_with("dir:") {
        let hash = col_id.split_once(':').map(|x| x.1).unwrap_or(col_id);
        data_dir.join("library").join(format!("{hash}.json"))
    } else {
        root.join(META_FILE)
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Meta {
    pub path: PathBuf,
    pub items: Map<String, Value>,
    pub deleted: Map<String, Value>,
}

/// Python's truthiness, for JSON values.
pub fn truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|f| f != 0.0),
        Value::String(s) => !s.is_empty(),
        Value::Array(a) => !a.is_empty(),
        Value::Object(o) => !o.is_empty(),
    }
}

impl Meta {
    /// `Meta(col)`: what the file holds; empty if it is missing or unreadable.
    /// (`data.get("items") or {}`: a value that isn't an object counts as none.)
    pub fn load(path: &Path) -> Meta {
        let data: Value = std::fs::read(path)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or(Value::Null);
        let part = |k: &str| data.get(k).and_then(Value::as_object).cloned().unwrap_or_default();
        Meta { path: path.to_path_buf(), items: part("items"), deleted: part("deleted") }
    }

    /// The record of one file (`{}` when it has none).
    pub fn get(&self, rel: &str) -> Map<String, Value> {
        self.items.get(rel).and_then(Value::as_object).cloned().unwrap_or_default()
    }

    pub fn fav(&self, rel: &str) -> bool {
        self.get(rel).get("fav").is_some_and(truthy)
    }

    pub fn tags(&self, rel: &str) -> Vec<String> {
        match self.get(rel).get("tags") {
            Some(Value::Array(a)) => a.iter().map(|t| t.as_str().map(str::to_string).unwrap_or_else(|| t.to_string())).collect(),
            _ => Vec::new(),
        }
    }

    /// `Meta.update(rel, **kw)`: merge, then drop empty values (fav=False,
    /// tags=[]); a record left empty goes.
    pub fn update(&mut self, rel: &str, fields: Map<String, Value>) {
        let mut rec = self.get(rel);
        for (k, v) in fields {
            rec.insert(k, v);
        }
        rec.retain(|_, v| truthy(v));
        if rec.is_empty() {
            self.items.shift_remove(rel);
        } else {
            self.items.insert(rel.to_string(), Value::Object(rec));
        }
    }

    pub fn to_value(&self) -> Value {
        json!({"schema": SCHEMA, "items": self.items, "deleted": self.deleted})
    }

    /// Written atomically, like `library._atomic_json` (`indent=1`).
    pub fn save(&self) -> std::io::Result<()> {
        crate::write_json_atomic(&self.path, &self.to_value(), Some(1))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn where_it_lives() {
        let d = Path::new("D");
        assert_eq!(meta_path("md:Wallhaven", Path::new("W"), d), Path::new("W").join(".bakin-meta.json"));
        assert_eq!(meta_path("dir:abcdef012345", Path::new("X"), d), d.join("library").join("abcdef012345.json"));
    }

    #[test]
    fn update_drops_empty_values_and_save_round_trips() {
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("sub").join(".bakin-meta.json");
        let mut m = Meta::load(&p);
        assert!(m.items.is_empty() && m.deleted.is_empty());
        let fields = |v: Value| v.as_object().unwrap().clone();
        m.update("a/b.jpg", fields(json!({"fav": true, "tags": ["Cosplay", "rosa"]})));
        m.update("c.jpg", fields(json!({"fav": true})));
        m.update("c.jpg", fields(json!({"fav": false, "tags": []})));
        assert!(m.fav("a/b.jpg") && !m.fav("c.jpg") && !m.items.contains_key("c.jpg"));
        m.deleted.insert("x.jpg".into(), json!({"at": "2026-11-07T00:00:00Z"}));
        m.save().unwrap();
        let back = Meta::load(&p);
        assert_eq!(back, m);
        assert_eq!(back.tags("a/b.jpg"), ["Cosplay", "rosa"]);
        let text = std::fs::read_to_string(&p).unwrap();
        assert!(text.replace("\r\n", "\n").starts_with("{\n \"schema\": 1,\n \"items\": {\n  \"a/b.jpg\": {"));
    }

    #[test]
    fn unreadable_is_empty() {
        let t = tempfile::tempdir().unwrap();
        for bad in ["{not json", "[1, 2]", "{\"items\": [1], \"deleted\": 3}", "\u{feff}{\"items\": {\"a\": {\"fav\": true}}}"] {
            let p = t.path().join("m.json");
            std::fs::write(&p, bad).unwrap();
            let m = Meta::load(&p);
            assert!(m.items.is_empty() && m.deleted.is_empty(), "{bad}");
        }
    }
}
