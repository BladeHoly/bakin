//! The wallpaper rotation of the native app (PLAN-1.0 β part 2; the Tauri shell's `rotation.rs`,
//! which stays until β B3): each monitor changes its background by itself, from Wallhaven's
//! folder, the favourites or any photo folder, with the window closed and nothing else awake.
//!
//! What the user wants from it, and where Bakin must not get in the way:
//! * **The desktop changes by itself with photos they like** — per monitor, at the pace they
//!   chose, in order or at random without repeats, light by day and dark at night, or following
//!   the cover playing. Settings live in `wallpapers.json`, the file Configuración › Fondos and
//!   the Tauri app already write (`{paused, monitors: {key: Rot}, shown, focus}`), read again on
//!   every tick: a change made there (or by hand) counts at once, and keys this module doesn't
//!   know are kept.
//! * **A mistake is one click away from undone**: «Siguiente fondo» skips one they don't like, and
//!   [`Rotation::back`] puts the previous one back (the history keeps 50 per monitor).
//! * **Changes from outside win, with a word**: a background put from Windows' own settings stops
//!   that monitor's rotation instead of being overwritten 30 s later (`stopped: "outside"`, and
//!   the app tells the user once); a photo deleted from Explorer is skipped; a folder that's gone
//!   or holds nothing that fits says so in [`Rotation::status`] instead of failing in silence; an
//!   unplugged monitor keeps its settings for when it's back (keys are sizes, not device ids).
//! * **A test copy never touches the desktop**: [`wallpaper::apply`] writes `wallpaper-dry.json`
//!   under `BAKIN_HOME`, and what Windows shows now is read from `wallpaper-dry-now.json` there
//!   (a test writes it to play «the user changed it from Windows»).

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::{json, Map, Value};

use crate::wallpaper::{self, Monitor};

/// How many past photos a monitor remembers (no repeats soon; «Volver al anterior»).
pub const HISTORY: usize = 50;
/// A folder is listed again after this long (a big one costs a walk).
const LIST_FOR: Duration = Duration::from_secs(600);

pub type Rgb = (u8, u8, u8);

/// Each monitor's key: its size, numbered when two share it (device ids change on reconnect).
pub fn keys(monitors: &[Monitor]) -> Vec<String> {
    let mut seen: HashMap<(i32, i32), usize> = HashMap::new();
    monitors
        .iter()
        .map(|m| {
            let n = seen.entry((m.w, m.h)).or_insert(0);
            *n += 1;
            if *n == 1 { format!("{}x{}", m.w, m.h) } else { format!("{}x{}#{}", m.w, m.h, n) }
        })
        .collect()
}

/// A photo of `w`×`h` suits a monitor: same orientation (a square one suits both).
pub fn fits(w: u32, h: u32, vertical: bool) -> bool {
    let (w, h) = (w as f64, h as f64);
    if (w - h).abs() <= w.max(h) * 0.05 {
        return true;
    }
    (h > w) == vertical
}

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
}

/// The next photo among `candidates` (sorted): in order after the last one, or at random without
/// repeating the recent ones until they run out; never the one shown now if there is another.
/// `suits` is asked lazily (it reads the file's header), so a big folder is not read whole.
pub fn pick_next(candidates: &[String], history: &[String], ordered: bool, mut suits: impl FnMut(&str) -> bool, seed: u64) -> Option<String> {
    if candidates.is_empty() {
        return None;
    }
    let current = history.last().map(String::as_str);
    if ordered {
        let start = current.and_then(|c| candidates.iter().position(|x| x == c)).map(|i| i + 1).unwrap_or(0);
        let n = candidates.len();
        return (0..n).map(|k| &candidates[(start + k) % n]).find(|p| Some(p.as_str()) != current && suits(p)).cloned();
    }
    let mut rng = Rng(seed | 1);
    let mut order: Vec<usize> = (0..candidates.len()).collect();
    for i in (1..order.len()).rev() {
        order.swap(i, (rng.next() % (i as u64 + 1)) as usize);
    }
    let recent: HashSet<&str> = history.iter().map(String::as_str).collect();
    let mut asked: HashMap<usize, bool> = HashMap::new();
    let mut ok = |i: usize| *asked.entry(i).or_insert_with(|| suits(&candidates[i]));
    if let Some(&i) = order.iter().find(|&&i| !recent.contains(candidates[i].as_str()) && ok(i)) {
        return Some(candidates[i].clone());
    }
    order.iter().find(|&&i| Some(candidates[i].as_str()) != current && ok(i)).map(|&i| candidates[i].clone())
}

