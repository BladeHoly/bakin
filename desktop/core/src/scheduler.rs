//! The queue's rules of time (PLAN-1.0 α5, Q2): `Service._tick`, `_outside_hours`, `_budget`,
//! `_pause_until_tomorrow`, the follows and the daily yt-dlp check, in Rust. Pure functions over
//! an injected clock (tests pass any hour; the shell passes the PC's local time):
//!
//! * **Download hours** (`media.json: hours`): outside them music and wallpapers wait until the
//!   next start (a window may cross midnight); conversions go on.
//! * **Daily limit** (`media.json: daily_limit, downloads_today`): reached, music and video wait
//!   until tomorrow at 00:05; a list that reaches it midway goes back first (`requeue`).
//! * **Pushback**: YouTube's bot check or 429 holds music for 6 hours, Wallhaven's 429 holds
//!   wallpapers for one; the link that was stopped goes first when it ends.
//! * **Follows** (`follows.json`, its owner is the app): every 5 min the
//!   due ones are queued; each check of a list keeps its last 30 results.
//! * **yt-dlp, once a day** (OPT F8, I4): never in the first 5 minutes after Bakin started, never
//!   with a job running, never mid-game; right away (after that) when YouTube pushed back.
//!
//! `media.json` stays the engine's: this side only reads it.

use std::path::Path;

use chrono::{Duration, NaiveDateTime, TimeZone, Timelike};
use serde_json::{json, Map, Value};

use crate::queue::{truthy, Item};

/// The scheduler's step (the engine's was 15 s too).
pub const TICK_SECS: u64 = 15;
/// Follows are looked at every 5 minutes.
pub const FOLLOWS_EVERY: f64 = 300.0;
/// No network maintenance in the first minutes after Bakin starts (service.START_GRACE).
pub const START_GRACE: f64 = 300.0;
pub const DAY: f64 = 24.0 * 3600.0;
/// A follow keeps its last 30 checks (PLAN 0.20.2).
pub const HISTORY_KEEP: usize = 30;
pub const YOUTUBE_PAUSE_HOURS: u32 = 6;
pub const WALLHAVEN_PAUSE_HOURS: u32 = 1;

/// What a site's pushback holds, why (the engine's words) and for how long, by lane.
pub fn pushback(lane: &str) -> Option<(String, f64)> {
    match lane {
        "media" => Some((
            format!("YouTube frenó las descargas («confirma que no eres un bot» o 429). Se reintenta solo en {YOUTUBE_PAUSE_HOURS} horas."),
            f64::from(YOUTUBE_PAUSE_HOURS) * 3600.0,
        )),
        "wallhaven" => Some(("Wallhaven pidió ir más despacio (429). Se reintenta solo en una hora.".into(), f64::from(WALLHAVEN_PAUSE_HOURS) * 3600.0)),
        _ => None,
    }
}

// ------------------------------------------------------------------ media.json

#[derive(Clone, Debug, PartialEq)]
pub struct Hours {
    pub enabled: bool,
    pub from: u32,
    pub to: u32,
}

impl Default for Hours {
    fn default() -> Self {
        Hours { enabled: false, from: 1, to: 8 }
    }
}

/// The parts of `media.json` the scheduler reads, normalised like `mediadl.load_settings`.
#[derive(Clone, Debug, PartialEq)]
pub struct MediaSettings {
    pub daily_limit: u64,
    pub hours: Hours,
    /// (date "%Y-%m-%d", count)
    pub downloads_today: (String, u64),
    pub auto_update: bool,
}

impl Default for MediaSettings {
    fn default() -> Self {
        MediaSettings { daily_limit: 0, hours: Hours::default(), downloads_today: (String::new(), 0), auto_update: true }
    }
}

/// Python's `int(x or 0)` on a JSON value (a number or a number in text).
fn int(v: Option<&Value>, default: i64) -> i64 {
    match v {
        None => default,
        Some(v) if !truthy(v) => 0,
        Some(Value::Number(n)) => n.as_i64().or_else(|| n.as_f64().map(|f| f.trunc() as i64)).unwrap_or(0),
        Some(Value::String(s)) => s.trim().parse().unwrap_or(0),
        Some(Value::Bool(b)) => i64::from(*b),
        Some(_) => 0,
    }
}

