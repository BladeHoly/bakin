//! What the mixes need of the loudness scan (`bakin/loudness.py` `load` and `energy`). The
//! scan itself (ffmpeg's ebur128, `music/loudness.json`'s writer) moves later (RYP §4, paso 5).

use std::path::Path;

use serde_json::{Map, Value};

/// Tracks quieter than this don't count (LUFS).
pub const SILENCE: f64 = -60.0;

/// `load()`: `{item_id: {"lufs", "peak_db", "lra", "size", "mtime"}}`, `{}` if missing.
pub fn load(data_dir: &Path) -> Map<String, Value> {
    super::files::read_dict(&data_dir.join("music").join("loudness.json"))
        .into_iter()
        .filter(|(_, v)| v.is_object())
        .collect()
}

fn number(v: Option<&Value>) -> Option<f64> {
    match v {
        Some(Value::Number(n)) => n.as_f64(),
        _ => None,
    }
}

/// `energy(entry)`: how intense a song sounds, 0 (calm) … 1 (intense); `None` for silence or
/// no measurement.
pub fn energy(entry: Option<&Value>) -> Option<f64> {
    let entry = entry?.as_object()?;
    let lufs = number(entry.get("lufs"))?;
    if lufs < SILENCE {
        return None;
    }
    let mut e = (lufs + 30.0) / 24.0; // -30 LUFS → 0, -6 LUFS → 1
    if let Some(lra) = number(entry.get("lra")) {
        e -= (lra - 7.0) / 28.0; // a wide range pulls toward calm
    }
    Some(e.clamp(0.0, 1.0))
}


// ------------------------------------------------------------------ the scan (PLAN-1.0 D3)
// ffmpeg's ebur128 filter, one file at a time below normal priority, `music/loudness.json` keyed
// by library id with the file's size and mtime (a changed file is measured again), and the
// ReplayGain-2.0-style gains the player gets. Measuring in process with the `ebur128` crate is the
// other option (OPT D7): kept for when the CPU numbers say so; ffmpeg is what the engine measured
// with, so the numbers stay the same.

/// LUFS (ReplayGain 2.0 reference).
pub const TARGET: f64 = -18.0;
/// Peak + gain never above this (dBFS).
pub const HEADROOM: f64 = -1.0;
/// «-inf dBFS» (digital silence) is stored as this.
pub const MIN_PEAK: f64 = -120.0;
pub const SAVE_EVERY: usize = 10;
/// Seconds per file.
pub const TIMEOUT_SECS: u64 = 120;

fn path(data_dir: &Path) -> std::path::PathBuf {
    data_dir.join("music").join("loudness.json")
}

fn save(data_dir: &Path, data: &Map<String, Value>) {
    let _ = super::files::write_dict(&path(data_dir), data);
}

fn num_floor(s: &str, floor: f64) -> f64 {
    let v = match s.trim().to_lowercase().as_str() {
        "-inf" => f64::NEG_INFINITY,
        "inf" => f64::INFINITY,
        t => t.parse().unwrap_or(f64::NAN),
    };
    if v.is_nan() {
        floor
    } else {
        v.max(floor)
    }
}

/// The summary ffmpeg's ebur128 filter prints at the end → `{"lufs", "peak_db", "lra"?}`.
pub fn parse(stderr: &str) -> Option<Map<String, Value>> {
    use std::sync::OnceLock;
    static RE: OnceLock<[regex::Regex; 4]> = OnceLock::new();
    let [summary, i_re, lra_re, peak_re] = RE.get_or_init(|| {
        [
            regex::Regex::new(r"(?m)Summary:\s*$").unwrap(),
            regex::Regex::new(r"(?mi)^\s*I:\s*(-?\d+(?:\.\d+)?|-?inf)\s*LUFS").unwrap(),
            regex::Regex::new(r"(?mi)^\s*LRA:\s*(\d+(?:\.\d+)?)\s*LU\s*$").unwrap(),
            regex::Regex::new(r"(?i)True peak:\s*\n\s*Peak:\s*(-?\d+(?:\.\d+)?|-?inf)\s*dBFS").unwrap(),
        ]
    });
    let last = summary.find_iter(stderr).last()?;
    let tail = &stderr[last.end()..];
    let i = i_re.captures(tail)?;
    let p = peak_re.captures(tail)?;
    let mut out = Map::new();
    out.insert("lufs".into(), super::files::float(num_floor(&i[1], -70.0)));
    out.insert("peak_db".into(), super::files::float(num_floor(&p[1], MIN_PEAK)));
    if let Some(l) = lra_re.captures(tail) {
        out.insert("lra".into(), super::files::float(l[1].parse().unwrap_or(0.0)));
    }
    Some(out)
}

