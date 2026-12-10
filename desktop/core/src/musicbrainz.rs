//! Song details from MusicBrainz and covers from the Cover Art Archive (`bakin/musicbrainz.py`,
//! PLAN 0.14.2; in Rust for the native app, PLAN-1.0 β part 7). Off unless the user turns on
//! «Consultar MusicBrainz» (setting `musicbrainz`): the caller checks it before building a
//! [`MusicBrainz`].
//!
//! Only a song's title, artist and duration are ever sent: no file names, no paths, no account.
//! MusicBrainz allows one request a second per client, so every call here (covers included) goes
//! through one shared [`Limiter`]; a 503 or 429 is [`MbError::Busy`] and holds every request for a
//! minute ([`HOLD_SECS`]) instead of retrying: nothing here retries by itself.
//!
//! API docs: <https://musicbrainz.org/doc/MusicBrainz_API> and
//! <https://musicbrainz.org/doc/Cover_Art_Archive/API>.

use std::sync::{Mutex, OnceLock};

use serde_json::{json, Value};

use crate::net::{query, Fetch, NetError, Request};

pub const API: &str = "https://musicbrainz.org/ws/2";
pub const COVERS: &str = "https://coverartarchive.org";
/// Seconds between requests (MusicBrainz allows one a second).
pub const MIN_GAP: f64 = 1.0;
/// MusicBrainz's search score (0–100) a match needs.
pub const MIN_SCORE: i64 = 90;
/// A match's length may differ by at most this much.
pub const DUR_SLACK_MS: i64 = 3000;
pub const LIMIT: usize = 5;
/// At most this many matches are offered for one song (the first is the best).
pub const CANDIDATES: usize = 3;
pub const COVER_MAX: usize = 2 * 1024 * 1024;
pub const TIMEOUT_MS: u32 = 15_000;
pub const COVER_TIMEOUT_MS: u32 = 30_000;
/// After a 503/429, nothing is asked for this long.
pub const HOLD_SECS: f64 = 60.0;

/// `Bakin/<version> ( https://github.com/BladeHoly/bakin )`, as the engine sends it.
pub fn user_agent(version: &str) -> String {
    format!("Bakin/{version} ( https://github.com/BladeHoly/bakin )")
}

#[derive(Clone, Debug, PartialEq)]
pub enum MbError {
    /// MusicBrainz (or the Cover Art Archive) answered 503/429, or that happened less than a
    /// minute ago: wait (`secs` left).
    Busy { secs: u64 },
    /// No connection or no time: the caller stops (asking the next song would fail the same way).
    Offline(String),
    /// Any other failure, with the engine's message.
    Failed(String),
}

impl MbError {
    pub fn message(&self) -> String {
        match self {
            MbError::Busy { .. } => "MusicBrainz pidió esperar".into(),
            MbError::Offline(m) | MbError::Failed(m) => m.clone(),
        }
    }
}

// ------------------------------------------------------------------------- limiter

/// At most one request every `gap` seconds, across threads; after a 503/429, none until the hold
/// is over. The clock and sleep are injectable so tests don't wait.
pub struct Limiter {
    gap: f64,
    clock: Box<dyn Fn() -> f64 + Send + Sync>,
    sleep: Box<dyn Fn(f64) + Send + Sync>,
    /// (the last request, held until)
    state: Mutex<(Option<f64>, f64)>,
}

impl Limiter {
    pub fn new(gap: f64, clock: Box<dyn Fn() -> f64 + Send + Sync>, sleep: Box<dyn Fn(f64) + Send + Sync>) -> Limiter {
        Limiter { gap, clock, sleep, state: Mutex::new((None, f64::MIN)) }
    }

    /// The real clock (monotonic) and sleep.
    pub fn real() -> Limiter {
        let start = std::time::Instant::now();
        Limiter::new(MIN_GAP, Box::new(move || start.elapsed().as_secs_f64()), Box::new(|s| std::thread::sleep(std::time::Duration::from_secs_f64(s.max(0.0)))))
    }