fn hex_rgb(h: &str) -> Option<Rgb> {
    let h = h.trim_start_matches('#');
    if h.len() != 6 {
        return None;
    }
    let n = u32::from_str_radix(h, 16).ok()?;
    Some(((n >> 16) as u8, (n >> 8) as u8, n as u8))
}

fn lum((r, g, b): Rgb) -> f64 {
    (0.2126 * r as f64 + 0.7152 * g as f64 + 0.0722 * b as f64) / 255.0
}

fn dist2(a: Rgb, b: Rgb) -> u32 {
    let d = |x: u8, y: u8| (x as i32 - y as i32).pow(2) as u32;
    d(a.0, b.0) + d(a.1, b.1) + d(a.2, b.2)
}

/// The candidates that match the colour wishes: light or dark ones, and/or the closest to a colour
/// (the nearest fifth, at least five). Empty when none match: the caller then takes from all, so
/// a rotation never gets stuck on a wish.
pub fn prefer(candidates: &[String], color_of: impl Fn(&str) -> Option<Rgb>, light: Option<bool>, near: Option<Rgb>) -> Vec<String> {
    let mut known: Vec<(&String, Rgb)> = candidates.iter().filter_map(|p| color_of(p).map(|c| (p, c))).collect();
    if let Some(light) = light {
        known.retain(|(_, c)| (lum(*c) >= 0.5) == light);
    }
    if let Some(target) = near {
        known.sort_by_key(|(_, c)| dist2(*c, target));
        let keep = (known.len() / 5).max(5);
        known.truncate(keep);
        known.sort_by(|a, b| a.0.cmp(b.0));
    }
    known.into_iter().map(|(p, _)| p.clone()).collect()
}

/// The dominant colours the library worked out (`imageinfo.json`), by "path|size|mtime".
fn known_colors(data: &Path) -> HashMap<String, Rgb> {
    let Ok(text) = std::fs::read_to_string(data.join("imageinfo.json")) else { return HashMap::new() };
    let Ok(v) = serde_json::from_str::<Value>(&text) else { return HashMap::new() };
    let Some(items) = v.get("items").and_then(Value::as_object) else { return HashMap::new() };
    items.iter().filter_map(|(k, v)| Some((k.clone(), hex_rgb(v.get("c")?.as_str()?)?))).collect()
}

fn color_key(path: &str) -> Option<String> {
    let meta = std::fs::metadata(path).ok()?;
    let mtime = meta.modified().ok()?.duration_since(UNIX_EPOCH).ok()?.as_secs();
    Some(format!("{path}|{}|{mtime}", meta.len()))
}

/// Day for «De día claros, de noche oscuros»: 7:00 to 19:00, local time.
pub fn daytime() -> bool {
    use chrono::Timelike;
    (7..19).contains(&chrono::Local::now().hour())
}

const SKIP_DIRS: [&str; 3] = [".partial", "$recycle.bin", "system volume information"];

/// Every image under `root` (sorted), skipping hidden and system folders.
pub fn walk(root: &Path) -> Vec<String> {
    let mut out = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        for e in entries.flatten() {
            let p = e.path();
            let name = e.file_name().to_string_lossy().to_lowercase();
            if name.starts_with('.') || SKIP_DIRS.contains(&name.as_str()) {
                continue;
            }
            match e.file_type() {
                Ok(t) if t.is_dir() => stack.push(p),
                Ok(t) if t.is_file() && wallpaper::is_image(&p) => out.push(p.to_string_lossy().into_owned()),
                _ => {}
            }
        }
    }
    out.sort();
    out
}

/// A collection's root and its meta file (`.bakin-meta.json` or `library/<hash>.json`).
#[derive(Clone, Debug, PartialEq)]
pub struct MetaRef {
    pub root: String,
    pub meta: String,
}

impl MetaRef {
    fn from_json(v: &Value) -> Option<MetaRef> {
        Some(MetaRef { root: v.get("root")?.as_str()?.to_string(), meta: v.get("meta")?.as_str()?.to_string() })
    }
}