/// Integrated loudness and true peak of the first audio stream (ffmpeg, below normal, in a job;
/// killed past the timeout or when `cancel` is set). None if ffmpeg is missing or fails.
#[cfg(feature = "downloads")]
pub fn measure(ffmpeg: Option<&Path>, file: &Path, cancel: Option<&crate::job::Cancel>) -> Option<Map<String, Value>> {
    let ff = ffmpeg?;
    let mut c = crate::tools::command(ff);
    c.args(["-nostdin", "-hide_banner", "-nostats", "-i"]).arg(file).args(["-map", "0:a:0", "-af", "ebur128=peak=true:framelog=quiet", "-f", "null", "-"]);
    // below normal even outside game mode: measuring never competes with playback
    let cap = crate::tools::run_capture_with(c, std::time::Duration::from_secs(TIMEOUT_SECS), cancel, true).ok()?;
    if cap.timed_out || cap.cancelled || cap.code != Some(0) {
        return None;
    }
    parse(&String::from_utf8_lossy(&cap.stderr))
}


fn stale(entry: Option<&Value>, item: &Value) -> bool {
    match entry {
        None => true,
        Some(e) => e.get("lufs").is_none() || e.get("size") != item.get("size") || e.get("mtime") != item.get("mtime"),
    }
}

/// What a scan did.
#[derive(Debug, Default, PartialEq)]
pub struct ScanResult {
    pub measured: usize,
    pub skipped: usize,
    pub failed: usize,
}

/// Measure the songs without a measurement or whose file changed (`scan`). Items are
/// `{"id", "path", "size", "mtime", …}`; one file at a time, saved every [`SAVE_EVERY`] and at the
/// end; stops between (or during) files when `cancel` says so. `measure` measures one file.
pub fn scan(data_dir: &Path, items: &[Value], cancel: &dyn Fn() -> bool, measure: &dyn Fn(&Path) -> Option<Map<String, Value>>, progress: &dyn Fn(usize, usize), prune: bool) -> ScanResult {
    let mut data = load(data_dir);
    if prune {
        let ids: Vec<&str> = items.iter().filter_map(|i| i.get("id").and_then(Value::as_str)).collect();
        data.retain(|k, _| ids.contains(&k.as_str()));
    }
    let todo: Vec<&Value> = items
        .iter()
        .filter(|it| it.get("id").and_then(Value::as_str).is_some_and(|s| !s.is_empty()) && it.get("path").and_then(Value::as_str).is_some_and(|s| !s.is_empty()))
        .filter(|it| stale(data.get(it["id"].as_str().unwrap()), it))
        .collect();
    let mut r = ScanResult { skipped: items.len() - todo.len(), ..ScanResult::default() };
    progress(0, todo.len());
    let mut dirty = prune;
    let mut done = 0;
    for it in &todo {
        if cancel() {
            break;
        }
        let m = measure(Path::new(it["path"].as_str().unwrap()));
        if cancel() {
            break;
        }
        match m {
            None => r.failed += 1,
            Some(m) => {
                let n = |k: &str| m.get(k).and_then(Value::as_f64);
                let mut e = Map::new();
                e.insert("lufs".into(), super::files::float(super::files::py_round(n("lufs").unwrap_or(-70.0), 2)));
                e.insert("peak_db".into(), super::files::float(super::files::py_round(n("peak_db").unwrap_or(MIN_PEAK), 2)));
                e.insert("size".into(), it.get("size").cloned().unwrap_or(Value::Null));
                e.insert("mtime".into(), it.get("mtime").cloned().unwrap_or(Value::Null));
                if let Some(lra) = n("lra") {
                    e.insert("lra".into(), super::files::float(super::files::py_round(lra, 1)));
                }
                data.insert(it["id"].as_str().unwrap().to_string(), Value::Object(e));
                r.measured += 1;
                dirty = true;
            }
        }
        done += 1;
        progress(done, todo.len());
        if dirty && done % SAVE_EVERY == 0 {
            save(data_dir, &data);
            dirty = false;
        }
    }
    if dirty {
        save(data_dir, &data);
    }
    r
}

