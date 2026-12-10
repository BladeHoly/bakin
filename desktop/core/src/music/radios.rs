//! The radios the user made and when each mix was last opened (QA C1021–C1022, 2026-12-09).
//!
//! «Radio desde este tema» used to open a list that went away when you left it, and Mixes
//! showed only Bakin's own mixes, so a radio you made never showed there («la sección está
//! llena»). Now a radio is kept here and is a mix like the others, and every mix remembers
//! when it was last opened: the sidebar puts the newest first (a radio just made is always on
//! top) and folds the rest under «Ver todos (N)».
//!
//! `<data folder>/music/radios.json`: `{"radios": [{"seed", "name", "at"}], "used": {mix id: at}}`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde_json::{json, Map, Value};

use super::files;

/// A saved radio's mix id: this and its first song's id.
pub const PREFIX: &str = "song-radio:";
/// Radios kept: past this, the one opened longest ago goes (never the one just made).
pub const MAX_RADIOS: usize = 60;

#[derive(Clone, Debug, PartialEq)]
pub struct SavedRadio {
    /// The song it starts from.
    pub seed: String,
    pub name: String,
    /// When it was made (unix seconds).
    pub at: f64,
}

impl SavedRadio {
    pub fn id(&self) -> String {
        format!("{PREFIX}{}", self.seed)
    }
}

pub struct Radios {
    file: PathBuf,
}

impl Radios {
    pub fn open(data_dir: &Path) -> Radios {
        Radios { file: data_dir.join("music").join("radios.json") }
    }

    fn load(&self) -> (Vec<SavedRadio>, HashMap<String, f64>) {
        let d = files::read_dict(&self.file);
        let radios = d
            .get("radios")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|r| {
                let seed = r.get("seed").and_then(Value::as_str).filter(|s| !s.is_empty())?.to_string();
                let name = r.get("name").and_then(Value::as_str).unwrap_or("").to_string();
                Some(SavedRadio { seed, name, at: r.get("at").and_then(Value::as_f64).unwrap_or(0.0) })
            })
            .collect();
        let used = d.get("used").and_then(Value::as_object).map(|m| m.iter().filter_map(|(k, v)| Some((k.clone(), v.as_f64()?))).collect()).unwrap_or_default();
        (radios, used)
    }

    fn save(&self, radios: &[SavedRadio], used: &HashMap<String, f64>) -> std::io::Result<()> {
        let mut root = Map::new();
        root.insert("radios".into(), Value::Array(radios.iter().map(|r| json!({"seed": r.seed, "name": r.name, "at": r.at})).collect()));
        let mut u: Vec<(&String, &f64)> = used.iter().collect();
        u.sort_by(|a, b| a.0.cmp(b.0));
        root.insert("used".into(), Value::Object(u.into_iter().map(|(k, v)| (k.clone(), json!(v))).collect()));
        files::write_dict(&self.file, &root)
    }

    /// The saved radios, newest first.
    pub fn list(&self) -> Vec<SavedRadio> {
        let (mut r, _) = self.load();
        r.sort_by(|a, b| b.at.total_cmp(&a.at));
        r
    }

    /// When each mix was last opened.
    pub fn used(&self) -> HashMap<String, f64> {
        self.load().1
    }

    /// A radio from this song (made again if it was there: it goes back on top). Its mix id.
    pub fn save_radio(&self, seed: &str, name: &str, now: f64) -> std::io::Result<String> {
        let (mut radios, mut used) = self.load();
        radios.retain(|r| r.seed != seed);
        let r = SavedRadio { seed: seed.to_string(), name: name.to_string(), at: now };
        let id = r.id();
        radios.push(r);
        used.insert(id.clone(), now);
        if radios.len() > MAX_RADIOS {
            let last = |r: &SavedRadio| used.get(&r.id()).copied().unwrap_or(r.at).max(r.at);
            radios.sort_by(|a, b| last(b).total_cmp(&last(a)));
            for gone in radios.split_off(MAX_RADIOS) {
                used.remove(&gone.id());
            }
        }
        self.save(&radios, &used)?;
        Ok(id)
    }

    /// «Quitar de Mixes»: true if it was there.
    pub fn remove(&self, id: &str) -> bool {
        let (mut radios, mut used) = self.load();
        let before = radios.len();
        radios.retain(|r| r.id() != id);
        used.remove(id);
        before != radios.len() && self.save(&radios, &used).is_ok()
    }

    /// A mix was opened now.
    pub fn touch(&self, id: &str, now: f64) {
        if id.is_empty() {
            return;
        }
        let (radios, mut used) = self.load();
        used.insert(id.to_string(), now);
        let _ = self.save(&radios, &used);
    }
}

/// The mixes in the sidebar's order: the one opened (or made) last first; those never opened
/// keep their order after them.
pub fn order<T>(mixes: &mut [T], id: impl Fn(&T) -> &str, used: &HashMap<String, f64>) {
    mixes.sort_by(|a, b| {
        let (x, y) = (used.get(id(a)).copied().unwrap_or(0.0), used.get(id(b)).copied().unwrap_or(0.0));
        y.total_cmp(&x)
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_radio_made_is_kept_on_top_and_can_go() {
        let t = tempfile::tempdir().unwrap();
        let r = Radios::open(t.path());
        assert!(r.list().is_empty());
        let a = r.save_radio("md:M|a.opus", "Radio de «A»", 100.0).unwrap();
        let b = r.save_radio("md:M|b.opus", "Radio de «B»", 200.0).unwrap();
        assert_eq!(a, "song-radio:md:M|a.opus");
        assert_eq!(r.list().iter().map(|x| x.name.as_str()).collect::<Vec<_>>(), ["Radio de «B»", "Radio de «A»"]);
        // made again: on top again, not twice
        r.save_radio("md:M|a.opus", "Radio de «A»", 300.0).unwrap();
        assert_eq!(r.list().len(), 2);
        assert_eq!(r.list()[0].seed, "md:M|a.opus");
        // the order: last opened first, the ones never opened after, in their order
        r.touch("daily", 250.0);
        let mut ids = vec!["daily".to_string(), "forgotten".into(), b.clone(), a.clone(), "calm".into()];
        order(&mut ids, |s| s.as_str(), &r.used());
        assert_eq!(ids, [a.clone(), "daily".into(), b.clone(), "forgotten".into(), "calm".into()]);
        assert!(r.remove(&b));
        assert!(!r.remove(&b));
        assert_eq!(r.list().len(), 1);
        assert!(!r.used().contains_key(&b));
    }

    #[test]
    fn past_the_cap_the_one_opened_longest_ago_goes() {
        let t = tempfile::tempdir().unwrap();
        let r = Radios::open(t.path());
        for n in 0..MAX_RADIOS {
            r.save_radio(&format!("s{n}"), "x", n as f64).unwrap();
        }
        r.touch("song-radio:s0", 1000.0);
        let new = r.save_radio("nuevo", "x", 2000.0).unwrap();
        let ids: Vec<String> = r.list().iter().map(SavedRadio::id).collect();
        assert_eq!(ids.len(), MAX_RADIOS);
        assert!(ids.contains(&new) && ids.contains(&"song-radio:s0".to_string()));
        assert!(!ids.contains(&"song-radio:s1".to_string()));
    }
}
