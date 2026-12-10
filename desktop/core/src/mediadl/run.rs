//! Running yt-dlp: the [`Runner`] (its lines become events), [`download`] (every link, retries,
//! cookies when the site asks, YouTube's «not a bot» stops the run), [`analyze`] (`-J`),
//! [`list_ids`] / [`list_entries`] (`--flat-playlist --print`).

use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use super::cookies::{cookie_args, with_vault};
use super::errors::{account_needed, auth_errors, blocked_errors, cookie_db_errors, cookies_expired};
use super::{build_args, classify_media, destination, friendly_error, int, is_private_list, mark_folder, py_str, text, truthy, MediaError, MediaStats, Preset};
use crate::job::{Cancel, Job};
use crate::redact::redact;
use crate::tools::{self, Tools};

/// What one yt-dlp run saw.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Seen {
    pub done: Vec<Value>,
    pub errors: Vec<String>,
    pub started: Vec<Value>,
    pub n_entries: Option<i64>,
    pub cookies_expired: bool,
    pub limit_reached: bool,
}

/// Why a run didn't happen.
#[derive(Debug)]
pub enum RunError {
    /// Stops the whole download (no yt-dlp…).
    Media(MediaError),
    /// This try failed to start (the next one may work).
    Os(String),
}

/// One yt-dlp run with these arguments → (exit code, what it saw). [`Runner`] in Bakin; tests
/// answer with their own.
pub trait Ytdlp {
    fn run(&mut self, args: &[String]) -> Result<(i32, Seen), RunError>;
}

/// One yt-dlp process at a time, in a job of its own; its lines become events.
pub struct Runner<'a> {
    pub emit: &'a dyn Fn(Value),
    pub cancel: Cancel,
    pub verbose: bool,
    pub exe: Option<PathBuf>,
    last_progress: Option<Instant>,
}

fn jtag(line: &str, tag: &str) -> Value {
    serde_json::from_str::<Value>(&line[tag.len()..]).ok().filter(Value::is_object).unwrap_or(json!({}))
}

fn pick(info: &Value, keys: &[&str]) -> serde_json::Map<String, Value> {
    keys.iter().map(|k| (k.to_string(), info.get(*k).cloned().unwrap_or(Value::Null))).collect()
}