/// An album's loudness from its tracks' (energy average, tracks under SILENCE ignored).
pub fn album_loudness(entries: &[&Value]) -> Option<f64> {
    let vals: Vec<f64> = entries.iter().filter_map(|e| number(e.get("lufs"))).filter(|v| *v >= SILENCE).collect();
    if vals.is_empty() {
        return None;
    }
    Some(10.0 * (vals.iter().map(|v| 10f64.powf(v / 10.0)).sum::<f64>() / vals.len() as f64).log10())
}

/// Gain in dB toward `target` LUFS (+ preamp), limited so the true peak stays at or below
/// [`HEADROOM`]. 0.0 without a measurement.
pub fn gain_db(entry: &Value, mode: &str, preamp: f64, album_lufs: Option<f64>, target: f64) -> f64 {
    let Some(lufs) = number(entry.get("lufs")) else { return 0.0 };
    let reference = if mode == "album" { album_lufs.unwrap_or(lufs) } else { lufs };
    let mut gain = target - reference + preamp;
    if let Some(peak) = number(entry.get("peak_db")) {
        gain = gain.min(HEADROOM - peak);
    }
    super::files::py_round(gain, 2)
}

fn album_key(it: &Value) -> Option<(String, String)> {
    let album = super::text::casefold(it.get("album").and_then(Value::as_str).unwrap_or("").trim());
    (!album.is_empty()).then(|| (album, super::mixes::main_artist(it.get("artist").and_then(Value::as_str).unwrap_or(""))))
}

/// `{item_id: gain_db}` for the measured items; in album mode songs group by (album, main artist).
pub fn gains_for(items: &[Value], mode: &str, preamp: f64, data: &Map<String, Value>) -> Map<String, Value> {
    let mut albums: Vec<((String, String), Option<f64>)> = Vec::new();
    if mode == "album" {
        let mut groups: Vec<((String, String), Vec<&Value>)> = Vec::new();
        for it in items {
            let (Some(k), Some(e)) = (album_key(it), it.get("id").and_then(Value::as_str).and_then(|id| data.get(id))) else { continue };
            match groups.iter_mut().find(|g| g.0 == k) {
                Some(g) => g.1.push(e),
                None => groups.push((k, vec![e])),
            }
        }
        albums = groups.into_iter().map(|(k, v)| (k, album_loudness(&v))).collect();
    }
    let mut out = Map::new();
    for it in items {
        let Some(id) = it.get("id").and_then(Value::as_str) else { continue };
        let Some(e) = data.get(id).filter(|e| e.get("lufs").is_some()) else { continue };
        let alb = if mode == "album" { album_key(it).and_then(|k| albums.iter().find(|a| a.0 == k).and_then(|a| a.1)) } else { None };
        let g = gain_db(e, if alb.is_some() { "album" } else { "track" }, preamp, alb, TARGET);
        out.insert(id.to_string(), super::files::float(g));
    }
    out
}
#[cfg(test)]
mod tests {
    use serde_json::json;

    #[test]
    fn energy_like_python() {
        assert_eq!(super::energy(Some(&json!({"lufs": -30.0}))), Some(0.0));
        assert_eq!(super::energy(Some(&json!({"lufs": -6.0, "lra": 7.0}))), Some(1.0));
        assert_eq!(super::energy(Some(&json!({"lufs": -18.0, "lra": 21.0}))), Some(0.0));
        assert_eq!(super::energy(Some(&json!({"lufs": -70.0}))), None);
        assert_eq!(super::energy(Some(&json!({"lufs": "x"}))), None);
        assert_eq!(super::energy(None), None);
    }
}
