//! A song's local lyrics (PLAN-1.0 M2; RYP §4 «Letras locales»): `bakin/lyrics.py`'s
//! `parse_lrc`, `local_path` and `find`, in Rust, with the same answers (the cases of
//! `tests/test_lyrics.py` are this module's tests). Since β part 7 also LRCLIB ([`lookup`], only
//! with «Buscar letras en LRCLIB» on: the caller checks it) and [`save`], in the same files the
//! engine writes, so the Tauri app and the native one find the same lyrics.

use std::path::{Path, PathBuf};

/// `parse_lrc`'s answer: the synced lines (seconds, text) sorted by time, and the plain text.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Lrc {
    pub synced: Vec<(f64, String)>,
    pub plain: String,
}

impl Lrc {
    /// The line being sung at `t` seconds: the last one that started (None before the first,
    /// or for plain lyrics). An empty line is a pause: it's returned as "".
    pub fn line_at(&self, t: f64) -> Option<&str> {
        let i = self.synced.partition_point(|(at, _)| *at <= t);
        (i > 0).then(|| self.synced[i - 1].1.as_str())
    }
}

/// `[mm:ss]`, `[mm:ss.xx]`, `[mm:ss:xx]`, `[m:ss.x]` at the start of `s` (Python's `_STAMP`
/// with `re.match`): the seconds and the bytes it took.
fn stamp(s: &str) -> Option<(f64, usize)> {
    let b = s.as_bytes();
    let digits = |from: usize, max: usize| -> usize {
        let mut n = 0;
        while n < max && b.get(from + n).is_some_and(u8::is_ascii_digit) {
            n += 1;
        }
        n
    };
    let num = |from: usize, n: usize| -> u64 { s[from..from + n].parse().unwrap_or(0) };
    if b.first() != Some(&b'[') {
        return None;
    }
    let mm = digits(1, 3);
    if mm == 0 || b.get(1 + mm) != Some(&b':') {
        return None;
    }
    let ss_at = 2 + mm;
    let ss = digits(ss_at, 2);
    if ss == 0 {
        return None;
    }
    let mut at = ss_at + ss;
    let mut t = (num(1, mm) * 60 + num(ss_at, ss)) as f64;
    if matches!(b.get(at), Some(b'.') | Some(b':')) {
        let frac = digits(at + 1, 3);
        if frac > 0 && b.get(at + 1 + frac) == Some(&b']') {
            t += num(at + 1, frac) as f64 / 10f64.powi(frac as i32);
            at += 1 + frac;
        }
    }
    (b.get(at) == Some(&b']')).then_some((t, at + 1))
}

/// A metadata line (Python's `_TAG`: `[name:value]`, the name a letter or # then letters,
/// digits, _ or #): its lowercased name and trimmed value.
fn tag(line: &str) -> Option<(String, &str)> {
    let inner = line.strip_prefix('[')?.strip_suffix(']')?;
    let (name, value) = inner.split_once(':')?;
    let mut chars = name.chars();
    let first = chars.next()?;
    let ok = (first.is_ascii_alphabetic() || first == '#') && chars.all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '#');
    ok.then(|| (name.to_lowercase(), value.trim()))
}

/// Python's `round(x, 3)` for the times (half to even is irrelevant at this precision).
fn round3(x: f64) -> f64 {
    (x * 1000.0).round() / 1000.0
}

