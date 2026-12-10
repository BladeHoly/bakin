//! The download queue (PLAN-1.0 α5, Q1): `bakin/service.py`'s queue in Rust, with the same
//! `queue.json` (RYP §7: one owner per file; the app writes it and the engine never opens it).
//!
//! * **Items** keep the shape `Service._serialize` writes: `kind`, `title`, `mode`, then per kind
//!   (media: `url, preset, root, retry_on_partial, replaces, counts`; expand: `url, list_preset,
//!   child_preset, root`; convert: `files, opts`; wallhaven: `job, root`). Loading drops what
//!   `_deserialize` drops (unknown kinds, conversions whose files are gone).
//! * **Lanes**: music and video, Wallhaven, conversions. A lane that waits (a hold: the daily
//!   limit, a site's 429, the user, the download hours) never holds the others; wallpapers and
//!   conversions go in ahead of the music waiting (PAR §13, C51).
//! * **Limits**: 2000 jobs (a whole library queued for better copies), 200 Wallhaven requests,
//!   200 conversions; the same link with the same preset once.
//! * `queue.json` is `json.dumps(…, ensure_ascii=False, separators=(",", ":"))` with `_v` last:
//!   a file Python saved and Rust loads and saves again is the same bytes (and the other way round).
//!
//! No threads, no clock and no engine here: the app's worker (`desktop/app/src/downloads.rs`) takes the
//! next item, hands it to the engine (`run_media`, `run_expand`, `run_wallhaven`, `run_convert`)
//! and gives the [`Outcome`] back to [`Queue::finish`]; the rules of time live in
//! [`crate::scheduler`].

use std::path::Path;

use serde_json::{json, Map, Value};

pub const QUEUE_LIMIT: usize = 2000;
pub const WALLHAVEN_LIMIT: usize = 200;
pub const LANES: [&str; 3] = ["media", "wallhaven", "convert"];

const KINDS: [&str; 4] = ["media", "expand", "convert", "wallhaven"];
pub const PAUSED_BY_USER: &str = "Pausada por ti.";
pub const SITE_SAID_STOP: &str = "El sitio pidió parar: Reanudar cuando quieras.";
pub const ENGINE_GONE: &str = "El motor de descargas se detuvo a mitad de un trabajo: Reanudar cuando quieras.";

/// The lanes a pause holds: one, "downloads" (music and wallpapers: the download hours), or all.
pub fn lanes_for(scope: &str) -> Vec<&'static str> {
    match scope {
        "downloads" => vec!["media", "wallhaven"],
        s => LANES.iter().find(|l| **l == s).map(|l| vec![*l]).unwrap_or_else(|| LANES.to_vec()),
    }
}

pub fn lane_of(kind: &str) -> &'static str {
    match kind {
        "media" | "expand" => "media",
        "wallhaven" => "wallhaven",
        _ => "convert",
    }
}

pub fn lane_name(lane: &str) -> &'static str {
    match lane {
        "media" => "Música y video",
        "wallhaven" => "Fondos de Wallhaven",
        _ => "Conversiones",
    }
}

/// Python's truth value of a JSON value.
pub fn truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|x| x != 0.0),
        Value::String(s) => !s.is_empty(),
        Value::Array(a) => !a.is_empty(),
        Value::Object(o) => !o.is_empty(),
    }
}

/// An item as `queue.json` holds it (`Service._deserialize` then `_serialize`): the keys in
/// their order, defaults filled in; None for what the engine would drop. `is_file` says whether a
/// conversion's file is still there.
pub fn canonical(d: &Value, is_file: &dyn Fn(&str) -> bool) -> Option<Map<String, Value>> {
    let d = d.as_object()?;
    let kind = d.get("kind").and_then(Value::as_str).filter(|k| KINDS.contains(k))?;
    let mut out = Map::new();
    out.insert("kind".into(), json!(kind));
    out.insert("title".into(), d.get("title").cloned().unwrap_or_else(|| json!("")));
    out.insert("mode".into(), d.get("mode").cloned().unwrap_or_else(|| json!("download")));
    let need = |k: &str| d.get(k).cloned();
    match kind {
        "media" => {
            out.insert("url".into(), need("url")?);
            out.insert("preset".into(), need("preset")?);
            out.insert("root".into(), need("root")?);
            out.insert("retry_on_partial".into(), json!(d.get("retry_on_partial").is_some_and(truthy)));
            out.insert("replaces".into(), d.get("replaces").cloned().unwrap_or(Value::Null));
            out.insert("counts".into(), d.get("counts").cloned().unwrap_or(json!(true)));
        }
        "expand" => {
            for k in ["url", "list_preset", "child_preset", "root"] {
                out.insert(k.into(), need(k)?);
            }
        }
        "convert" => {
            let files: Vec<Value> = d.get("files")?.as_array()?.iter().filter(|f| f.as_str().is_some_and(is_file)).cloned().collect();
            if files.is_empty() {
                return None;
            }
            out.insert("files".into(), Value::Array(files));
            let opts = d.get("opts").filter(|o| truthy(o)).cloned().unwrap_or_else(|| json!({"max_posts": 0}));
            out.insert("opts".into(), opts);
        }
        _ => {
            // wallhaven
            let job = d.get("job").filter(|j| j.is_object())?.clone();
            let root = d.get("root").filter(|r| truthy(r))?.clone();
            out.insert("job".into(), job);
            out.insert("root".into(), root);
        }
    }
    Some(out)
}