impl MediaSettings {
    pub fn load(path: &Path) -> MediaSettings {
        let data = std::fs::read(path).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok()).unwrap_or(Value::Null);
        MediaSettings::from_value(&data)
    }

    pub fn from_value(data: &Value) -> MediaSettings {
        let hours = data.get("hours").filter(|h| h.is_object()).cloned().unwrap_or_else(|| json!({}));
        let hour = |k: &str, d: i64| int(hours.get(k), d).clamp(0, 23) as u32;
        let today = data.get("downloads_today").cloned().unwrap_or(Value::Null);
        MediaSettings {
            daily_limit: int(data.get("daily_limit"), 0).max(0) as u64,
            hours: Hours { enabled: hours.get("enabled").is_some_and(truthy), from: hour("from", 1), to: hour("to", 8) },
            downloads_today: (
                today.get("date").and_then(Value::as_str).unwrap_or_default().to_string(),
                int(today.get("count"), 0).max(0) as u64,
            ),
            auto_update: data.get("auto_update").is_none_or(truthy),
        }
    }
}

/// (limit, downloads today); limit 0 = none.
pub fn budget(ms: &MediaSettings, now: &NaiveDateTime) -> (u64, u64) {
    let today = now.format("%Y-%m-%d").to_string();
    (ms.daily_limit, if ms.downloads_today.0 == today { ms.downloads_today.1 } else { 0 })
}

/// How many a music job may still download today (at least one), or None without a limit.
pub fn remaining(ms: &MediaSettings, now: &NaiveDateTime, counts: bool) -> Option<u64> {
    let (limit, used) = budget(ms, now);
    (limit > 0 && counts).then(|| limit.saturating_sub(used).max(1))
}

/// (reason, when it starts again) if downloads are limited to some hours and it's outside them.
pub fn outside_hours(h: &Hours, now: NaiveDateTime) -> Option<(String, NaiveDateTime)> {
    if !h.enabled || h.from == h.to {
        return None;
    }
    let (a, b, cur) = (h.from, h.to, now.hour());
    let inside = if a < b { a <= cur && cur < b } else { cur >= a || cur < b }; // may cross midnight
    if inside {
        return None;
    }
    let mut start = now.date().and_hms_opt(a, 0, 0)?;
    if start <= now {
        start += Duration::days(1);
    }
    Some((format!("Fuera del horario de descargas ({a:02}:00–{b:02}:00). Empieza sola a las {a:02}:00."), start))
}

/// Tomorrow at 00:05, when the daily limit starts again.
pub fn tomorrow_0005(now: NaiveDateTime) -> NaiveDateTime {
    (now.date() + Duration::days(1)).and_hms_opt(0, 5, 0).unwrap_or(now)
}

pub fn limit_reason(limit: u64) -> String {
    format!("Se llegó al límite diario de {limit} descargas de música/video. Sigue sola mañana.")
}

/// A pause the next job runs into before it starts (`_work`'s checks).
#[derive(Clone, Debug, PartialEq)]
pub struct Gate {
    pub reason: String,
    pub until: f64,
    pub scope: &'static str,
}

/// Whether `item` has to wait: outside the download hours (not conversions: they are local), or
/// the daily limit reached (music and video that count). `ts` turns local time into unix time.
pub fn gate(item: &Item, ms: &MediaSettings, now: NaiveDateTime, ts: impl Fn(NaiveDateTime) -> f64) -> Option<Gate> {
    if item.kind() != "convert" {
        if let Some((reason, start)) = outside_hours(&ms.hours, now) {
            return Some(Gate { reason, until: ts(start), scope: "downloads" });
        }
    }
    if item.counts() {
        let (limit, used) = budget(ms, &now);
        if limit > 0 && used >= limit {
            return Some(Gate { reason: limit_reason(limit), until: ts(tomorrow_0005(now)), scope: "media" });
        }
    }
    None
}

/// The PC's local time now.
pub fn local_now() -> NaiveDateTime {
    chrono::Local::now().naive_local()
}

/// A local time as unix seconds (`datetime.timestamp()` of a naive local time).
pub fn local_ts(n: NaiveDateTime) -> f64 {
    chrono::Local.from_local_datetime(&n).earliest().map(|d| d.timestamp() as f64).unwrap_or_else(|| n.and_utc().timestamp() as f64)
}

// ------------------------------------------------------------------ yt-dlp

/// The daily yt-dlp check's memory: when this session last asked, and whether YouTube's
/// pushback asks for one now.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct YtdlpCheck {
    pub checked_at: f64,
    pub force: bool,
}

