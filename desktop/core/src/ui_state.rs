//! `ui-state.json` (PLAN-1.0 A12): the window's own preferences, which the web UI
//! keeps in the WebView's `localStorage` today (PAR §27.10). The shell is the file's
//! only writer (RYP §7); `_v` 1, registered in [`crate::migrate`].
//!
//! ```json
//! {"_v": 1, "values": {"view": "music", "skip": "10", "wh.sort": "toplist"}, "web_import": 1762500000}
//! ```
//!
//! * `values`: the `localStorage` keys without their `bakin.` prefix, each a string as
//!   the page stored it (the native window reads them with the page's own defaults).
//! * `web_import`: when the current (web) app last handed its values over (seconds).
//!
//! Until the native window exists, the web UI hands its values over now and then and on
//! closing ([`UiState::import_web`], the shell's `ui_state_import` command): only the
//! keys in [`WEB_KEYS`], only strings, each at most [`MAX_VALUE_LEN`]. So the user's
//! preferences come along when the 1.0 replaces the WebView.
//!
//! Writing is atomic (a temporary file, then a rename) and skipped when nothing changed;
//! [`Store`] adds a debounce for a UI that changes values often. A file from a newer Bakin
//! (`_v` > 1) is read but never overwritten.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use serde_json::{json, Map, Value};

pub const FILE: &str = "ui-state.json";
pub const VERSION: u64 = 1;
/// Every `localStorage` key the web UI uses (app.js, mini.js, i18n.js), and nothing else.
pub const WEB_KEYS: [&str; 25] = [
    "bakin.view",
    "bakin.tabs",
    "bakin.side",
    "bakin.hub",
    "bakin.recent",
    "bakin.background",
    "bakin.notify",
    "bakin.clipboard",
    "bakin.bg.tint",
    "bakin.smooth",
    "bakin.skip",
    "bakin.compact",
    "bakin.lock",
    "bakin.seenVersion",
    "bakin.ly-asked",
    "bakin.lang",
    "bakin.wh.sort",
    "bakin.wh.for",
    "bakin.wh.sketchy",
    "bakin.wh.cats",
    "bakin.wh.q",
    "bakin.wh.filters",
    "bakin.mini.layer",
    "bakin.mini.dim",
    "bakin.mini.through-told",
];
/// A value longer than this isn't a preference: it is skipped.
pub const MAX_VALUE_LEN: usize = 16 * 1024;
const PREFIX: &str = "bakin.";

pub fn path(data_dir: &Path) -> PathBuf {
    data_dir.join(FILE)
}

/// What the file holds.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct UiState {
    values: Map<String, Value>,
    web_import: Option<u64>,
    /// The file is from a newer Bakin: read, never written.
    newer: bool,
}

/// What [`UiState::import_web`] took and left.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Imported {
    pub taken: usize,
    /// Keys that aren't the web UI's, or values that aren't short strings.
    pub refused: usize,
}

impl UiState {
    /// The file as it is; an unreadable or missing file is an empty state.
    pub fn load(path: &Path) -> UiState {
        let Ok(bytes) = std::fs::read(path) else { return UiState::default() };
        let text = String::from_utf8_lossy(&bytes);
        let Ok(Value::Object(data)) = serde_json::from_str::<Value>(text.trim_start_matches('\u{feff}')) else {
            return UiState::default();
        };
        let version = data.get(crate::migrate::VERSION_KEY).and_then(Value::as_u64).unwrap_or(0);
        let values = match data.get("values") {
            Some(Value::Object(m)) => m.iter().filter(|(_, v)| v.is_string()).map(|(k, v)| (k.clone(), v.clone())).collect(),
            _ => Map::new(),
        };
        UiState { values, web_import: data.get("web_import").and_then(Value::as_u64), newer: version > VERSION }
    }

    pub fn get(&self, key: &str) -> Option<&str> {
        self.values.get(key).and_then(Value::as_str)
    }

    pub fn set(&mut self, key: &str, value: &str) {
        self.values.insert(key.to_string(), Value::String(value.to_string()));
    }

    pub fn remove(&mut self, key: &str) {
        self.values.shift_remove(key);
    }

    pub fn values(&self) -> &Map<String, Value> {
        &self.values
    }

    pub fn web_import(&self) -> Option<u64> {
        self.web_import
    }

    pub fn is_newer(&self) -> bool {
        self.newer
    }