/// One job of the queue: an id for this session (the window removes by it) and its data.
#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub id: u64,
    pub data: Map<String, Value>,
}

impl Item {
    pub fn kind(&self) -> &str {
        self.data.get("kind").and_then(Value::as_str).unwrap_or_default()
    }

    pub fn lane(&self) -> &'static str {
        lane_of(self.kind())
    }

    /// Whether it counts for the daily limit (music and video; not «better copies»).
    pub fn counts(&self) -> bool {
        matches!(self.kind(), "media" | "expand") && self.data.get("counts").is_none_or(truthy)
    }

    fn str(&self, key: &str) -> &str {
        self.data.get(key).and_then(Value::as_str).unwrap_or_default()
    }
}

/// What a job came back with, from the engine's `run_*` answer.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Outcome {
    /// ok | error | cancelled | paused | requeue | stopped
    pub outcome: String,
    /// the site pushed back (YouTube's bot check or 429, Wallhaven's 429)
    pub blocked: bool,
    /// a private list read once: the songs to queue (their ids), with this preset
    pub children: Vec<String>,
    pub child_preset: Option<Value>,
    /// the engine stopped before answering (it died, or was killed)
    pub engine_gone: bool,
}

impl Outcome {
    pub fn named(outcome: &str) -> Outcome {
        Outcome { outcome: outcome.into(), ..Default::default() }
    }

    pub fn engine_gone() -> Outcome {
        Outcome { outcome: "error".into(), engine_gone: true, ..Default::default() }
    }

    pub fn from_value(v: &Value) -> Outcome {
        Outcome {
            outcome: v.get("outcome").and_then(Value::as_str).unwrap_or("error").to_string(),
            blocked: v.get("blocked").is_some_and(truthy),
            children: v.get("ids").and_then(Value::as_array).into_iter().flatten().filter_map(|x| x.as_str().map(String::from)).collect(),
            child_preset: v.get("child_preset").filter(|p| p.is_object()).cloned(),
            engine_gone: false,
        }
    }
}

/// What the worker does after a job, besides the queue itself.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct After {
    /// check yt-dlp now: a newer one is what fixed YouTube's pushback every time
    pub check_ytdlp: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Queue {
    pub items: Vec<Item>,
    pub current: Option<Item>,
    /// {lane: {"until": unix time or null, "reason": text}}, in the order they were held
    pub holds: Map<String, Value>,
    pub next_id: u64,
    /// changed since it was last saved
    pub dirty: bool,
    /// Bakin is closing: what comes back from a job changes nothing
    pub closing: bool,
}

impl Queue {
    pub fn new() -> Queue {
        Queue::default()
    }

    /// An item for a test or a caller that already has the data in shape.
    pub fn item(id: u64, data: Map<String, Value>) -> Item {
        Item { id, data }
    }