/// `lyrics.parse_lrc`: text without any time stamp is plain only (`synced` empty).
pub fn parse_lrc(text: &str) -> Lrc {
    let text = text.trim_start_matches('\u{feff}');
    let normal = text.replace("\r\n", "\n").replace('\r', "\n");
    let mut offset = 0.0;
    let mut plain: Vec<&str> = Vec::new();
    let mut keyed: Vec<(f64, usize, &str)> = Vec::new();
    for raw in normal.split('\n') {
        let line = raw.trim();
        if stamp(line).is_none() {
            if let Some((name, value)) = tag(line) {
                if name == "offset" {
                    let digits = value.strip_prefix(['+', '-']).unwrap_or(value);
                    if !digits.is_empty() && digits.bytes().all(|c| c.is_ascii_digit()) {
                        offset = value.trim_start_matches('+').parse::<i64>().unwrap_or(0) as f64 / 1000.0;
                    }
                }
                continue; // metadata ([ar:], [ti:], [length:]…) is not a lyric
            }
        }
        let mut stamps = Vec::new();
        let mut rest = line;
        while let Some((t, used)) = stamp(rest) {
            stamps.push(t);
            rest = &rest[used..];
        }
        let rest = rest.trim();
        for t in stamps {
            keyed.push((t, keyed.len(), rest));
        }
        plain.push(rest);
    }
    if keyed.is_empty() {
        return Lrc { synced: Vec::new(), plain: normal.trim_matches('\n').to_string() };
    }
    keyed.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    let synced = keyed.into_iter().map(|(t, _, line)| (round3((t - offset).max(0.0)), line.to_string())).collect();
    Lrc { synced, plain: plain.join("\n").trim_matches('\n').to_string() }
}

/// `lyrics._key`: sha1 of the song's path as `os.path.normcase(os.path.abspath(p))` gives it
/// on Windows (lowercase, backslashes). The paths the player holds are already absolute.
pub fn key(song: &Path) -> String {
    let s = song.to_string_lossy();
    let norm = if cfg!(windows) { s.replace('/', "\\").to_lowercase() } else { s.into_owned() };
    sha1_smol::Sha1::from(norm.as_bytes()).digest().to_string()
}

/// `lyrics.local_path`: `<stem>.lrc` next to the song, or `<data>/music/lyrics/<key>.lrc`.
pub fn local_path(data_dir: &Path, song: &Path, beside: bool) -> PathBuf {
    if beside {
        song.with_extension("lrc")
    } else {
        data_dir.join("music").join("lyrics").join(format!("{}.lrc", key(song)))
    }
}

/// `lyrics.find`: the song's .lrc text, next to it or in the lyrics folder (UTF-8, a BOM
/// dropped, bad bytes replaced), or None.
pub fn find(data_dir: &Path, song: &Path) -> Option<String> {
    [true, false].into_iter().find_map(|beside| {
        let p = local_path(data_dir, song, beside);
        let bytes = std::fs::read(&p).ok().filter(|_| p.is_file())?;
        let text = String::from_utf8_lossy(&bytes).into_owned();
        Some(text.trim_start_matches('\u{feff}').to_string())
    })
}

// ------------------------------------------------------------------------- LRCLIB

/// `lyrics.API`.
pub const LRCLIB_API: &str = "https://lrclib.net/api";
/// A match's length may differ by at most this much (LRCLIB's own ±2 s).
pub const DUR_SLACK: f64 = 2.0;
pub const DEFAULT_RETRY_AFTER: u64 = 60;
pub const TIMEOUT_MS: u32 = 15_000;

/// `Bakin/<version> (https://github.com/BladeHoly/bakin)`, as the engine sends it.
pub fn user_agent(version: &str) -> String {
    format!("Bakin/{version} (https://github.com/BladeHoly/bakin)")
}

/// What LRCLIB answered (the caller's HTTP client fills it).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HttpAnswer {
    pub status: u16,
    pub retry_after: Option<u64>,
    pub body: Vec<u8>,
}

/// No answer at all.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum HttpFail {
    Offline,
    Timeout,
}

#[derive(Clone, Debug, PartialEq)]
pub enum LyricsError {
    /// LRCLIB answered 429: wait this many seconds before asking again.
    Busy(u64),
    /// No connection or no time.
    Offline(String),
    /// Any other failure, with the engine's message.
    Failed(String),
}

impl LyricsError {
    pub fn message(&self) -> String {
        match self {
            LyricsError::Busy(s) => format!("LRCLIB pidió esperar {s} s."),
            LyricsError::Offline(m) | LyricsError::Failed(m) => m.clone(),
        }
    }
}