    /// Take the web UI's `localStorage` values (`{"bakin.view": "music", …}`): the
    /// snapshot is the whole truth for the web keys (a key it doesn't carry was removed
    /// from the page's storage). Anything not in [`WEB_KEYS`], or not a string of at
    /// most [`MAX_VALUE_LEN`] bytes, is left out.
    pub fn import_web(&mut self, snapshot: &Map<String, Value>, now: u64) -> Imported {
        let mut r = Imported::default();
        let mut taken = Map::new();
        for (k, v) in snapshot {
            match v.as_str() {
                Some(s) if WEB_KEYS.contains(&k.as_str()) && s.len() <= MAX_VALUE_LEN => {
                    taken.insert(k[PREFIX.len()..].to_string(), Value::String(s.to_string()));
                }
                _ => r.refused += 1,
            }
        }
        for k in WEB_KEYS {
            let short = &k[PREFIX.len()..];
            match taken.shift_remove(short) {
                Some(v) => {
                    self.values.insert(short.to_string(), v);
                    r.taken += 1;
                }
                None => {
                    self.values.shift_remove(short);
                }
            }
        }
        self.web_import = Some(now);
        r
    }

    pub fn to_json(&self) -> Value {
        let mut out = Map::new();
        out.insert(crate::migrate::VERSION_KEY.into(), json!(VERSION));
        out.insert("values".into(), Value::Object(self.values.clone()));
        if let Some(t) = self.web_import {
            out.insert("web_import".into(), json!(t));
        }
        Value::Object(out)
    }

    /// Write the file atomically if it would change. `Ok(false)`: nothing written
    /// (the same content, or a newer Bakin's file).
    pub fn save(&self, path: &Path) -> std::io::Result<bool> {
        if self.newer || UiState::load(path).is_newer() {
            return Ok(false);
        }
        let on_disk = UiState::load(path);
        if on_disk.values == self.values && on_disk.web_import == self.web_import && path.is_file() {
            return Ok(false);
        }
        crate::write_json_atomic(path, &self.to_json(), Some(1))?;
        Ok(true)
    }
}

/// Seconds since 1970.
pub fn now_secs() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// The shell's `ui_state_import`: merge the web UI's snapshot into the file.
pub fn import_web(data_dir: &Path, snapshot: &Map<String, Value>) -> std::io::Result<Imported> {
    let p = path(data_dir);
    let mut st = UiState::load(&p);
    let r = st.import_web(snapshot, now_secs());
    st.save(&p)?;
    Ok(r)
}

// ------------------------------------------------------------------ debounced store

struct Shared {
    state: UiState,
    /// When the last unsaved change happened.
    dirty_since: Option<Instant>,
    stop: bool,
}

/// The native window's handle on the file: reads are from memory; a change is written
/// `delay` after the last one (one write for a burst of changes), and on [`Store::flush`]
/// or drop.
pub struct Store {
    path: PathBuf,
    shared: Arc<(Mutex<Shared>, Condvar)>,
    writer: Option<std::thread::JoinHandle<()>>,
}

impl Store {
    pub fn open(data_dir: &Path, delay: Duration) -> Store {
        let path = path(data_dir);
        let shared = Arc::new((Mutex::new(Shared { state: UiState::load(&path), dirty_since: None, stop: false }), Condvar::new()));
        let (s, p) = (shared.clone(), path.clone());
        let writer = std::thread::Builder::new()
            .name("bakin-ui-state".into())
            .spawn(move || {
                let (m, cv) = &*s;
                let mut g = m.lock().unwrap();
                loop {
                    match g.dirty_since {
                        Some(t) if t.elapsed() >= delay => {
                            let snapshot = g.state.clone();
                            g.dirty_since = None;
                            drop(g);
                            let _ = snapshot.save(&p);
                            g = m.lock().unwrap();
                        }
                        Some(t) => g = cv.wait_timeout(g, delay - t.elapsed()).unwrap().0,
                        None if g.stop => return,
                        None => g = cv.wait(g).unwrap(),
                    }
                }
            })
            .ok();
        Store { path, shared, writer }
    }

    pub fn get(&self, key: &str) -> Option<String> {
        self.shared.0.lock().unwrap().state.get(key).map(str::to_string)
    }

    pub fn set(&self, key: &str, value: &str) {
        self.change(|s| s.set(key, value));
    }

    pub fn remove(&self, key: &str) {
        self.change(|s| s.remove(key));
    }

    fn change(&self, f: impl FnOnce(&mut UiState)) {
        let (m, cv) = &*self.shared;
        let mut g = m.lock().unwrap();
        f(&mut g.state);
        g.dirty_since = Some(Instant::now());
        cv.notify_all();
    }

    /// Write now what is pending (closing the window, quitting).
    pub fn flush(&self) -> std::io::Result<bool> {
        let (m, _) = &*self.shared;
        let mut g = m.lock().unwrap();
        if g.dirty_since.take().is_none() {
            return Ok(false);
        }
        g.state.save(&self.path)
    }
}