    /// `queue.json` as the engine's `_restore_queue` reads it: nothing there or not JSON is an
    /// empty queue; the single pause of 0.13 and before becomes per-lane holds.
    pub fn load(path: &Path) -> Queue {
        let data = std::fs::read(path).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok()).unwrap_or(Value::Null);
        Queue::from_value(&data, &|f| Path::new(f).is_file())
    }

    pub fn from_value(data: &Value, is_file: &dyn Fn(&str) -> bool) -> Queue {
        let mut q = Queue::new();
        for d in data.get("items").and_then(Value::as_array).into_iter().flatten() {
            if let Some(m) = canonical(d, is_file) {
                q.next_id += 1;
                q.items.push(Item { id: q.next_id, data: m });
            }
        }
        if let Some(holds) = data.get("holds").and_then(Value::as_object) {
            for (lane, h) in holds {
                if LANES.contains(&lane.as_str()) && h.is_object() {
                    let reason = h.get("reason").filter(|r| truthy(r)).map(text).unwrap_or_default();
                    q.holds.insert(lane.clone(), json!({"until": h.get("until").cloned().unwrap_or(Value::Null), "reason": reason}));
                }
            }
        } else if data.get("paused").is_some_and(truthy) {
            let scope = data.get("scope").and_then(Value::as_str).unwrap_or("all");
            let lanes = if LANES.contains(&scope) { vec![scope] } else { LANES.to_vec() };
            let reason = data.get("reason").filter(|r| truthy(r)).map(text).unwrap_or_default();
            q.hold_value(&lanes, &reason, data.get("paused_until").cloned().unwrap_or(Value::Null));
        }
        q.dirty = false;
        q
    }

    /// The file's data: the running job first, then the queue, and the holds; `_v` last.
    pub fn to_value(&self) -> Value {
        let items: Vec<Value> = self.current.iter().chain(self.items.iter()).map(|i| Value::Object(i.data.clone())).collect();
        let mut data = Map::new();
        data.insert("items".into(), Value::Array(items));
        data.insert("holds".into(), Value::Object(self.holds.clone()));
        Value::Object(crate::migrate::stamp("queue.json", data))
    }

    pub fn to_text(&self) -> String {
        crate::pyjson::to_string_compact(&self.to_value())
    }

    /// Saved atomically (a temporary file, then a rename), as the engine does.
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        crate::write_text_atomic(path, &self.to_text())
    }

    // ------------------------------------------------------------------ holds

    fn hold_value(&mut self, lanes: &[&str], reason: &str, until: Value) {
        for lane in lanes {
            self.holds.insert((*lane).to_string(), json!({"until": until, "reason": reason}));
        }
        self.dirty = true;
    }

    pub fn hold(&mut self, lanes: &[&str], reason: &str, until: Option<f64>) {
        self.hold_value(lanes, reason, until.map(|t| json!(t)).unwrap_or(Value::Null));
    }

    /// `pause_queue`: "media" (YouTube's limit or pushback), "wallhaven" (its 429), "downloads"
    /// (the hours: conversions go on), anything else all of it.
    pub fn pause(&mut self, reason: &str, until: Option<f64>, scope: &str) {
        self.hold(&lanes_for(scope), reason, until);
    }

    /// «Pausar» on one lane of Descargas ("" or an unknown one: all of them).
    pub fn lane_pause(&mut self, lane: &str) {
        let lanes = if LANES.contains(&lane) { vec![lane] } else { LANES.to_vec() };
        self.hold(&lanes, PAUSED_BY_USER, None);
    }

    /// «Reanudar» on one lane (or all of them): also lifts a timed wait.
    pub fn lane_resume(&mut self, lane: &str) {
        let lanes: Vec<&str> = if LANES.contains(&lane) { vec![lane] } else { LANES.to_vec() };
        for l in lanes {
            self.holds.shift_remove(l);
        }
        self.dirty = true;
    }

    pub fn resume_all(&mut self) {
        self.holds.clear();
        self.dirty = true;
    }

    /// The holds whose reason starts so (the download hours, turned off) go; true if any did.
    pub fn lift_reason_prefix(&mut self, prefix: &str) -> bool {
        let before = self.holds.len();
        self.holds.retain(|_, h| !h.get("reason").and_then(Value::as_str).unwrap_or_default().starts_with(prefix));
        let lifted = self.holds.len() < before;
        self.dirty |= lifted;
        lifted
    }

    /// The scheduler's step: holds whose time has come are lifted; true if one was.
    pub fn lift_over(&mut self, now: f64) -> bool {
        let over: Vec<String> = self
            .holds
            .iter()
            .filter(|(_, h)| h.get("until").is_some_and(truthy) && h["until"].as_f64().is_some_and(|t| now >= t))
            .map(|(k, _)| k.clone())
            .collect();
        for lane in &over {
            self.holds.shift_remove(lane);
        }
        self.dirty |= !over.is_empty();
        !over.is_empty()
    }

    pub fn paused(&self) -> bool {
        !self.holds.is_empty()
    }

    /// The soonest timed hold, as it is in the file (a number), or null.
    pub fn paused_until_value(&self) -> Value {
        self.holds
            .values()
            .filter_map(|h| h.get("until").filter(|u| truthy(u)))
            .filter(|u| u.as_f64().is_some())
            .min_by(|a, b| a.as_f64().unwrap().total_cmp(&b.as_f64().unwrap()))
            .cloned()
            .unwrap_or(Value::Null)
    }

    pub fn paused_until(&self) -> Option<f64> {
        self.paused_until_value().as_f64()
    }

    /// Music's reason, or the first lane's.
    pub fn pause_reason(&self) -> String {
        let h = self.holds.get("media").filter(|h| truthy(h)).or_else(|| self.holds.values().next());
        h.and_then(|h| h.get("reason")).map(text).unwrap_or_default()
    }

    pub fn pause_scope(&self) -> String {
        if LANES.iter().all(|l| self.holds.contains_key(*l)) {
            return "all".into();
        }
        self.holds.keys().next().cloned().unwrap_or_else(|| "all".into())
    }

    pub fn runnable(&self, item: &Item) -> bool {
        !self.holds.contains_key(item.lane())
    }

    // ------------------------------------------------------------------ jobs

    pub fn next_index(&self) -> Option<usize> {
        self.items.iter().position(|i| self.runnable(i))
    }

    pub fn peek_next(&self) -> Option<&Item> {
        self.next_index().map(|i| &self.items[i])
    }

    /// Something could run now (or runs).
    pub fn has_work(&self) -> bool {
        self.current.is_some() || self.next_index().is_some()
    }

    fn ahead_of_music(&self) -> usize {
        self.items.iter().position(|q| matches!(q.kind(), "media" | "expand")).unwrap_or(self.items.len())
    }

    fn count(&self, kind: &str) -> usize {
        self.items.iter().filter(|q| q.kind() == kind).count()
    }

    fn all(&self) -> impl Iterator<Item = &Item> {
        self.current.iter().chain(self.items.iter())
    }

    /// Queue a job the engine prepared (`queue_take`): its place by lane, the limits and
    /// duplicates checked as `_start_media` / `_start_wallhaven` / `convert_start` do. Ok: how
    /// many jobs are ahead of it (the window says «N antes»); Err: why not, in the engine's words.
    pub fn add(&mut self, data: Map<String, Value>) -> Result<usize, String> {
        let data = canonical(&Value::Object(data), &|_| true).ok_or("Ese trabajo no es válido.")?;
        let kind = data["kind"].as_str().unwrap_or_default().to_string();
        let running = usize::from(self.current.is_some());
        match kind.as_str() {
            "media" | "expand" => {
                if kind == "media" {
                    let same = |i: &Item| {
                        i.kind() == "media"
                            && i.data.get("url") == data.get("url")
                            && ["id", "mode", "audio_format"].iter().all(|k| i.data["preset"].get(*k) == data["preset"].get(*k))
                    };
                    if self.all().any(same) {
                        return Err("Ese enlace ya está en la cola con ese preset.".into());
                    }
                    if self.items.len() >= QUEUE_LIMIT {
                        return Err(format!("La cola ya tiene {QUEUE_LIMIT} trabajos."));
                    }
                }
                self.next_id += 1;
                self.items.push(Item { id: self.next_id, data });
                self.dirty = true;
                Ok(self.items.len() - usize::from(!(self.current.is_some() || self.paused())))
            }
            _ => {
                let (limit_msg, dup) = if kind == "wallhaven" {
                    (format!("Ya hay {WALLHAVEN_LIMIT} pedidos de Wallhaven en la cola."), true)
                } else {
                    (format!("Ya hay {WALLHAVEN_LIMIT} conversiones en la cola."), false)
                };
                if self.count(&kind) >= WALLHAVEN_LIMIT {
                    return Err(limit_msg);
                }
                if dup && self.all().any(|i| i.kind() == "wallhaven" && i.data.get("job") == data.get("job")) {
                    return Err("Eso ya está en la cola.".into());
                }
                let ahead = self.ahead_of_music();
                self.next_id += 1;
                let item = Item { id: self.next_id, data };
                let held = usize::from(!self.runnable(&item));
                self.items.insert(ahead, item);
                self.dirty = true;
                Ok(ahead + running + held)
            }
        }
    }

    /// The ✕ of a job waiting; with nothing left, no pause either.
    pub fn remove(&mut self, id: u64) -> bool {
        let before = self.items.len();
        self.items.retain(|i| i.id != id);
        let removed = self.items.len() < before;
        if self.items.is_empty() {
            self.holds.clear();
        }
        self.dirty = true;
        removed
    }

    /// Everything waiting goes (the caller stops the running job).
    pub fn cancel_all(&mut self) {
        self.items.clear();
        self.holds.clear();
        self.dirty = true;
    }

    /// The next job that may run, now the running one.
    pub fn start_next(&mut self) -> Option<Item> {
        if self.closing {
            return None;
        }
        let idx = self.next_index()?;
        let item = self.items.remove(idx);
        self.current = Some(item.clone());
        self.dirty = true;
        Some(item)
    }

    /// The job came back (`_work` after `_run_*`): the queue's part of what it says.
    pub fn finish(&mut self, item: &Item, out: &Outcome, now: f64) -> After {
        self.current = None;
        if self.closing {
            return After::default();
        }
        let lane = item.lane();
        let mut after = After::default();
        self.dirty = true;
        if out.engine_gone {
            self.items.insert(0, item.clone());
            self.hold(&[lane], ENGINE_GONE, None);
            return after;
        }
        if item.kind() == "expand" {
            if let Some(cp) = &out.child_preset {
                for vid in &out.children {
                    self.next_id += 1;
                    let data = json!({"kind": "media", "title": format!("{}: {vid}", item.str("title")), "mode": "download",
                                      "url": format!("https://www.youtube.com/watch?v={vid}"), "preset": cp,
                                      "root": item.data.get("root").cloned().unwrap_or(Value::Null),
                                      "retry_on_partial": false, "replaces": null, "counts": true});
                    self.items.push(Item { id: self.next_id, data: data.as_object().cloned().unwrap_or_default() });
                }
            }
        }
        if out.blocked {
            if let Some((reason, secs)) = crate::scheduler::pushback(lane) {
                self.hold(&[lane], &reason, Some(now + secs));
                self.items.insert(0, item.clone()); // this link didn't get its turn: retry it first
                after.check_ytdlp = lane == "media";
            }
            return after;
        }
        match out.outcome.as_str() {
            "requeue" => self.items.insert(0, item.clone()), // the daily limit ran out mid-list
            "stopped" if !self.items.is_empty() && !self.holds.contains_key(lane) => self.hold(&[lane], SITE_SAID_STOP, None),
            _ => {}
        }
        after
    }

    /// Bakin is closing: the running job goes back first, for next time.
    pub fn shutdown(&mut self) {
        self.closing = true;
        if let Some(cur) = self.current.take() {
            self.items.insert(0, cur);
        }
        self.dirty = true;
    }

    /// The `queue` event and `get_state().queue` (`_queue_state`): the running job, then up to
    /// 50 per lane; each lane's count, whether it runs and its hold; the daily limit's numbers.
    pub fn state(&self, daily_limit: u64, downloads_today: u64) -> Value {
        let row = |i: &Item, status: &str| {
            json!({"id": i.id, "title": i.data.get("title").cloned().unwrap_or(Value::Null), "mode": i.data.get("mode").cloned().unwrap_or(Value::Null),
                   "status": status, "kind": i.kind(), "lane": i.lane()})
        };
        let mut rows: Vec<Value> = self.current.iter().map(|c| row(c, "running")).collect();
        let mut lanes = Vec::new();
        let running = self.current.as_ref().map(Item::lane);
        for lane in LANES {
            let mine: Vec<&Item> = self.items.iter().filter(|i| i.lane() == lane).collect();
            for i in mine.iter().take(50) {
                rows.push(row(i, if self.runnable(i) { "pending" } else { "paused" }));
            }
            let on = running == Some(lane);
            lanes.push(json!({"id": lane, "name": lane_name(lane), "count": mine.len() + usize::from(on), "running": on,
                              "held": self.holds.get(lane).cloned().unwrap_or(Value::Null)}));
        }
        json!({"items": rows, "lanes": lanes, "paused": self.paused(), "total": self.items.len() + usize::from(self.current.is_some()),
               "paused_until": self.paused_until_value(), "reason": self.pause_reason(),
               "scope": if self.paused() { json!(self.pause_scope()) } else { Value::Null },
               "daily_limit": daily_limit, "downloads_today": downloads_today})
    }
}

/// A value as Python's `str()` would give it in a reason.
fn text(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lanes_by_scope_and_kind() {
        assert_eq!(lanes_for("downloads"), ["media", "wallhaven"]);
        assert_eq!(lanes_for("wallhaven"), ["wallhaven"]);
        assert_eq!(lanes_for("all"), LANES);
        assert_eq!(lanes_for("whatever"), LANES);
        assert_eq!((lane_of("expand"), lane_of("convert"), lane_of("wallhaven")), ("media", "convert", "wallhaven"));
    }

    #[test]
    fn truth_like_python() {
        for (v, t) in [(json!(null), false), (json!(0), false), (json!(0.0), false), (json!(""), false), (json!([]), false),
                       (json!({}), false), (json!(1), true), (json!("x"), true), (json!([0]), true), (json!(true), true)] {
            assert_eq!(truthy(&v), t, "{v}");
        }
    }
}