/// The favourite images of these collections (`items: {rel: {"fav": true}}`), the ones on disk.
pub fn favorites(metas: &[MetaRef]) -> Vec<String> {
    let mut out = Vec::new();
    for m in metas {
        let Ok(text) = std::fs::read_to_string(&m.meta) else { continue };
        let Ok(data) = serde_json::from_str::<Value>(&text) else { continue };
        let Some(items) = data.get("items").and_then(Value::as_object) else { continue };
        for (rel, v) in items {
            if v.get("fav").and_then(Value::as_bool) == Some(true) {
                let p = Path::new(&m.root).join(rel);
                if wallpaper::is_image(&p) && p.is_file() {
                    out.push(p.to_string_lossy().into_owned());
                }
            }
        }
    }
    out.sort();
    out
}

fn now() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0)
}

fn same_file(a: &str, b: &str) -> bool {
    a.replace('/', "\\").eq_ignore_ascii_case(&b.replace('/', "\\"))
}

/// What one tick (or «Siguiente») did.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Advance {
    /// Monitors (their keys) that got a new photo.
    pub changed: Vec<String>,
    /// Monitors whose rotation stopped because the background was changed from outside Bakin:
    /// (key, monitor number). The app tells the user, once.
    pub stopped: Vec<(String, usize)>,
}

/// The rotation: one per app, shared by the timer, the tray and Configuración.
pub struct Rotation {
    data: PathBuf,
    /// one change at a time (the timer, the tray, the window)
    busy: Mutex<()>,
    lists: Mutex<HashMap<String, (Instant, Vec<String>)>>,
    sizes: Mutex<HashMap<String, (u32, u32)>>,
    /// the collections Bakin knows (for «Favoritas» saved without its meta files)
    library: Mutex<Vec<MetaRef>>,
    /// why a monitor had nothing to show on its last turn (key → Spanish text)
    problems: Mutex<HashMap<String, String>>,
    /// (on, source) of each monitor as last seen: turning one on, or a new source, shows the
    /// first photo at once, whoever changed the file
    seen: Mutex<Option<HashMap<String, (bool, Value)>>>,
}

impl Rotation {
    pub fn new(data: &Path) -> Rotation {
        Rotation {
            data: data.to_path_buf(),
            busy: Mutex::new(()),
            lists: Mutex::default(),
            sizes: Mutex::default(),
            library: Mutex::default(),
            problems: Mutex::default(),
            seen: Mutex::new(None),
        }
    }

    fn file(&self) -> PathBuf {
        self.data.join("wallpapers.json")
    }

    /// `wallpapers.json` as an object (unknown keys kept).
    pub fn load(&self) -> Map<String, Value> {
        std::fs::read_to_string(self.file()).ok().and_then(|s| serde_json::from_str::<Value>(&s).ok()).and_then(|v| v.as_object().cloned()).unwrap_or_default()
    }

    fn save(&self, cfg: &Map<String, Value>) -> Result<(), String> {
        crate::write_text_atomic(&self.file(), &serde_json::to_string_pretty(cfg).unwrap_or_default()).map_err(|e| e.to_string())
    }

    /// The library's photo collections, for «Favoritas» (the app passes them as they change).
    pub fn set_library(&self, metas: Vec<MetaRef>) {
        *self.library.lock().unwrap() = metas;
    }

    /// Whether any monitor rotates and whether all are paused (the tray's items).
    pub fn summary(&self) -> (bool, bool) {
        let cfg = self.load();
        let any = cfg.get("monitors").and_then(Value::as_object).is_some_and(|m| m.values().any(|r| r.get("on").and_then(Value::as_bool) == Some(true)));
        (any, cfg.get("paused").and_then(Value::as_bool) == Some(true))
    }