    /// The one every MusicBrainz and Cover Art Archive request of this process goes through.
    pub fn shared() -> &'static Limiter {
        static L: OnceLock<Limiter> = OnceLock::new();
        L.get_or_init(Limiter::real)
    }

    /// Waits its turn; `Err(seconds left)` while held after a 503/429 (nothing is sent then).
    pub fn wait(&self) -> Result<(), u64> {
        let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let now = (self.clock)();
        if now < st.1 {
            return Err((st.1 - now).ceil().max(1.0) as u64);
        }
        if let Some(last) = st.0 {
            let wait = self.gap - (now - last);
            if wait > 0.0 {
                (self.sleep)(wait);
            }
        }
        st.0 = Some((self.clock)());
        Ok(())
    }

    /// A 503/429 came: hold every request for `secs` (at least [`HOLD_SECS`]).
    pub fn hold(&self, secs: f64) {
        let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        st.1 = (self.clock)() + secs.max(HOLD_SECS);
    }

    /// Seconds left of a hold (0 when free).
    pub fn held(&self) -> u64 {
        let st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let now = (self.clock)();
        if now < st.1 {
            (st.1 - now).ceil() as u64
        } else {
            0
        }
    }
}

// --------------------------------------------------------------------------- query

/// A value safe inside a quoted Lucene phrase (`escape`): whitespace collapsed, the special
/// characters `+ - & | ! ( ) { } [ ] ^ " ~ * ? : \ /` escaped.
pub fn escape(text: &str) -> String {
    let joined = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut out = String::with_capacity(joined.len());
    for c in joined.chars() {
        if "+-&|!(){}[]^\"~*?:\\/".contains(c) {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

fn ms(duration: Option<f64>) -> Option<i64> {
    duration.filter(|d| d.is_finite() && *d > 0.0).map(|d| (d * 1000.0).round() as i64)
}

/// `build_query`: `recording:"…" AND artist:"…" AND dur:[a TO b]` (the range only with a length).
pub fn build_query(title: &str, artist: &str, duration: Option<f64>) -> String {
    let mut q = format!("recording:\"{}\" AND artist:\"{}\"", escape(title), escape(artist));
    if let Some(ms) = ms(duration) {
        q += &format!(" AND dur:[{} TO {}]", (ms - DUR_SLACK_MS).max(0), ms + DUR_SLACK_MS);
    }
    q
}

/// An artist-credit as MusicBrainz shows it: «A feat. B», «A & B»… (the credited name first,
/// the artist's own name if there's none).
pub fn join_credit(credit: Option<&Value>) -> String {
    let s = |v: Option<&Value>| v.and_then(Value::as_str).unwrap_or("").to_string();
    credit
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .map(|c| {
                    let name = Some(s(c.get("name"))).filter(|n| !n.is_empty()).unwrap_or_else(|| s(c.get("artist").and_then(|a| a.get("name"))));
                    format!("{name}{}", s(c.get("joinphrase")))
                })
                .collect::<String>()
        })
        .unwrap_or_default()
        .trim()
        .to_string()
}

fn year(date: Option<&Value>) -> Option<i64> {
    let d = date.and_then(Value::as_str).unwrap_or("");
    let head = d.get(..4)?;
    head.bytes().all(|b| b.is_ascii_digit()).then(|| head.parse().ok()).flatten()
}

fn release_rank(rel: &Value) -> (u8, u8, String) {
    let group = rel.get("release-group").cloned().unwrap_or(Value::Null);
    let primary = group.get("primary-type").and_then(Value::as_str).unwrap_or("").to_lowercase();
    let secondary: Vec<String> = group.get("secondary-types").and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_str).map(str::to_lowercase).collect()).unwrap_or_default();
    let kind = match (primary.as_str(), secondary.is_empty()) {
        ("album", true) => 0,
        ("ep", true) => 1,
        ("single", true) => 2,
        _ if secondary.iter().any(|s| s == "compilation") => 4,
        _ => 3,
    };
    let official = rel.get("status").and_then(Value::as_str).unwrap_or("").eq_ignore_ascii_case("official");
    let date = rel.get("date").and_then(Value::as_str).unwrap_or("").to_string();
    let date = if year(rel.get("date")).is_some() { date } else { "9999".into() };
    (if official { 0 } else { 1 }, kind, date)
}