impl YtdlpCheck {
    /// `tools_checked`: the date on disk (`tools/state.json`), so a restart doesn't check again.
    pub fn due(&self, now: f64, started: f64, job_running: bool, gaming: bool, tools_checked: f64) -> bool {
        !gaming && !job_running && now - started >= START_GRACE && (self.force || now - self.checked_at.max(tools_checked) >= DAY)
    }
}

/// When Bakin last checked a tool for updates (`tools/state.json`, `checked_at` in UTC); 0 if never.
pub fn tools_checked(app_dir: &Path, name: &str) -> f64 {
    let data = std::fs::read(app_dir.join("tools").join("state.json")).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok());
    data.as_ref()
        .and_then(|d| d.get(name))
        .and_then(|t| t.get("checked_at"))
        .and_then(Value::as_str)
        .and_then(|s| NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M:%SZ").ok())
        .map(|n| n.and_utc().timestamp() as f64)
        .unwrap_or(0.0)
}

// ------------------------------------------------------------------ follows

/// `follows.json`'s follows (those with a link), as `_load_follows` reads them.
pub fn load_follows(path: &Path) -> Vec<Value> {
    let data = std::fs::read(path).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok());
    data.as_ref()
        .and_then(|d| d.get("follows"))
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|f| f.is_object() && f.get("url").is_some_and(truthy))
        .cloned()
        .collect()
}

/// Written as `_save_follows` does: `indent=1`, `ensure_ascii=False`, `_v` last, atomically.
pub fn save_follows(path: &Path, follows: &[Value]) -> std::io::Result<()> {
    let mut data = Map::new();
    data.insert("follows".into(), Value::Array(follows.to_vec()));
    crate::write_json_atomic(path, &Value::Object(crate::migrate::stamp("follows.json", data)), Some(1))
}

/// The same followed link (case and a final «/» aside).
pub fn same_link(a: &str, b: &str) -> bool {
    a.trim_end_matches('/').to_lowercase() == b.trim_end_matches('/').to_lowercase()
}

fn num(v: Option<&Value>, default: f64) -> f64 {
    v.and_then(Value::as_f64).unwrap_or(default)
}

/// The follows to check now (`_check_follows`).
pub fn follows_due(follows: &[Value], now: f64) -> Vec<Value> {
    follows
        .iter()
        .filter(|f| matches!(f.get("kind").and_then(Value::as_str), Some("media" | "wallhaven")))
        .filter(|f| f.get("enabled").is_none_or(truthy))
        .filter(|f| now >= num(f.get("last_check"), 0.0) + num(f.get("every_hours"), 24.0) * 3600.0)
        .cloned()
        .collect()
}

/// A follow was queued (or already was): checked now.
pub fn mark_checked(follows: &mut [Value], id: &str, now: f64) {
    for f in follows.iter_mut().filter(|f| f.get("id").and_then(Value::as_str) == Some(id)) {
        f["last_check"] = json!(now);
    }
}

/// One check of a followed list (`_follow_history`): kept with the last 29 before it. True if
/// `url` is a follow (the caller saves).
pub fn record_history(follows: &mut [Value], url: &str, entry: Value) -> bool {
    let mut hit = false;
    for f in follows.iter_mut() {
        let link = f.get("url").and_then(Value::as_str).unwrap_or_default();
        if f.get("kind").and_then(Value::as_str) == Some("media") && same_link(link, url) {
            let mut h: Vec<Value> = f.get("history").and_then(Value::as_array).cloned().unwrap_or_default();
            let skip = h.len().saturating_sub(HISTORY_KEEP - 1);
            h.drain(..skip);
            h.push(entry.clone());
            f["history"] = Value::Array(h);
            hit = true;
        }
    }
    hit
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn python_int() {
        assert_eq!(int(Some(&json!("12")), 0), 12);
        assert_eq!(int(Some(&json!(12.9)), 0), 12);
        assert_eq!(int(Some(&json!(null)), 5), 0); // `or 0`
        assert_eq!(int(None, 5), 5);
        assert_eq!(int(Some(&json!("x")), 5), 0);
    }

    #[test]
    fn pushback_by_lane() {
        assert_eq!(pushback("media").unwrap().1, 6.0 * 3600.0);
        assert_eq!(pushback("wallhaven").unwrap().1, 3600.0);
        assert!(pushback("convert").is_none());
    }

    #[test]
    fn tomorrow_at_five_past_midnight() {
        let n = chrono::NaiveDate::from_ymd_opt(2027, 12, 31).unwrap().and_hms_opt(23, 59, 0).unwrap();
        assert_eq!(tomorrow_0005(n).to_string(), "2028-01-01 00:05:00");
    }
}