    fn candidates(&self, src: &Value) -> Result<Vec<String>, String> {
        let kind = src.get("kind").and_then(Value::as_str).unwrap_or("favorites");
        if kind == "favorites" {
            let mut metas: Vec<MetaRef> = src.get("metas").and_then(Value::as_array).into_iter().flatten().filter_map(MetaRef::from_json).collect();
            if metas.is_empty() {
                metas = self.library.lock().unwrap().clone();
            }
            let favs = favorites(&metas);
            return if favs.is_empty() { Err("No tienes fotos favoritas todavía: marca alguna con ♥ en Imágenes.".into()) } else { Ok(favs) };
        }
        let folders: Vec<String> = src.get("folders").and_then(Value::as_array).into_iter().flatten().filter_map(|f| f.as_str().map(str::to_string)).collect();
        if !folders.is_empty() && folders.iter().all(|f| !Path::new(f).is_dir()) {
            return Err("Esa carpeta ya no está (¿se movió o se borró?). Elige otra fuente.".into());
        }
        let mut all = Vec::new();
        self.lists.lock().unwrap().retain(|_, (at, _)| at.elapsed() < LIST_FOR);
        for f in &folders {
            let mut lists = self.lists.lock().unwrap();
            match lists.get(f) {
                Some((at, list)) if at.elapsed() < LIST_FOR => all.extend(list.iter().cloned()),
                _ => {
                    let list = walk(Path::new(f));
                    all.extend(list.iter().cloned());
                    lists.insert(f.clone(), (Instant::now(), list));
                }
            }
        }
        all.sort();
        all.dedup();
        if all.is_empty() {
            return Err("Esa carpeta no tiene fotos.".into());
        }
        Ok(all)
    }

    fn size(&self, path: &str) -> Option<(u32, u32)> {
        if let Some(s) = self.sizes.lock().unwrap().get(path) {
            return Some(*s);
        }
        let s = image::image_dimensions(path).ok()?; // the header only
        let mut sizes = self.sizes.lock().unwrap();
        if sizes.len() >= 4096 {
            sizes.clear();
        }
        sizes.insert(path.to_string(), s);
        Some(s)
    }

    /// What Windows shows now on a monitor; in a test copy, what the test wrote in
    /// `wallpaper-dry-now.json` (`{"<number>": "<path>"}`), else nothing.
    fn showing(&self, m: &Monitor) -> Option<String> {
        if wallpaper::dry() || std::env::var_os("BAKIN_HOME").is_some() {
            let v: Value = serde_json::from_str(&std::fs::read_to_string(self.data.join("wallpaper-dry-now.json")).ok()?).ok()?;
            return v.get(m.number.to_string()).and_then(Value::as_str).map(str::to_string);
        }
        os::showing(&m.id)
    }