/// `best_release`: official over anything else, then a plain album over EP / single /
/// compilation, then the earliest date.
pub fn best_release(releases: Option<&Value>) -> Option<&Value> {
    releases?
        .as_array()?
        .iter()
        .filter(|r| r.is_object() && r.get("title").and_then(Value::as_str).is_some_and(|t| !t.is_empty()))
        .min_by_key(|r| release_rank(r))
}

fn score(rec: &Value) -> i64 {
    match rec.get("score") {
        Some(Value::Number(n)) => n.as_i64().or_else(|| n.as_f64().map(|f| f as i64)).unwrap_or(0),
        Some(Value::String(s)) => s.trim().parse().unwrap_or(0),
        _ => 0,
    }
}

/// One acceptable recording, as Bakin uses it.
#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    pub mbid: String,
    pub title: String,
    pub artist: String,
    pub album: Option<String>,
    pub year: Option<i64>,
    pub release_mbid: Option<String>,
}

impl Hit {
    /// The engine's dict.
    pub fn to_json(&self) -> Value {
        json!({"mbid": self.mbid, "title": self.title, "artist": self.artist, "album": self.album, "year": self.year, "release_mbid": self.release_mbid})
    }
}

/// Every acceptable recording of a search, best first (score ≥ [`MIN_SCORE`], length within
/// [`DUR_SLACK_MS`] when the song's is known), the same title/artist/album only once, at most
/// [`CANDIDATES`]. The first is the engine's `pick`.
pub fn candidates(recordings: Option<&Value>, duration: Option<f64>) -> Vec<Hit> {
    let ms = ms(duration);
    let mut recs: Vec<&Value> = recordings.and_then(Value::as_array).map(|a| a.iter().collect()).unwrap_or_default();
    // stable, highest first (Python's sorted(reverse=True) keeps ties in order)
    recs.sort_by_key(|r| std::cmp::Reverse(score(r)));
    let mut out: Vec<Hit> = Vec::new();
    for rec in recs {
        let id = rec.get("id").and_then(Value::as_str).unwrap_or("");
        if score(rec) < MIN_SCORE || id.is_empty() {
            continue;
        }
        if let Some(ms) = ms {
            match rec.get("length").and_then(Value::as_f64) {
                Some(len) if (len - ms as f64).abs() <= DUR_SLACK_MS as f64 => {}
                _ => continue,
            }
        }
        let rel = best_release(rec.get("releases"));
        let hit = Hit {
            mbid: id.to_string(),
            title: rec.get("title").and_then(Value::as_str).unwrap_or("").to_string(),
            artist: join_credit(rec.get("artist-credit")),
            album: rel.and_then(|r| r.get("title")).and_then(Value::as_str).map(str::to_string),
            year: rel.and_then(|r| year(r.get("date"))).or_else(|| year(rec.get("first-release-date"))),
            release_mbid: rel.and_then(|r| r.get("id")).and_then(Value::as_str).map(str::to_string),
        };
        if out.iter().any(|h| h.title == hit.title && h.artist == hit.artist && h.album == hit.album) {
            continue;
        }
        out.push(hit);
        if out.len() == CANDIDATES {
            break;
        }
    }
    out
}

/// `pick`: the best acceptable recording, or None.
pub fn pick(recordings: Option<&Value>, duration: Option<f64>) -> Option<Hit> {
    candidates(recordings, duration).into_iter().next()
}

/// A release's MBID as the Cover Art Archive takes it (lowercase), or None.
pub fn mbid(s: &str) -> Option<String> {
    let m = s.trim().to_lowercase();
    let groups: Vec<&str> = m.split('-').collect();
    let ok = groups.len() == 5 && groups.iter().zip([8, 4, 4, 4, 12]).all(|(g, n)| g.len() == n && g.bytes().all(|b| b.is_ascii_hexdigit()));
    ok.then_some(m)
}