impl<'a> Runner<'a> {
    pub fn new(emit: &'a dyn Fn(Value), cancel: Cancel, verbose: bool, exe: Option<PathBuf>) -> Runner<'a> {
        Runner { emit, cancel, verbose, exe, last_progress: None }
    }

    /// One line of yt-dlp's output.
    pub fn line(&mut self, line: &str, seen: &mut Seen) {
        if line.trim().is_empty() {
            return;
        }
        if line.starts_with("[bakin-p]") {
            let p = jtag(line, "[bakin-p]");
            let now = Instant::now();
            if p.get("status").and_then(Value::as_str) == Some("downloading") && self.last_progress.is_some_and(|t| now - t < Duration::from_millis(250)) {
                return;
            }
            self.last_progress = Some(now);
            let total = p.get("total_bytes").filter(|v| truthy(v)).or_else(|| p.get("total_bytes_estimate")).cloned().unwrap_or(Value::Null);
            (self.emit)(json!({
                "kind": "media_progress", "status": p.get("status").cloned().unwrap_or(Value::Null),
                "downloaded": p.get("downloaded_bytes").cloned().unwrap_or(Value::Null), "total": total,
                "speed": p.get("speed").cloned().unwrap_or(Value::Null), "eta": p.get("eta").cloned().unwrap_or(Value::Null),
            }));
        } else if line.starts_with("[bakin-pp]") {
            let p = jtag(line, "[bakin-pp]");
            if p.get("status").and_then(Value::as_str) == Some("started") {
                (self.emit)(json!({"kind": "media_post", "step": p.get("postprocessor").cloned().unwrap_or(Value::Null)}));
            }
        } else if line.starts_with("[bakin-s]") {
            let info = jtag(line, "[bakin-s]");
            seen.started.push(info.get("id").cloned().unwrap_or(Value::Null));
            if let Some(n) = info.get("n_entries").filter(|v| truthy(v)).and_then(super::py_int) {
                seen.n_entries = Some(n);
            }
            let mut ev = serde_json::Map::new();
            ev.insert("kind".into(), json!("media_item"));
            ev.extend(pick(&info, &["id", "title", "uploader", "duration", "playlist_index", "n_entries", "playlist_title", "extractor_key"]));
            (self.emit)(Value::Object(ev));
        } else if line.starts_with("[bakin-d]") {
            let info = jtag(line, "[bakin-d]");
            seen.done.push(info.clone());
            (self.emit)(json!({"kind": "media_file", "id": info.get("id").cloned().unwrap_or(Value::Null), "title": info.get("title").cloned().unwrap_or(Value::Null), "path": info.get("filepath").cloned().unwrap_or(Value::Null)}));
        } else if let Some(rest) = line.strip_prefix("ERROR:") {
            let msg = rest.trim().to_string();
            (self.emit)(json!({"kind": "error", "message": redact(&friendly_error(&msg))}));
            seen.errors.push(msg);
        } else if self.verbose || line.starts_with("WARNING:") {
            if cookies_expired().is_match(line) {
                seen.cookies_expired = true;
            }
            let quiet = {
                let l = line.to_lowercase();
                l.contains("falling back") || l.contains("has already been") || l.contains("sleeping")
            };
            if self.verbose || !quiet {
                (self.emit)(json!({"kind": "media_raw", "message": redact(line)})); // signed URLs, cookie names
            }
        }
    }
}

impl Ytdlp for Runner<'_> {
    fn run(&mut self, args: &[String]) -> Result<(i32, Seen), RunError> {
        let exe = self.exe.clone().ok_or_else(|| RunError::Media(MediaError("Falta yt-dlp: instálalo desde «Herramientas».".into())))?;
        let job = Job::new();
        let mut cmd = tools::command(&exe);
        cmd.args(args).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped());
        let spawned = match &job {
            Some(j) => j.spawn(&mut cmd),
            None => crate::job::guard(&cmd).and_then(|_| cmd.spawn()),
        };
        let mut child = spawned.map_err(|e| RunError::Os(e.to_string()))?;
        let (tx, rx) = mpsc::channel::<String>();
        let mut readers = Vec::new();
        for pipe in [child.stdout.take().map(|p| Box::new(p) as Box<dyn std::io::Read + Send>), child.stderr.take().map(|p| Box::new(p) as Box<dyn std::io::Read + Send>)].into_iter().flatten() {
            let tx = tx.clone();
            readers.push(std::thread::spawn(move || {
                let mut r = BufReader::new(pipe);
                let mut buf = Vec::new();
                while r.read_until(b'\n', &mut buf).map(|n| n > 0).unwrap_or(false) {
                    let s = String::from_utf8_lossy(&buf).trim_end_matches(['\r', '\n']).to_string();
                    if tx.send(s).is_err() {
                        break;
                    }
                    buf.clear();
                }
            }));
        }
        drop(tx);
        // the ✕: the whole tree at once (yt-dlp.exe is two processes, and it starts ffmpeg)
        let done = Cancel::new();
        let watcher = {
            let (cancel, done, job) = (self.cancel.clone(), done.clone(), job.clone());
            std::thread::spawn(move || loop {
                if done.is_set() {
                    return;
                }
                if cancel.wait(Duration::from_millis(300)) {
                    if let Some(j) = &job {
                        j.terminate();
                    }
                    return;
                }
            })
        };
        let mut seen = Seen::default();
        for line in rx {
            self.line(&line, &mut seen);
        }
        for r in readers {
            let _ = r.join();
        }
        let code = child.wait().ok().and_then(|s| s.code()).unwrap_or(1);
        done.set();
        let _ = watcher.join();
        Ok((code, seen))
    }
}

/// A run made with cookies that still wasn't logged in.
fn cookies_failed(seen: &Seen) -> bool {
    seen.cookies_expired || seen.errors.iter().any(|e| account_needed().is_match(e) && !blocked_errors().is_match(e))
}

/// How a download goes, besides the links and the preset.
#[derive(Clone, Copy, Debug)]
pub struct Opts {
    pub verbose: bool,
    pub retry_on_partial: bool,
    pub mark: bool,
    pub max_downloads: Option<u64>,
}

impl Default for Opts {
    fn default() -> Self {
        Opts { verbose: false, retry_on_partial: false, mark: true, max_downloads: None }
    }
}