/// `lookup`'s answer: the synced LRC (if any), the plain text and whether it's instrumental.
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub lrc: Option<String>,
    pub plain: String,
    pub instrumental: bool,
}

impl Found {
    /// What gets saved: the synced lyrics, else the plain ones (empty for an instrumental).
    pub fn text(&self) -> &str {
        self.lrc.as_deref().filter(|l| !l.is_empty()).unwrap_or(&self.plain)
    }
}

fn found(rec: &serde_json::Value) -> Found {
    let s = |k: &str| rec.get(k).and_then(|v| v.as_str()).filter(|v| !v.is_empty()).map(str::to_string);
    let instrumental = match rec.get("instrumental") {
        Some(serde_json::Value::Bool(b)) => *b,
        Some(serde_json::Value::Null) | None => false,
        Some(serde_json::Value::Number(n)) => n.as_f64() != Some(0.0),
        Some(serde_json::Value::String(s)) => !s.is_empty(),
        Some(_) => true,
    };
    Found { lrc: s("syncedLyrics"), plain: s("plainLyrics").unwrap_or_default(), instrumental }
}

/// The response's JSON, None on a 404 (`_json`); a 429 is [`LyricsError::Busy`].
fn answer_json(a: Result<HttpAnswer, HttpFail>) -> Result<Option<serde_json::Value>, LyricsError> {
    let a = match a {
        Ok(a) => a,
        Err(HttpFail::Timeout) => return Err(LyricsError::Offline("LRCLIB tardó demasiado en responder.".into())),
        Err(HttpFail::Offline) => return Err(LyricsError::Offline("No se pudo conectar con LRCLIB.".into())),
    };
    match a.status {
        429 => Err(LyricsError::Busy(a.retry_after.filter(|s| *s > 0).unwrap_or(DEFAULT_RETRY_AFTER))),
        404 => Ok(None),
        200 => serde_json::from_slice(&a.body).map(Some).map_err(|_| LyricsError::Failed("LRCLIB devolvió una respuesta que no se entiende.".into())),
        n => Err(LyricsError::Failed(format!("LRCLIB respondió con un error ({n})."))),
    }
}

/// The request maker [`lookup`] calls: `(endpoint, params)` → the answer (`"get"` or `"search"`).
pub type Get<'a> = dyn FnMut(&str, &[(&str, String)]) -> Result<HttpAnswer, HttpFail> + 'a;

/// `lyrics.lookup`: the song's lyrics from LRCLIB, or None when it has none (not an error).
/// Tries `/api/get` (needs album and duration), and on a 404 or without them one `/api/search`
/// whose result must be within 2 s of the duration. Only title, artist, album and duration are
/// sent; nothing without a title and an artist. Nothing here retries.
pub fn lookup(get: &mut Get, title: &str, artist: &str, album: &str, duration: Option<f64>) -> Result<Option<Found>, LyricsError> {
    let ws = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ");
    let (title, artist, album) = (ws(title), ws(artist), ws(album));
    if title.is_empty() || artist.is_empty() {
        return Ok(None);
    }
    let dur = duration.filter(|d| d.is_finite() && *d > 0.0);
    if let (false, Some(d)) = (album.is_empty(), dur) {
        let params = [("track_name", title.clone()), ("artist_name", artist.clone()), ("album_name", album.clone()), ("duration", format!("{}", d.round_ties_even() as i64))];
        if let Some(v) = answer_json(get("get", &params))? {
            if v.is_object() {
                return Ok(Some(found(&v)));
            }
        }
    }
    let params = [("track_name", title), ("artist_name", artist)];
    let list = answer_json(get("search", &params))?;
    for rec in list.as_ref().and_then(|v| v.as_array()).into_iter().flatten() {
        if !rec.is_object() {
            continue;
        }
        if let Some(d) = dur {
            match rec.get("duration").and_then(|x| x.as_f64()) {
                Some(x) if (x - d).abs() <= DUR_SLACK => {}
                _ => continue,
            }
        }
        let f = found(rec);
        if f.lrc.is_some() || !f.plain.is_empty() || f.instrumental {
            return Ok(Some(f));
        }
    }
    Ok(None)
}