// ----------------------------------------------------------------------------- api

/// The client: a fetcher (Windows' own, or a test copy's fixtures) and the shared limiter.
pub struct MusicBrainz<'a> {
    pub fetch: &'a dyn Fetch,
    pub limiter: &'a Limiter,
    pub user_agent: String,
}

impl MusicBrainz<'_> {
    fn get(&self, url: String, accept: &'static str, timeout_ms: u32, cap: usize, service: &str) -> Result<crate::net::Answer, MbError> {
        self.limiter.wait().map_err(|secs| MbError::Busy { secs })?;
        let req = Request { url, user_agent: self.user_agent.clone(), accept, timeout_ms, cap };
        let a = match self.fetch.request(&req) {
            Ok(a) => a,
            Err(NetError::Timeout) => return Err(MbError::Offline(format!("{service} tardó demasiado en responder."))),
            Err(NetError::TooBig) => return Err(MbError::Failed(String::new())),
            Err(_) => return Err(MbError::Offline(format!("No se pudo conectar con {service}."))),
        };
        if a.status == 429 || a.status == 503 {
            self.limiter.hold(a.retry_after.map(|s| s as f64).unwrap_or(HOLD_SECS));
            return Err(MbError::Busy { secs: self.limiter.held() });
        }
        Ok(a)
    }

    /// The acceptable recordings for a song (best first; empty = no confident match, not an
    /// error). Nothing is sent without a title and an artist.
    pub fn lookup_all(&self, title: &str, artist: &str, duration: Option<f64>) -> Result<Vec<Hit>, MbError> {
        if title.trim().is_empty() || artist.trim().is_empty() {
            return Ok(Vec::new());
        }
        let lim = LIMIT.to_string();
        let url = format!("{API}/recording?{}", query(&[("query", &build_query(title, artist, duration)), ("fmt", "json"), ("limit", &lim)]));
        let a = self.get(url, "application/json", TIMEOUT_MS, 4 * 1024 * 1024, "MusicBrainz").map_err(|e| match e {
            MbError::Failed(m) if m.is_empty() => MbError::Failed("MusicBrainz devolvió una respuesta que no se entiende.".into()),
            e => e,
        })?;
        if a.status != 200 {
            return Err(MbError::Failed(format!("MusicBrainz respondió con un error ({}).", a.status)));
        }
        let data: Value = serde_json::from_slice(&a.body).map_err(|_| MbError::Failed("MusicBrainz devolvió una respuesta que no se entiende.".into()))?;
        Ok(candidates(data.get("recordings"), duration))
    }

    /// `lookup`: the best match, or None.
    pub fn lookup(&self, title: &str, artist: &str, duration: Option<f64>) -> Result<Option<Hit>, MbError> {
        Ok(self.lookup_all(title, artist, duration)?.into_iter().next())
    }

    /// `cover`: the release's front cover (500 px), JPEG or PNG and at most 2 MB, or None when
    /// there's none. A malformed MBID sends nothing.
    pub fn cover(&self, release_mbid: &str) -> Result<Option<Vec<u8>>, MbError> {
        let Some(id) = mbid(release_mbid) else { return Ok(None) };
        let a = match self.get(format!("{COVERS}/release/{id}/front-500"), "image/jpeg, image/png", COVER_TIMEOUT_MS, COVER_MAX, "MusicBrainz") {
            Err(MbError::Failed(m)) if m.is_empty() => return Ok(None), // bigger than 2 MB
            r => r?,
        };
        if a.status == 404 {
            return Ok(None);
        }
        if a.status != 200 {
            return Err(MbError::Failed(format!("Cover Art Archive respondió con un error ({}).", a.status)));
        }
        if a.content_type != "image/jpeg" && a.content_type != "image/png" {
            return Ok(None);
        }
        let ok = a.body.starts_with(&[0xFF, 0xD8, 0xFF]) || a.body.starts_with(b"\x89PNG\r\n\x1a\n");
        Ok(ok.then_some(a.body))
    }
}

#[cfg(test)]
mod tests;