    /// Changes the monitors whose time has come (or `only` / every rotating one when `force`).
    /// `cover`: the colour of the cover playing now, for «Que siga la portada».
    pub fn advance(&self, only: Option<&str>, force: bool, cover: Option<Rgb>) -> Result<Advance, String> {
        let _one = self.busy.lock().unwrap();
        let mut cfg = self.load();
        let paused = cfg.get("paused").and_then(Value::as_bool) == Some(true);
        if paused && !force {
            return Ok(Advance::default());
        }
        let mut monitors_cfg = cfg.get("monitors").and_then(Value::as_object).cloned().unwrap_or_default();
        let on = |r: &Value| r.get("on").and_then(Value::as_bool) == Some(true);
        let flag = |r: &Value, k: &str| r.get(k).and_then(Value::as_bool) == Some(true);
        let wishes = monitors_cfg.values().any(|r| on(r) && (flag(r, "daynight") || flag(r, "cover")));
        let colors = if wishes { known_colors(&self.data) } else { HashMap::new() };
        let day = daytime();
        let monitors = wallpaper::monitors()?;
        let keys = keys(&monitors);
        let t = now();
        let mut out = Advance::default();
        let mut shown = cfg.get("shown").and_then(Value::as_object).cloned().unwrap_or_default();
        let mut dirty = false;
        for (m, key) in monitors.iter().zip(&keys) {
            if only.is_some_and(|k| k != key) {
                continue;
            }
            let Some(rot) = monitors_cfg.get_mut(key) else { continue };
            if !on(rot) {
                continue;
            }
            // the user put another background from Windows: theirs stays, the rotation stops
            if !force {
                if let (Some(applied), Some(now_file)) = (rot.get("applied").and_then(Value::as_str).map(str::to_string), self.showing(m)) {
                    let mine = rot.get("history").and_then(Value::as_array).and_then(|h| h.last()).and_then(Value::as_str).unwrap_or("");
                    // Bakin's own «Poner de fondo» (a framed copy in its cache) isn't «outside»
                    let cache = self.data.join("wallpapers").join("cache").to_string_lossy().to_lowercase().replace('/', "\\");
                    let ours = now_file.to_lowercase().replace('/', "\\").starts_with(&cache);
                    if !now_file.is_empty() && !ours && !same_file(&now_file, &applied) && !same_file(&now_file, mine) {
                        rot["on"] = json!(false);
                        rot["stopped"] = json!("outside");
                        dirty = true;
                        out.stopped.push((key.clone(), m.number));
                        continue;
                    }
                }
            }
            let every = rot.get("every_min").and_then(Value::as_u64).unwrap_or(60).max(1) as f64;
            let last_at = rot.get("last_at").and_then(Value::as_f64).unwrap_or(0.0);
            if !force && t < last_at + every * 60.0 - 1.0 {
                continue;
            }
            dirty = true;
            let source = rot.get("source").cloned().unwrap_or(Value::Null);
            let mut list = match self.candidates(&source) {
                Ok(l) => l,
                Err(why) => {
                    self.problems.lock().unwrap().insert(key.clone(), why);
                    rot["last_at"] = json!(t);
                    continue;
                }
            };
            let (daynight, wants_cover) = (flag(rot, "daynight"), flag(rot, "cover"));
            if daynight || (wants_cover && cover.is_some()) {
                let wished = prefer(&list, |p| color_key(p).and_then(|k| colors.get(&k).copied()), daynight.then_some(day), if wants_cover { cover } else { None });
                if !wished.is_empty() {
                    list = wished;
                }
            }
            let fit = rot.get("fit").and_then(Value::as_bool).unwrap_or(true);
            let ordered = rot.get("order").and_then(Value::as_str) == Some("ordered");
            let history: Vec<String> = rot.get("history").and_then(Value::as_array).into_iter().flatten().filter_map(|h| h.as_str().map(str::to_string)).collect();
            let seed = (t * 1000.0) as u64 ^ (m.number as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);
            // a photo deleted from Explorer since the folder was listed is skipped
            let pick = pick_next(&list, &history, ordered, |p| Path::new(p).is_file() && (!fit || self.size(p).is_none_or(|(w, h)| fits(w, h, m.vertical))), seed);
            rot["last_at"] = json!(t); // also with nothing to show: try again next time, not every 30 s
            let Some(path) = pick else {
                self.problems.lock().unwrap().insert(key.clone(), if fit { "Ninguna foto de esa fuente tiene la orientación de este monitor.".into() } else { "Esa fuente no tiene otra foto para mostrar.".into() });
                continue;
            };
            self.problems.lock().unwrap().remove(key);
            self.put(m, rot, &path)?;
            shown.insert(m.number.to_string(), json!(path));
            let mut h = history;
            h.push(path);
            if h.len() > HISTORY {
                h.drain(..h.len() - HISTORY);
            }
            rot["history"] = json!(h);
            out.changed.push(key.clone());
        }
        // written only when a monitor's turn came: the file is shared with Configuración
        if dirty {
            cfg.insert("monitors".into(), Value::Object(monitors_cfg));
            cfg.insert("shown".into(), Value::Object(shown));
            self.save(&cfg)?;
        }
        self.remember_seen(&cfg);
        Ok(out)
    }

    /// Shows `path` on one monitor and notes what Windows got (the framed copy), so a change made
    /// from outside can be told from ours.
    fn put(&self, m: &Monitor, rot: &mut Value, path: &str) -> Result<(), String> {
        wallpaper::apply(&self.data, &[m], path)?;
        let focus = wallpaper::focus_map(&self.data).get(&wallpaper::focus_key(path, m.w, m.h)).map(|f| (f[0], f[1])).unwrap_or((0.5, 0.5));
        let applied = wallpaper::framed(&self.data, path, m.w, m.h, focus).unwrap_or_else(|| path.to_string());
        rot["applied"] = json!(applied);
        if let Some(o) = rot.as_object_mut() {
            o.remove("stopped");
        }
        Ok(())
    }