impl Drop for Store {
    fn drop(&mut self) {
        let _ = self.flush();
        {
            let (m, cv) = &*self.shared;
            m.lock().unwrap().stop = true;
            cv.notify_all();
        }
        if let Some(w) = self.writer.take() {
            let _ = w.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snap(pairs: &[(&str, Value)]) -> Map<String, Value> {
        pairs.iter().map(|(k, v)| (k.to_string(), v.clone())).collect()
    }

    // (`WEB_KEYS` was checked against the web pages' own bakin.* keys, PAR §27.10, until β B3
    // removed the pages: the list is now frozen as the 0.24 left it, the values a 0.24 hands over.)

    #[test]
    fn importing_takes_only_the_web_keys_as_short_strings() {
        let t = tempfile::tempdir().unwrap();
        let s = snap(&[
            ("bakin.view", json!("music")),
            ("bakin.wh.q", json!("montañas ñ")),
            ("bakin.skip", json!("10")),
            ("bakin.cookies", json!("SID=secret")), // not ours: never stored
            ("token", json!("x")),
            ("bakin.lang", json!(5)),                      // not a string
            ("bakin.recent", json!("x".repeat(MAX_VALUE_LEN + 1))), // too long
        ]);
        let r = import_web(t.path(), &s).unwrap();
        assert_eq!(r, Imported { taken: 3, refused: 4 });
        let text = std::fs::read_to_string(path(t.path())).unwrap();
        assert!(!text.contains("secret") && !text.contains("token") && !text.contains("cookies"));
        let st = UiState::load(&path(t.path()));
        assert_eq!(st.get("view"), Some("music"));
        assert_eq!(st.get("wh.q"), Some("montañas ñ"));
        assert_eq!(st.get("lang"), None);
        assert!(st.web_import().is_some());
        let v: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(v["_v"], 1);
        assert_eq!(v.as_object().unwrap().keys().next().unwrap(), "_v");
    }

    #[test]
    fn the_snapshot_is_the_whole_truth_and_an_unchanged_one_writes_nothing() {
        let t = tempfile::tempdir().unwrap();
        let p = path(t.path());
        let mut st = UiState::default();
        st.import_web(&snap(&[("bakin.view", json!("music")), ("bakin.side", json!("0"))]), 100);
        assert!(st.save(&p).unwrap());
        assert!(!st.save(&p).unwrap()); // same content: no write
        st.import_web(&snap(&[("bakin.view", json!("photos"))]), 200);
        assert!(st.save(&p).unwrap());
        let back = UiState::load(&p);
        assert_eq!((back.get("view"), back.get("side"), back.web_import()), (Some("photos"), None, Some(200)));
    }

    #[test]
    fn a_newer_bakins_file_is_read_but_never_overwritten() {
        let t = tempfile::tempdir().unwrap();
        let p = path(t.path());
        std::fs::write(&p, r#"{"_v": 7, "values": {"view": "music"}, "future": true}"#).unwrap();
        let mut st = UiState::load(&p);
        assert!(st.is_newer());
        assert_eq!(st.get("view"), Some("music"));
        st.set("view", "photos");
        assert!(!st.save(&p).unwrap());
        assert!(std::fs::read_to_string(&p).unwrap().contains("future"));
        // a broken file is an empty state (and gets replaced)
        std::fs::write(&p, b"{not json").unwrap();
        assert_eq!(UiState::load(&p), UiState::default());
    }

    #[test]
    fn the_file_is_registered_for_migrations() {
        assert_eq!(crate::migrate::target_version(FILE), VERSION);
        let t = tempfile::tempdir().unwrap();
        std::fs::write(path(t.path()), r#"{"values": {"view": "music"}}"#).unwrap();
        let r = crate::migrate::run(t.path()).unwrap();
        assert_eq!(r.changed.get(FILE), Some(&(0, 1)));
        assert_eq!(UiState::load(&path(t.path())).get("view"), Some("music"));
    }

    #[test]
    fn the_store_writes_once_after_a_burst_and_on_flush() {
        let t = tempfile::tempdir().unwrap();
        let p = path(t.path());
        let store = Store::open(t.path(), Duration::from_millis(150));
        for i in 0..20 {
            store.set("skip", &i.to_string());
        }
        assert!(!p.exists()); // not yet: debounced
        let t0 = Instant::now();
        while !p.exists() && t0.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(UiState::load(&p).get("skip"), Some("19"));
        store.set("view", "music");
        assert!(store.flush().unwrap());
        assert_eq!(UiState::load(&p).get("view"), Some("music"));
        assert!(!store.flush().unwrap()); // nothing pending
        store.set("lang", "en");
        drop(store); // drop flushes
        assert_eq!(UiState::load(&p).get("lang"), Some("en"));
        assert_eq!(Store::open(t.path(), Duration::from_secs(1)).get("view").as_deref(), Some("music"));
    }
}