fn run_with_retries(ytdlp: &mut dyn Ytdlp, preset: &Preset, url: &str, out_dir: &Path, cookies: bool, retry_on_partial: bool, tools: &Tools, emit: &dyn Fn(Value), cancel: &Cancel) -> Result<Option<Seen>, MediaError> {
    let attempts = int(preset, "retries").max(1);
    for attempt in 1..=attempts {
        if attempt > 1 {
            let wait = 2u64.pow(attempt as u32);
            emit(json!({"kind": "info", "message": format!("Reintento {attempt}/{attempts} en {wait} s…")}));
            if cancel.wait(Duration::from_secs(wait)) {
                return Ok(None);
            }
        }
        let args = build_args(preset, url, out_dir, cookies, tools)?;
        let (code, mut seen) = match ytdlp.run(&args) {
            Ok(r) => r,
            Err(RunError::Media(e)) => return Err(e),
            Err(RunError::Os(e)) => {
                emit(json!({"kind": "error", "message": format!("No se pudo ejecutar yt-dlp: {e}")}));
                continue;
            }
        };
        if cancel.is_set() || code == 0 {
            return Ok(Some(seen));
        }
        if code == 101 {
            // --max-downloads reached: today's budget is spent
            seen.limit_reached = true;
            return Ok(Some(seen));
        }
        if seen.errors.iter().any(|e| cookie_db_errors().is_match(e) || blocked_errors().is_match(e)) {
            // retrying won't unlock the cookie database, and hammering YouTube after «not a bot»
            // only makes the block last longer
            return Ok(Some(seen));
        }
        if code == 1 {
            // with --ignore-errors, 1 means «some items failed»: retry only single forced re-downloads
            if retry_on_partial && seen.done.is_empty() && attempt < attempts {
                continue;
            }
            return Ok(Some(seen));
        }
        emit(json!({"kind": "warn", "message": format!("yt-dlp terminó con el código {code}.")}));
    }
    Ok(None)
}

fn dedup(v: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for x in v {
        if !out.contains(x) {
            out.push(x.clone());
        }
    }
    out
}

/// Invoke-Download for every link, with the pause between links (`mediadl.download`).
#[allow(clippy::too_many_arguments)]
pub fn download(urls: &[String], preset: &Preset, root: &Path, app_dir: &Path, tools: &Tools, emit: &dyn Fn(Value), cancel: &Cancel, ytdlp: &mut dyn Ytdlp, o: Opts) -> Result<MediaStats, MediaError> {
    with_vault(app_dir, preset, || download_inner(urls, preset, root, tools, emit, cancel, ytdlp, o))
}