    /// «Volver al anterior»: the photo before this one, on monitor `key` (undoes a «Siguiente»).
    pub fn back(&self, key: &str) -> Result<Option<String>, String> {
        let _one = self.busy.lock().unwrap();
        let mut cfg = self.load();
        let monitors = wallpaper::monitors()?;
        let Some((m, _)) = monitors.iter().zip(keys(&monitors)).find(|(_, k)| k == key) else {
            return Err("Ese monitor ya no está conectado.".into());
        };
        let Some(rot) = cfg.get_mut("monitors").and_then(|v| v.get_mut(key)) else { return Ok(None) };
        let mut history: Vec<String> = rot.get("history").and_then(Value::as_array).into_iter().flatten().filter_map(|h| h.as_str().map(str::to_string)).collect();
        // the one before, skipping photos that are gone
        while history.len() >= 2 {
            let prev = history[history.len() - 2].clone();
            if Path::new(&prev).is_file() {
                history.pop();
                self.put(m, rot, &prev)?;
                rot["history"] = json!(history);
                rot["last_at"] = json!(now());
                let n = m.number.to_string();
                if !cfg.get("shown").is_some_and(Value::is_object) {
                    cfg.insert("shown".into(), json!({}));
                }
                cfg["shown"][n] = json!(prev);
                self.save(&cfg)?;
                return Ok(Some(prev));
            }
            history.remove(history.len() - 2);
        }
        Ok(None)
    }

    /// Pause or resume every rotation (the tray, Configuración).
    pub fn set_paused(&self, paused: bool) -> Result<(), String> {
        let _one = self.busy.lock().unwrap();
        let mut cfg = self.load();
        cfg.insert("paused".into(), json!(paused));
        self.save(&cfg)
    }

    fn remember_seen(&self, cfg: &Map<String, Value>) {
        let now: HashMap<String, (bool, Value)> = cfg
            .get("monitors")
            .and_then(Value::as_object)
            .into_iter()
            .flatten()
            .map(|(k, r)| (k.clone(), (r.get("on").and_then(Value::as_bool) == Some(true), r.get("source").cloned().unwrap_or(Value::Null))))
            .collect();
        *self.seen.lock().unwrap() = Some(now);
    }

    /// The monitors turned on (or given a new source) since the file was last seen, whoever
    /// changed it: they show their first photo now. The first call only takes note.
    pub fn sync(&self, cover: Option<Rgb>) -> Result<Advance, String> {
        let cfg = self.load();
        let before = self.seen.lock().unwrap().clone();
        self.remember_seen(&cfg);
        let Some(before) = before else { return Ok(Advance::default()) };
        let mut out = Advance::default();
        for (k, r) in cfg.get("monitors").and_then(Value::as_object).into_iter().flatten() {
            let on = r.get("on").and_then(Value::as_bool) == Some(true);
            let src = r.get("source").cloned().unwrap_or(Value::Null);
            let restart = on && before.get(k).is_none_or(|(was_on, was_src)| !was_on || *was_src != src);
            if restart {
                let a = self.advance(Some(k), true, cover)?;
                out.changed.extend(a.changed);
            }
        }
        Ok(out)
    }

    /// For Configuración and the probe: each monitor now, its rotation and what's wrong if anything.
    pub fn status(&self) -> Value {
        let cfg = self.load();
        let monitors = wallpaper::monitors().unwrap_or_default();
        let problems = self.problems.lock().unwrap().clone();
        let rows: Vec<Value> = monitors
            .iter()
            .zip(keys(&monitors))
            .map(|(m, key)| {
                let rot = cfg.get("monitors").and_then(|v| v.get(&key)).cloned().unwrap_or(Value::Null);
                let history = rot.get("history").and_then(Value::as_array).map(Vec::len).unwrap_or(0);
                json!({
                    "number": m.number, "w": m.w, "h": m.h, "vertical": m.vertical, "key": key,
                    "on": rot.get("on").and_then(Value::as_bool).unwrap_or(false),
                    "current": rot.get("history").and_then(Value::as_array).and_then(|h| h.last()).cloned(),
                    "can_go_back": history >= 2,
                    "stopped": rot.get("stopped").cloned(),
                    "problem": problems.get(&key).map(|p| crate::i18n::tr(p).into_owned()),
                    "next_at": rot.get("last_at").and_then(Value::as_f64).map(|l| l + rot.get("every_min").and_then(Value::as_u64).unwrap_or(60) as f64 * 60.0),
                })
            })
            .collect();
        json!({ "paused": cfg.get("paused").and_then(Value::as_bool).unwrap_or(false), "monitors": rows, "dry": wallpaper::dry() || std::env::var_os("BAKIN_HOME").is_some() })
    }
}