/// After a 429, nothing is asked until LRCLIB's Retry-After is over (never a retry loop).
#[derive(Default)]
pub struct Hold {
    until: std::sync::Mutex<Option<std::time::Instant>>,
}

impl Hold {
    /// `Err(seconds left)` while held.
    pub fn check(&self) -> Result<(), u64> {
        let u = self.until.lock().unwrap_or_else(|e| e.into_inner());
        let now = std::time::Instant::now();
        match *u {
            Some(t) if t > now => Err((t - now).as_secs_f64().ceil().max(1.0) as u64),
            _ => Ok(()),
        }
    }
    pub fn set(&self, secs: u64) {
        *self.until.lock().unwrap_or_else(|e| e.into_inner()) = Some(std::time::Instant::now() + std::time::Duration::from_secs(secs));
    }
}

/// `lyrics.save`: the lyrics (synced LRC or plain text, as they are) in UTF-8 without a BOM,
/// atomically (a temporary file beside it, then a rename over the old one): next to the song or
/// in `<data>/music/lyrics`. Returns the file.
pub fn save(data_dir: &Path, song: &Path, text: &str, beside: bool) -> std::io::Result<PathBuf> {
    let dest = local_path(data_dir, song, beside);
    let dir = dest.parent().map(Path::to_path_buf).unwrap_or_default();
    std::fs::create_dir_all(&dir)?;
    static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let tmp = dir.join(format!(".lyrics-{}-{}.tmp", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    let body = text.trim_start_matches('\u{feff}');
    if let Err(e) = std::fs::write(&tmp, body.as_bytes()).and_then(|_| std::fs::rename(&tmp, &dest)) {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    Ok(dest)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn synced(r: &Lrc) -> Vec<(f64, &str)> {
        r.synced.iter().map(|(t, l)| (*t, l.as_str())).collect()
    }

    // the cases of tests/test_lyrics.py, one by one
    #[test]
    fn parse_basic_and_metadata_ignored() {
        let r = parse_lrc("[ar:Artist]\n[ti:Title]\n[length:03:20]\n[00:01.50]one\n[01:23.45]two\n");
        assert_eq!(synced(&r), vec![(1.5, "one"), (83.45, "two")]);
        assert_eq!(r.plain, "one\ntwo");
    }

    #[test]
    fn parse_colon_fraction_and_short_minutes() {
        let r = parse_lrc("[01:23:45]colon\n[1:02.5]short\n[00:03]bare\n[00:04.123]ms");
        assert_eq!(synced(&r), vec![(3.0, "bare"), (4.123, "ms"), (62.5, "short"), (83.45, "colon")]);
    }

    #[test]
    fn parse_multiple_stamps_and_sorting() {
        let r = parse_lrc("[00:20.00]verse\n[00:10.00][00:30.00]chorus\n");
        assert_eq!(synced(&r), vec![(10.0, "chorus"), (20.0, "verse"), (30.0, "chorus")]);
        assert_eq!(r.plain, "verse\nchorus");
    }

    #[test]
    fn parse_positive_offset_shows_lyrics_earlier() {
        let r = parse_lrc("[offset:+250]\n[00:01.00]a\n[00:00.10]b");
        assert_eq!(synced(&r), vec![(0.0, "b"), (0.75, "a")]);
    }

    #[test]
    fn parse_negative_offset() {
        let r = parse_lrc("[offset:-500]\n[00:01.00]a");
        assert_eq!(synced(&r), vec![(1.5, "a")]);
    }

    #[test]
    fn parse_empty_lines_kept_crlf_and_bom() {
        let r = parse_lrc("\u{feff}[00:01.00]a\r\n[00:05.00]\r\n[00:09.00]b\r\n");
        assert_eq!(synced(&r), vec![(1.0, "a"), (5.0, ""), (9.0, "b")]);
        assert_eq!(r.plain, "a\n\nb");
    }

    #[test]
    fn parse_plain_only_text() {
        let r = parse_lrc("\u{feff}primera\r\nsegunda\n");
        assert_eq!(r, Lrc { synced: vec![], plain: "primera\nsegunda".into() });
    }

    #[test]
    fn parse_empty() {
        assert_eq!(parse_lrc(""), Lrc::default());
    }

    #[test]
    fn stamps_the_regex_refuses_stay_text() {
        assert!(stamp("[0000:01]").is_none());
        assert!(stamp("[00:123]").is_none());
        assert!(stamp("[00:01.1234]").is_none());
        assert!(stamp("[00:01.]").is_none());
        assert_eq!(stamp("[7:05]x"), Some((425.0, 6)));
        // a line that is all stamps and a tag-looking text after them is a lyric
        let r = parse_lrc("[00:01.00][ar:x]");
        assert_eq!(synced(&r), vec![(1.0, "[ar:x]")]);
    }

    #[test]
    fn the_line_being_sung() {
        let r = parse_lrc("[00:01.00]a\n[00:05.00]\n[00:09.00]b");
        assert_eq!(r.line_at(0.5), None);
        assert_eq!(r.line_at(1.0), Some("a"));
        assert_eq!(r.line_at(6.0), Some(""));
        assert_eq!(r.line_at(100.0), Some("b"));
        assert_eq!(parse_lrc("plain").line_at(3.0), None);
    }

    #[test]
    fn found_next_to_the_song_first_then_in_the_lyrics_folder() {
        let dir = std::env::temp_dir().join(format!("bakin-lyrics-test-{}", std::process::id()));
        let music = dir.join("music-folder");
        std::fs::create_dir_all(&music).unwrap();
        let song = music.join("Tema.opus");
        assert_eq!(find(&dir, &song), None);
        let kept = local_path(&dir, &song, false);
        std::fs::create_dir_all(kept.parent().unwrap()).unwrap();
        std::fs::write(&kept, "\u{feff}[00:01.00]guardada").unwrap();
        assert_eq!(find(&dir, &song).as_deref(), Some("[00:01.00]guardada"));
        std::fs::write(music.join("Tema.lrc"), "[00:01.00]al lado").unwrap();
        assert_eq!(find(&dir, &song).as_deref(), Some("[00:01.00]al lado"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    // ------------------------------------------- LRCLIB: tests/test_lyrics.py's lookups

    fn hit() -> serde_json::Value {
        serde_json::json!({"id": 1, "trackName": "Song", "artistName": "Artist", "albumName": "Album", "duration": 200.0,
            "instrumental": false, "plainLyrics": "hola\nchau", "syncedLyrics": "[00:01.00]hola\n[00:02.00]chau"})
    }

    fn json(v: serde_json::Value) -> Result<HttpAnswer, HttpFail> {
        Ok(HttpAnswer { status: 200, retry_after: None, body: v.to_string().into_bytes() })
    }

    fn status(n: u16) -> Result<HttpAnswer, HttpFail> {
        Ok(HttpAnswer { status: n, ..HttpAnswer::default() })
    }

    /// Answers by endpoint ("get" / "search"); records every call (FakeSession).
    struct Fake {
        get: Option<Result<HttpAnswer, HttpFail>>,
        search: Option<Result<HttpAnswer, HttpFail>>,
        calls: Vec<(String, Vec<(String, String)>)>,
    }

    impl Fake {
        fn new(get: Option<Result<HttpAnswer, HttpFail>>, search: Option<Result<HttpAnswer, HttpFail>>) -> Fake {
            Fake { get, search, calls: vec![] }
        }
        fn run(&mut self, t: &str, a: &str, al: &str, d: Option<f64>) -> Result<Option<Found>, LyricsError> {
            let (g, s) = (self.get.clone(), self.search.clone());
            let calls = &mut self.calls;
            lookup(
                &mut |ep, params| {
                    calls.push((ep.to_string(), params.iter().map(|(k, v)| (k.to_string(), v.clone())).collect()));
                    if ep == "get" { g.clone() } else { s.clone() }.expect("an answer for that endpoint")
                },
                t,
                a,
                al,
                d,
            )
        }
    }

    fn p(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
        pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
    }

    #[test]
    fn lookup_hit_sends_only_the_four_fields() {
        let mut f = Fake::new(Some(json(hit())), None);
        let r = f.run("Song", "Artist", "Album", Some(200.4)).unwrap().unwrap();
        assert_eq!(r, Found { lrc: Some("[00:01.00]hola\n[00:02.00]chau".into()), plain: "hola\nchau".into(), instrumental: false });
        assert_eq!(f.calls, vec![("get".to_string(), p(&[("track_name", "Song"), ("artist_name", "Artist"), ("album_name", "Album"), ("duration", "200")]))]);
        assert_eq!(user_agent("1.0.0"), "Bakin/1.0.0 (https://github.com/BladeHoly/bakin)");
    }

    #[test]
    fn lookup_404_falls_back_to_search_within_2s() {
        let mut other = hit();
        other["duration"] = 150.into();
        other["syncedLyrics"] = "[00:01.00]wrong".into();
        let mut near = hit();
        near["duration"] = 201.5.into();
        near["syncedLyrics"] = "[00:01.00]right".into();
        let mut f = Fake::new(Some(status(404)), Some(json(serde_json::json!([other, near]))));
        let r = f.run("Song", "Artist", "Other album", Some(200.0)).unwrap().unwrap();
        assert_eq!(r.lrc.as_deref(), Some("[00:01.00]right"));
        assert_eq!(f.calls.iter().map(|c| c.0.as_str()).collect::<Vec<_>>(), vec!["get", "search"]);
        assert_eq!(f.calls[1].1, p(&[("track_name", "Song"), ("artist_name", "Artist")]));
    }

    #[test]
    fn lookup_search_outside_2s_is_none_and_both_404_is_none() {
        let mut far = hit();
        far["duration"] = 203.into();
        let mut f = Fake::new(Some(status(404)), Some(json(serde_json::json!([far]))));
        assert_eq!(f.run("Song", "Artist", "Album", Some(200.0)), Ok(None));
        assert_eq!(f.calls.len(), 2);
        let mut f = Fake::new(Some(status(404)), Some(status(404)));
        assert_eq!(f.run("Song", "Artist", "Album", Some(200.0)), Ok(None));
    }

    #[test]
    fn lookup_without_album_goes_straight_to_search() {
        let mut h = hit();
        h["duration"] = 199.into();
        let mut f = Fake::new(None, Some(json(serde_json::json!([h]))));
        assert_eq!(f.run("Song", "Artist", "", Some(200.0)).unwrap().unwrap().plain, "hola\nchau");
        assert_eq!(f.calls.len(), 1);
        assert_eq!(f.calls[0].0, "search");
    }

    #[test]
    fn lookup_instrumental() {
        let mut h = hit();
        h["instrumental"] = true.into();
        h["plainLyrics"] = serde_json::Value::Null;
        h["syncedLyrics"] = serde_json::Value::Null;
        let mut f = Fake::new(Some(json(h)), None);
        let r = f.run("Song", "Artist", "Album", Some(200.0)).unwrap().unwrap();
        assert_eq!(r, Found { lrc: None, plain: String::new(), instrumental: true });
        assert_eq!(r.text(), "");
    }

    #[test]
    fn lookup_429_is_busy_with_retry_after_or_60() {
        let mut f = Fake::new(Some(Ok(HttpAnswer { status: 429, retry_after: Some(120), body: vec![] })), None);
        assert_eq!(f.run("Song", "Artist", "Album", Some(200.0)), Err(LyricsError::Busy(120)));
        assert_eq!(f.calls.len(), 1);
        let mut f = Fake::new(Some(status(404)), Some(status(429)));
        let e = f.run("Song", "Artist", "Album", Some(200.0)).unwrap_err();
        assert_eq!(e, LyricsError::Busy(60));
        assert_eq!(e.message(), "LRCLIB pidió esperar 60 s.");
    }

    #[test]
    fn lookup_network_server_and_json_errors() {
        let mut f = Fake::new(Some(Err(HttpFail::Offline)), None);
        assert!(f.run("Song", "Artist", "Album", Some(200.0)).unwrap_err().message().contains("LRCLIB"));
        assert_eq!(f.calls.len(), 1);
        let mut f = Fake::new(Some(Err(HttpFail::Timeout)), None);
        assert!(matches!(f.run("S", "A", "B", Some(200.0)), Err(LyricsError::Offline(m)) if m.contains("tardó")));
        let mut f = Fake::new(Some(status(500)), None);
        assert!(f.run("S", "A", "B", Some(200.0)).unwrap_err().message().contains("500"));
        let mut f = Fake::new(Some(Ok(HttpAnswer { status: 200, retry_after: None, body: b"<html>".to_vec() })), None);
        assert!(matches!(f.run("S", "A", "B", Some(200.0)), Err(LyricsError::Failed(_))));
    }

    #[test]
    fn lookup_without_title_or_artist_sends_nothing() {
        let mut f = Fake::new(None, None);
        assert_eq!(f.run("", "Artist", "Album", Some(200.0)), Ok(None));
        assert_eq!(f.run("Song", "  ", "Album", Some(200.0)), Ok(None));
        assert!(f.calls.is_empty());
    }

    #[test]
    fn a_hold_refuses_until_its_time() {
        let h = Hold::default();
        assert_eq!(h.check(), Ok(()));
        h.set(60);
        assert!(matches!(h.check(), Err(s) if (59..=60).contains(&s)));
        h.set(0);
        assert_eq!(h.check(), Ok(()));
    }

    #[test]
    fn save_round_trip_both_places_without_bom_and_in_place() {
        for beside in [true, false] {
            let dir = std::env::temp_dir().join(format!("bakin-lyrics-save-{}-{beside}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            let song = dir.join("música").join("Canción.m4a");
            std::fs::create_dir_all(song.parent().unwrap()).unwrap();
            let text = "[00:01.00]ñandú\n[00:02.00]\n[00:03.00]fin\n";
            let p = save(&dir, &song, &format!("\u{feff}{text}"), beside).unwrap();
            assert_eq!(p, local_path(&dir, &song, beside));
            let raw = std::fs::read(&p).unwrap();
            assert!(!raw.starts_with(b"\xef\xbb\xbf"));
            assert_eq!(String::from_utf8(raw).unwrap(), text);
            assert_eq!(find(&dir, &song).as_deref(), Some(text));
            assert!(std::fs::read_dir(p.parent().unwrap()).unwrap().flatten().all(|e| !e.file_name().to_string_lossy().ends_with(".tmp")));
            save(&dir, &song, "solo texto", beside).unwrap();
            assert_eq!(find(&dir, &song).as_deref(), Some("solo texto"));
            assert_eq!(parse_lrc(&find(&dir, &song).unwrap()), Lrc { synced: vec![], plain: "solo texto".into() });
            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    #[test]
    fn the_key_is_pythons() {
        // python (Windows): hashlib.sha1(os.path.normcase(r"C:\Music\Tema.opus").encode()).hexdigest()
        //   = sha1("c:\\music\\tema.opus")
        let want = sha1_smol::Sha1::from("c:\\music\\tema.opus").digest().to_string();
        if cfg!(windows) {
            assert_eq!(key(Path::new(r"C:\Music\Tema.opus")), want);
            assert_eq!(key(Path::new("C:/Music/Tema.opus")), want);
        }
    }
}