#[allow(clippy::too_many_arguments)]
fn download_inner(urls: &[String], preset: &Preset, root: &Path, tools: &Tools, emit: &dyn Fn(Value), cancel: &Cancel, ytdlp: &mut dyn Ytdlp, o: Opts) -> Result<MediaStats, MediaError> {
    let out_dir = destination(preset, root);
    if o.mark {
        mark_folder(&out_dir, preset).map_err(|e| MediaError(format!("No se pudo crear la carpeta: {e}")))?;
    } else {
        std::fs::create_dir_all(&out_dir).map_err(|e| MediaError(format!("No se pudo crear la carpeta: {e}")))?;
    }
    let mut stats = MediaStats { urls: urls.len(), ..MediaStats::default() };
    let mut preset = preset.clone();
    if let Some(m) = o.max_downloads.filter(|m| *m > 0) {
        preset.insert("_max_downloads".into(), json!(m));
    }
    let mode = text(&preset, "cookies_mode").to_string();
    for (i, url) in urls.iter().enumerate() {
        if cancel.is_set() {
            break;
        }
        if i > 0 {
            let wait = int(&preset, "playlist_delay");
            if wait > 0 {
                emit(json!({"kind": "wait", "seconds": wait, "message": "pausa entre enlaces"}));
                if cancel.wait(Duration::from_secs(wait as u64)) {
                    break;
                }
            }
        }
        emit(json!({"kind": "media_url", "url": url, "index": i + 1, "count": urls.len()}));
        let use_cookies = mode == "always";
        let mut seen = run_with_retries(ytdlp, &preset, url, &out_dir, use_cookies, o.retry_on_partial, tools, emit, cancel)?;
        if use_cookies && seen.as_ref().is_some_and(cookies_failed) {
            stats.cookies_bad = true;
        }
        if use_cookies && !cancel.is_set() && seen.as_ref().is_some_and(|s| s.errors.iter().any(|e| cookie_db_errors().is_match(e))) {
            // the browser is open and locks its cookies: public content doesn't need them
            emit(json!({"kind": "warn", "message": "No se pudieron leer las cookies (¿el navegador está abierto?): se intenta sin cookies."}));
            seen = run_with_retries(ytdlp, &preset, url, &out_dir, false, o.retry_on_partial, tools, emit, cancel)?;
        }
        let asked = seen.as_ref().is_some_and(|s| {
            s.errors.iter().any(|e| auth_errors().is_match(e))
                // «not a bot» is YouTube flagging the connection, not a song that needs an account
                && !s.errors.iter().any(|e| blocked_errors().is_match(e))
        });
        if mode == "auto" && !cancel.is_set() && asked {
            emit(json!({"kind": "info", "message": "El sitio pidió iniciar sesión: se reintenta con las cookies del preset."}));
            let retry = run_with_retries(ytdlp, &preset, url, &out_dir, true, o.retry_on_partial, tools, emit, cancel)?;
            if let Some(r) = retry {
                if cookies_failed(&r) {
                    stats.cookies_bad = true;
                }
                let first = seen.take().unwrap_or_default();
                let mut errors: Vec<String> = first.errors.iter().filter(|e| !auth_errors().is_match(e)).cloned().collect();
                errors.extend(r.errors.iter().cloned());
                let mut done = first.done.clone();
                done.extend(r.done.iter().cloned());
                seen = Some(Seen { errors, done, ..r });
            }
        }
        let Some(seen) = seen else { continue };
        for d in &seen.done {
            let p = PathBuf::from(d.get("filepath").and_then(Value::as_str).unwrap_or(""));
            if p.is_file() {
                stats.bytes += std::fs::metadata(&p).map(|m| m.len()).unwrap_or(0);
                stats.files.push(p.display().to_string());
            }
        }
        stats.done += seen.done.len();
        if seen.limit_reached {
            stats.limit_reached = true;
        }
        let unique = dedup(&seen.errors);
        stats.failed += unique.len();
        for e in &unique {
            if stats.errors.len() < 5 {
                stats.errors.push(friendly_error(e.trim().trim_start_matches("ERROR:").trim_start()));
            }
        }
        if seen.errors.iter().any(|e| blocked_errors().is_match(e)) {
            stats.blocked = true;
            break;
        }
        // items in the archive are skipped silently, before they «start»
        let mut started: Vec<String> = seen.started.iter().map(|v| v.to_string()).collect();
        started.sort();
        started.dedup();
        if let Some(n) = seen.n_entries.filter(|n| *n > 0) {
            stats.skipped += (n - started.len() as i64).max(0) as usize;
        } else if started.is_empty() && seen.errors.is_empty() {
            stats.skipped += 1;
        }
    }
    Ok(stats)
}

fn first_error(err: &str, fallback: &str) -> String {
    err.lines().find(|l| l.starts_with("ERROR")).map(str::to_string).unwrap_or_else(|| fallback.to_string())
}

/// What a link holds, without downloading (one `yt-dlp -J --flat-playlist`): cookies only if the
/// preset always uses them, the list is private, or the site asks.
pub fn analyze(url: &str, preset: &Preset, app_dir: &Path, tools: &Tools, cancel: Option<&Cancel>) -> Result<Value, MediaError> {
    let exe = tools.ytdlp.clone().ok_or_else(|| MediaError("Falta yt-dlp: instálalo desde «Herramientas».".into()))?;
    with_vault(app_dir, preset, || {
        let run = |with_cookies: bool| -> Result<(Option<i32>, Vec<u8>, String), MediaError> {
            let mut c = tools::command(&exe);
            c.args(["-J", "--flat-playlist", "--no-warnings", "--yes-playlist"]);
            if let Some(d) = &tools.deno {
                c.arg("--js-runtimes").arg(format!("deno:{}", d.display()));
            }
            if with_cookies {
                c.args(cookie_args(preset)?);
            }
            c.args(["--", url]);
            let cap = tools::run_capture(c, Duration::from_secs(300), cancel).map_err(|e| MediaError(format!("No se pudo ejecutar yt-dlp: {e}")))?;
            if cap.timed_out {
                return Err(MediaError("Analizar el enlace tardó demasiado.".into()));
            }
            Ok((cap.code, cap.stdout, String::from_utf8_lossy(&cap.stderr).into_owned()))
        };
        let cookies_first = text(preset, "cookies_mode") == "always" || is_private_list(url);
        let (mut code, mut out, mut err) = run(cookies_first)?;
        if code != Some(0) && !cookies_first && text(preset, "cookies_mode") == "auto" && auth_errors().is_match(&err) && !blocked_errors().is_match(&err) {
            (code, out, err) = run(true)?;
        }
        if code != Some(0) || String::from_utf8_lossy(&out).trim().is_empty() {
            let tail: String = {
                let t = err.trim();
                let n = t.chars().count();
                t.chars().skip(n.saturating_sub(300)).collect()
            };
            let msg = first_error(&err, if tail.is_empty() { "sin datos" } else { &tail });
            return Err(MediaError(friendly_error(msg.replace("ERROR:", "").trim())));
        }
        let info: Value = serde_json::from_slice(&out).map_err(|_| MediaError("yt-dlp devolvió datos que no se pudieron leer.".into()))?;
        Ok(summarize(&info, url))
    })
}