#[cfg(windows)]
mod os {
    use windows::core::HSTRING;
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_ALL, COINIT_APARTMENTTHREADED};
    use windows::Win32::UI::Shell::{DesktopWallpaper, IDesktopWallpaper};

    /// The file Windows shows on this monitor (read only), on a thread of its own (COM, STA).
    pub fn showing(id: &str) -> Option<String> {
        let id = id.to_string();
        std::thread::spawn(move || unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let out = CoCreateInstance::<_, IDesktopWallpaper>(&DesktopWallpaper, None, CLSCTX_ALL).ok().and_then(|dw| {
                let p = dw.GetWallpaper(&HSTRING::from(id.as_str())).ok()?;
                let s = p.to_string().ok();
                CoTaskMemFree(Some(p.0 as _));
                s
            });
            CoUninitialize();
            out
        })
        .join()
        .ok()
        .flatten()
    }
}

#[cfg(not(windows))]
mod os {
    pub fn showing(_id: &str) -> Option<String> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(n: usize) -> Vec<String> {
        (0..n).map(|i| format!("f{i:02}.jpg")).collect()
    }

    #[test]
    fn in_order_it_goes_on_after_the_last_one_and_wraps() {
        let c = list(3);
        assert_eq!(pick_next(&c, &[], true, |_| true, 1).as_deref(), Some("f00.jpg"));
        assert_eq!(pick_next(&c, &["f01.jpg".into()], true, |_| true, 1).as_deref(), Some("f02.jpg"));
        assert_eq!(pick_next(&c, &["f02.jpg".into()], true, |_| true, 1).as_deref(), Some("f00.jpg"));
        assert_eq!(pick_next(&c, &["f00.jpg".into()], true, |p| p != "f01.jpg", 1).as_deref(), Some("f02.jpg"));
    }

    #[test]
    fn at_random_it_does_not_repeat_until_they_run_out() {
        let c = list(10);
        let mut history: Vec<String> = Vec::new();
        for seed in 1..=10u64 {
            let p = pick_next(&c, &history, false, |_| true, seed * 7919).unwrap();
            assert!(!history.contains(&p), "{p} repeated");
            history.push(p);
        }
        for seed in 1..50u64 {
            assert_ne!(pick_next(&c, &history, false, |_| true, seed).as_deref(), history.last().map(String::as_str));
        }
    }

    #[test]
    fn colour_wishes_and_orientation() {
        let c: Vec<String> = ["dark1", "light1", "unknown"].iter().map(|s| s.to_string()).collect();
        let col = |p: &str| match p {
            "dark1" => Some((0, 0, 0)),
            "light1" => Some((255, 255, 255)),
            _ => None,
        };
        assert_eq!(prefer(&c, col, Some(true), None), vec!["light1"]);
        assert!(prefer(&c, |_| None, Some(true), None).is_empty());
        assert!(fits(1920, 1080, false) && !fits(1920, 1080, true) && fits(1000, 1020, true));
        let m = |n, w, h| Monitor { number: n, id: String::new(), w, h, vertical: h > w };
        assert_eq!(keys(&[m(1, 1920, 1080), m(2, 1080, 1920), m(3, 1920, 1080)]), vec!["1920x1080", "1080x1920", "1920x1080#2"]);
    }

    #[test]
    fn favourites_come_from_the_meta_files() {
        let dir = tempfile::tempdir().unwrap();
        let d = dir.path();
        std::fs::create_dir_all(d.join("sub")).unwrap();
        for f in ["a.jpg", "sub/b.png", "c.jpg", "d.txt"] {
            std::fs::write(d.join(f), b"x").unwrap();
        }
        let meta = d.join("meta.json");
        std::fs::write(&meta, r#"{"items": {"a.jpg": {"fav": true}, "sub/b.png": {"fav": true}, "c.jpg": {"tags": ["x"]}, "gone.jpg": {"fav": true}}}"#).unwrap();
        let favs = favorites(&[MetaRef { root: d.to_string_lossy().into(), meta: meta.to_string_lossy().into() }]);
        assert_eq!(favs.len(), 2);
        assert_eq!(walk(d).len(), 3);
    }
}