fn or_null(v: Option<&Value>) -> Value {
    v.cloned().unwrap_or(Value::Null)
}

fn either(info: &Value, a: &str, b: &str) -> Value {
    info.get(a).filter(|v| truthy(v)).or_else(|| info.get(b)).cloned().unwrap_or(Value::Null)
}

/// A small thumbnail URL for a playlist entry: YouTube's own image CDN only.
pub fn entry_thumb(e: &Value) -> String {
    let vid = e.get("id").filter(|v| truthy(v)).map(py_str).unwrap_or_default();
    let ie = e.get("ie_key").filter(|v| truthy(v)).map(py_str).unwrap_or_default().to_lowercase();
    if (ie == "youtube" || ie.is_empty()) && vid.len() == 11 && vid.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-') {
        return format!("https://i.ytimg.com/vi/{vid}/mqdefault.jpg");
    }
    String::new()
}

/// What `analyze` shows of `yt-dlp -J`'s output (also fed directly by tests).
pub fn summarize(info: &Value, url: &str) -> Value {
    let page = info.get("webpage_url").filter(|v| truthy(v)).cloned().unwrap_or(json!(url));
    if let Some(entries) = info.get("entries").filter(|e| !e.is_null()) {
        let rows: Vec<Value> = entries
            .as_array()
            .into_iter()
            .flatten()
            .enumerate()
            .filter(|(_, e)| e.is_object())
            .map(|(i, e)| {
                json!({
                    "index": e.get("playlist_index").filter(|v| truthy(v)).cloned().unwrap_or(json!(i + 1)),
                    "id": or_null(e.get("id")),
                    "title": e.get("title").filter(|v| truthy(v)).cloned().unwrap_or_else(|| or_null(e.get("id"))),
                    "duration": or_null(e.get("duration")),
                    "uploader": either(e, "uploader", "channel"),
                    "thumb": entry_thumb(e),
                })
            })
            .collect();
        let count = rows.len();
        return json!({"type": "playlist", "title": or_null(info.get("title")), "uploader": either(info, "uploader", "channel"), "count": count,
            "entries": rows.into_iter().take(5000).collect::<Vec<_>>(), "url": page, "detected": classify_media(info, url)});
    }
    let formats: Vec<&Value> = info.get("formats").and_then(Value::as_array).into_iter().flatten().collect();
    let codec = |f: &Value, k: &str| f.get(k).filter(|v| truthy(v)).map(py_str).unwrap_or_else(|| "none".into());
    let heights: Vec<i64> = formats.iter().filter(|f| codec(f, "vcodec") != "none").map(|f| f.get("height").and_then(super::py_int).unwrap_or(0)).collect();
    let abr = |f: &Value| f.get("abr").and_then(Value::as_f64).unwrap_or(0.0);
    let mut audio: Option<&Value> = None;
    for f in formats.iter().filter(|f| codec(f, "acodec") != "none" && codec(f, "vcodec") == "none") {
        if audio.is_none_or(|a| abr(f) > abr(a)) {
            audio = Some(f);
        }
    }
    let audio_text = audio
        .map(|a| {
            let c = a.get("acodec").and_then(Value::as_str).unwrap_or("").split('.').next().unwrap_or("").to_string();
            format!("{c} {} kbps", abr(a).round_ties_even() as i64)
        })
        .unwrap_or_default();
    let mut subs: Vec<String> = info.get("subtitles").and_then(Value::as_object).map(|m| m.keys().cloned().collect()).unwrap_or_default();
    subs.sort();
    let chapters: Vec<Value> = info
        .get("chapters")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(|c| json!({"title": or_null(c.get("title")), "start": or_null(c.get("start_time")), "end": or_null(c.get("end_time"))}))
        .collect();
    json!({"type": "video", "title": or_null(info.get("title")), "uploader": either(info, "uploader", "channel"),
        "duration": or_null(info.get("duration")), "thumbnail": or_null(info.get("thumbnail")), "id": or_null(info.get("id")),
        "max_height": heights.iter().max().copied().unwrap_or(0), "audio": audio_text, "chapters": chapters, "subtitles": subs,
        "auto_subtitles": info.get("automatic_captions").and_then(Value::as_object).map(|m| m.len()).unwrap_or(0),
        "age_limit": info.get("age_limit").filter(|v| truthy(v)).cloned().unwrap_or(json!(0)), "is_live": info.get("is_live").is_some_and(truthy),
        "url": page, "detected": classify_media(info, url)})
}

fn listing(exe: &Path, args: &[&str], cookies: Option<Vec<String>>, deno: Option<&Path>, url: &str, cancel: Option<&Cancel>) -> Result<(Option<i32>, String, String), MediaError> {
    let mut c = tools::command(exe);
    c.args(args);
    if let Some(ck) = cookies {
        c.args(ck);
    }
    if let Some(d) = deno {
        c.arg("--js-runtimes").arg(format!("deno:{}", d.display()));
    }
    c.args(["--", url]);
    let cap = tools::run_capture(c, Duration::from_secs(1200), cancel).map_err(|e| MediaError(format!("No se pudo ejecutar yt-dlp: {e}")))?;
    if cap.timed_out {
        return Err(MediaError("Leer la lista tardó demasiado.".into()));
    }
    Ok((cap.code, String::from_utf8_lossy(&cap.stdout).into_owned(), String::from_utf8_lossy(&cap.stderr).into_owned()))
}

/// The video ids of a playlist, without downloading, with the preset's cookies (private lists).
pub fn list_ids(url: &str, preset: &Preset, app_dir: &Path, tools: &Tools, cancel: &Cancel) -> Result<Vec<String>, MediaError> {
    let exe = tools.ytdlp.clone().ok_or_else(|| MediaError("Falta yt-dlp: instálalo desde «Herramientas».".into()))?;
    with_vault(app_dir, preset, || {
        let cookies = if text(preset, "cookies_mode") != "off" { Some(cookie_args(preset)?) } else { None };
        let (_, out, err) = listing(&exe, &["--flat-playlist", "--print", "%(id)s", "--no-warnings"], cookies, tools.deno.as_deref(), url, Some(cancel))?;
        let mut ids: Vec<String> = Vec::new();
        for x in out.lines().map(str::trim) {
            if x.len() == 11 && x.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-') && !ids.iter().any(|i| i == x) {
                ids.push(x.to_string());
            }
        }
        if ids.is_empty() {
            let msg = first_error(&err, "sin canciones");
            return Err(MediaError(format!("No se pudo leer la lista: {}", friendly_error(msg.replace("ERROR:", "").trim()))));
        }
        Ok(ids)
    })
}

/// (extractor, id) of everything a channel/playlist holds right now: what «only new from now on»
/// marks as seen.
pub fn list_entries(url: &str, preset: &Preset, app_dir: &Path, tools: &Tools) -> Result<Vec<(String, String)>, MediaError> {
    let exe = tools.ytdlp.clone().ok_or_else(|| MediaError("Falta yt-dlp: instálalo desde «Herramientas».".into()))?;
    with_vault(app_dir, preset, || {
        let cookies = if text(preset, "cookies_mode") == "always" || is_private_list(url) { Some(cookie_args(preset)?) } else { None };
        let (code, out, err) = listing(&exe, &["--flat-playlist", "--print", "%(ie_key)s %(id)s", "--no-warnings"], cookies, None, url, None)?;
        let rows: Vec<(String, String)> = out
            .lines()
            .filter_map(|l| {
                let parts: Vec<&str> = l.split_whitespace().collect();
                (parts.len() == 2 && parts[0] != "NA" && parts[1].chars().all(|c| c.is_alphanumeric() || c == '_' || c == '-')).then(|| (parts[0].to_lowercase(), parts[1].to_string()))
            })
            .collect();
        if code != Some(0) && rows.is_empty() {
            return Err(MediaError(friendly_error(first_error(&err, "sin datos").replace("ERROR:", "").trim())));
        }
        Ok(rows)
    })
}

/// Whether a preset's run uses cookies at all (the vault, a file, a browser).
pub fn needs_cookies(preset: &Preset) -> bool {
    text(preset, "cookies_mode") != "off"
}

