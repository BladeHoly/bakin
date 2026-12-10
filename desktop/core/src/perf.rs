//! Development Performance Telemetry (2026-12, the user's «que se mida real cada cosa»): real
//! timings of what Bakin does, while the user uses it, written to `<data>/logs/perf.jsonl`.
//!
//! What it is, and what it never is:
//! * **Off by default, in every build.** Configuración › General › Desarrollo turns it on
//!   («Telemetría de rendimiento (desarrollo)», `ui-state.json`'s [`PREF`]); `BAKIN_TELEMETRY=1`
//!   forces it on for a run, `BAKIN_TELEMETRY=0` off, **only in a test copy** (`BAKIN_HOME` set):
//!   on the user's install no variable can turn it on. While it's off nothing is measured, no
//!   thread runs and the file isn't touched: every call below is one atomic load (`gate()`; a
//!   test reads this file and fails on a record path that doesn't ask it, QA C1045).
//! * **Local only.** There is no network code here: the records go to a file under the data
//!   folder, rotated at 5 MB with three old copies (like `shell.log`), and nowhere else.
//!   `tools/perfreport` reads them.
//! * **No personal content.** A record is a kind, a name and numbers. Names and field keys are
//!   `&'static str` (literals in Bakin's code: a song's title, a path, a search or a URL can't get
//!   here without leaking memory on purpose), and are checked again on the way out ([`safe_name`]:
//!   lowercase words joined by dots, no file extension), and the whole line goes through the
//!   redactor. Numbers only: durations, counts and sizes.
//! * **Cheap.** Callers check one atomic; frames and repeated timings are summed into histograms
//!   in memory; lines go through a bounded channel to a writer thread that writes in batches, off
//!   the UI thread (a full channel drops the record, it never waits).
//!
//! One line per record: `{"t":<unix ms>,"up":<s since start>,"k":<kind>,"n":<name>,"ms":<f64>,
//! <field>:<number>…}`.

use std::collections::HashMap;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, SyncSender, TrySendError};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// The file, under `<data>/logs/`.
pub const FILE: &str = "perf.jsonl";
pub const MAX_BYTES: u64 = 5 * 1024 * 1024;
pub const BACKUPS: usize = 3;
/// `ui-state.json`'s key for the switch («on» / «off»; missing = off).
pub const PREF: &str = "perf.telemetry";
/// A UI action slower than this is recorded by name (`slow`).
pub const SLOW_MS: f64 = 100.0;
/// A frame whose work takes longer than one 60 Hz refresh missed it.
pub const DROPPED_MS: f64 = 1000.0 / 60.0;
/// Frames, repeated timings and counters are summarised this often (while there are any).
pub const SUMMARY_EVERY: Duration = Duration::from_secs(10);
/// Memory is sampled this often.
pub const MEMORY_EVERY: Duration = Duration::from_secs(60);
/// The writer writes at least this often (and when its batch grows big).
const FLUSH_EVERY: Duration = Duration::from_secs(2);
const BATCH_BYTES: usize = 64 * 1024;
/// Records waiting for the writer; more are dropped (never wait on the UI thread).
const CHANNEL: usize = 8192;

/// The log file in a data folder.
pub fn file(data_dir: &Path) -> PathBuf {
    data_dir.join("logs").join(FILE)
}

// ------------------------------------------------------------------ names and lines

/// A name or field key as it may be written: lowercase ASCII words (`a-z`, digits, `_`) joined by
/// single dots, starting with a letter, at most 48 long, and never ending in a file extension.
/// Anything else becomes `other`.
pub fn safe_name(s: &str) -> &str {
    const EXT: [&str; 24] = [
        "mp3", "flac", "m4a", "opus", "ogg", "wav", "aac", "wma", "jpg", "jpeg", "png", "webp", "gif", "bmp", "mp4", "mkv", "webm", "mov", "avi",
        "json", "txt", "lrc", "exe", "zip",
    ];
    let ok = !s.is_empty()
        && s.len() <= 48
        && s.as_bytes()[0].is_ascii_lowercase()
        && s.split('.').all(|w| !w.is_empty() && w.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_'))
        && !s.rsplit('.').next().is_some_and(|last| s.contains('.') && EXT.contains(&last));
    if ok {
        s
    } else {
        "other"
    }
}

fn num(x: f64) -> String {
    if !x.is_finite() {
        return "null".into();
    }
    let r = (x * 100.0).round() / 100.0;
    if r == r.trunc() && r.abs() < 1e15 {
        format!("{}", r as i64)
    } else {
        format!("{r}")
    }
}

/// One record as a JSON line (no newline), already checked and redacted.
pub fn record_line(unix_ms: u64, up_s: f64, kind: &str, name: &str, ms: Option<f64>, fields: &[(&str, f64)]) -> String {
    let mut s = format!("{{\"t\":{unix_ms},\"up\":{},\"k\":\"{}\",\"n\":\"{}\"", num(up_s), safe_name(kind), safe_name(name));
    if let Some(ms) = ms {
        s.push_str(&format!(",\"ms\":{}", num(ms)));
    }
    for (k, v) in fields {
        let k = safe_name(k);
        if matches!(k, "t" | "up" | "k" | "n" | "ms") {
            continue;
        }
        s.push_str(&format!(",\"{k}\":{}", num(*v)));
    }
    s.push('}');
    scrub(&s)
}

#[cfg(feature = "downloads")]
fn scrub(s: &str) -> String {
    crate::redact::redact(s)
}
#[cfg(not(feature = "downloads"))]
fn scrub(s: &str) -> String {
    s.to_string()
}

// ------------------------------------------------------------------ histograms

/// Times in 0.1 ms buckets up to 1 s (slower ones land in the last bucket; the max is kept apart).
#[derive(Clone, Debug)]
pub struct Hist {
    buckets: Vec<u32>,
    count: u64,
    sum: f64,
    max: f64,
    over: u64,
}

const BUCKET_MS: f64 = 0.1;
const BUCKETS: usize = 10_000;

impl Default for Hist {
    fn default() -> Self {
        Hist { buckets: Vec::new(), count: 0, sum: 0.0, max: 0.0, over: 0 }
    }
}

impl Hist {
    pub fn add(&mut self, ms: f64) {
        if !ms.is_finite() || ms < 0.0 {
            return;
        }
        if self.buckets.is_empty() {
            self.buckets = vec![0; BUCKETS + 1];
        }
        let i = ((ms / BUCKET_MS) as usize).min(BUCKETS);
        self.buckets[i] += 1;
        self.count += 1;
        self.sum += ms;
        self.max = self.max.max(ms);
        if ms > DROPPED_MS {
            self.over += 1;
        }
    }
    pub fn count(&self) -> u64 {
        self.count
    }
    /// The `p`-th percentile in ms (the bucket's upper edge, never above the max seen).
    pub fn percentile(&self, p: f64) -> Option<f64> {
        if self.count == 0 {
            return None;
        }
        let rank = ((p / 100.0) * self.count as f64).ceil().max(1.0) as u64;
        let mut seen = 0u64;
        for (i, n) in self.buckets.iter().enumerate() {
            seen += *n as u64;
            if seen >= rank {
                return Some(if i == BUCKETS { self.max } else { ((i + 1) as f64 * BUCKET_MS).min(self.max) });
            }
        }
        Some(self.max)
    }
    fn fields(&self, prefix: &'static [&'static str; 6]) -> Vec<(&'static str, f64)> {
        vec![
            (prefix[0], self.count as f64),
            (prefix[1], self.percentile(50.0).unwrap_or(0.0)),
            (prefix[2], self.percentile(95.0).unwrap_or(0.0)),
            (prefix[3], self.percentile(99.0).unwrap_or(0.0)),
            (prefix[4], self.max),
            (prefix[5], if self.count > 0 { self.sum / self.count as f64 } else { 0.0 }),
        ]
    }
}

/// One window's frames since the last summary.
#[derive(Default)]
struct Frames {
    still: Hist,
    scroll: Hist,
}

const STILL: [&str; 6] = ["frames", "p50", "p95", "p99", "max", "avg"];
const SCROLL: [&str; 6] = ["scroll_frames", "scroll_p50", "scroll_p95", "scroll_p99", "scroll_max", "scroll_avg"];
const SAMPLE: [&str; 6] = ["count", "p50", "p95", "p99", "max", "avg"];

/// The summary lines of what was gathered (then forgotten): frames per window, repeated timings,
/// counters.
fn summary_lines(frames: HashMap<&'static str, Frames>, samples: HashMap<&'static str, Hist>, counts: HashMap<&'static str, f64>, period_s: f64, out: &mut Vec<Line>) {
    for (window, f) in frames {
        let all = f.still.count + f.scroll.count;
        if all == 0 {
            continue;
        }
        let mut both = f.still.clone();
        if both.buckets.is_empty() {
            both = f.scroll.clone();
        } else if !f.scroll.buckets.is_empty() {
            for (a, b) in both.buckets.iter_mut().zip(&f.scroll.buckets) {
                *a += b;
            }
            both.count += f.scroll.count;
            both.sum += f.scroll.sum;
            both.max = both.max.max(f.scroll.max);
            both.over += f.scroll.over;
        }
        let mut fields = both.fields(&STILL);
        fields.push(("dropped", both.over as f64));
        fields.push(("scrolling", if f.scroll.count > 0 { 1.0 } else { 0.0 }));
        fields.extend(f.scroll.fields(&SCROLL).into_iter().filter(|_| f.scroll.count > 0));
        fields.push(("period_s", period_s));
        out.push(Line::new("frames", window, None, fields));
    }
    for (name, h) in samples {
        if h.count > 0 {
            out.push(Line::new("agg", name, h.percentile(50.0), h.fields(&SAMPLE)));
        }
    }
    for (name, n) in counts {
        out.push(Line::new("count", name, None, vec![("count", n), ("period_s", period_s)]));
    }
}

// ------------------------------------------------------------------ the file

/// `perf.jsonl` → `perf.jsonl.1` → … → `perf.jsonl.{backups}`.
pub struct Rotating {
    path: PathBuf,
    max: u64,
    backups: usize,
    size: u64,
    file: Option<std::fs::File>,
}

impl Rotating {
    pub fn new(path: PathBuf, max: u64, backups: usize) -> Rotating {
        let size = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
        Rotating { path, max, backups, size, file: None }
    }

    fn rotated(&self, n: usize) -> PathBuf {
        let mut p = self.path.clone().into_os_string();
        p.push(format!(".{n}"));
        PathBuf::from(p)
    }

    fn rotate(&mut self) {
        self.file = None;
        let _ = std::fs::remove_file(self.rotated(self.backups));
        for n in (1..self.backups).rev() {
            let _ = std::fs::rename(self.rotated(n), self.rotated(n + 1));
        }
        let _ = std::fs::rename(&self.path, self.rotated(1));
        self.size = 0;
    }

    /// Appends whole lines (each one with its newline), rotating between them.
    pub fn write_lines(&mut self, lines: &[String]) {
        let mut chunk = Vec::with_capacity(lines.iter().map(|l| l.len() + 1).sum());
        for l in lines {
            let n = l.len() as u64 + 1;
            if self.size + chunk.len() as u64 + n > self.max && self.size + chunk.len() as u64 > 0 {
                self.append(&chunk);
                chunk.clear();
                self.rotate();
            }
            chunk.extend_from_slice(l.as_bytes());
            chunk.push(b'\n');
        }
        self.append(&chunk);
    }

    fn append(&mut self, bytes: &[u8]) {
        if bytes.is_empty() {
            return;
        }
        if self.file.is_none() {
            if let Some(dir) = self.path.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            self.file = std::fs::OpenOptions::new().create(true).append(true).open(&self.path).ok();
            self.size = std::fs::metadata(&self.path).map(|m| m.len()).unwrap_or(0);
        }
        if let Some(f) = self.file.as_mut() {
            if f.write_all(bytes).is_ok() {
                self.size += bytes.len() as u64;
            }
        }
    }
}

// ------------------------------------------------------------------ the global state

/// A record before it's a line (built on the caller's thread: names are static, fields numbers).
pub struct Line {
    unix_ms: u64,
    up_s: f64,
    kind: &'static str,
    name: &'static str,
    ms: Option<f64>,
    fields: Vec<(&'static str, f64)>,
}

impl Line {
    fn new(kind: &'static str, name: &'static str, ms: Option<f64>, fields: Vec<(&'static str, f64)>) -> Line {
        let unix_ms = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0);
        let up_s = G.get().map(|g| g.started.elapsed().as_secs_f64()).unwrap_or(0.0);
        Line { unix_ms, up_s, kind, name, ms, fields }
    }
    fn text(&self) -> String {
        let f: Vec<(&str, f64)> = self.fields.iter().map(|(k, v)| (*k, *v)).collect();
        record_line(self.unix_ms, self.up_s, self.kind, self.name, self.ms, &f)
    }
}

enum Msg {
    Line(Line),
    Flush(std::sync::mpsc::Sender<()>),
}

/// Something measured until the window paints next (a screen's first paint, search results).
struct UntilPaint {
    window: &'static str,
    kind: &'static str,
    name: &'static str,
    since: Instant,
    fields: Vec<(&'static str, f64)>,
}

struct Global {
    dir: PathBuf,
    started: Instant,
    /// ms the process had lived when [`init`] ran (Windows' own creation time).
    age_at_init_ms: f64,
    tx: Mutex<Option<SyncSender<Msg>>>,
    /// The `bakin-perf` thread, while it lives (QA C1044: gone after «off»).
    writer: Mutex<Option<std::thread::JoinHandle<()>>>,
    frames: Mutex<HashMap<&'static str, Frames>>,
    samples: Mutex<HashMap<&'static str, Hist>>,
    counts: Mutex<HashMap<&'static str, f64>>,
    pending: Mutex<Vec<UntilPaint>>,
    startup_done: Mutex<Vec<&'static str>>,
    /// On when [`init`] ran: only then are the startup marks the startup's (QA C1035).
    from_start: bool,
}

static ON: AtomicBool = AtomicBool::new(false);
static G: OnceLock<Global> = OnceLock::new();
/// Calls that went through the switch while it was on (QA C1044: «off» means this stops).
static PASSED: AtomicU64 = AtomicU64::new(0);

/// The switch every record goes through (QA C1045: a test reads this file and fails on a record
/// path that doesn't ask it first). Off: false, nothing counted. On: true, and counted.
#[inline]
fn gate() -> bool {
    if !ON.load(Ordering::Relaxed) {
        return false;
    }
    PASSED.fetch_add(1, Ordering::Relaxed);
    true
}

/// How many calls went through the switch since the process started (the probe shows it: with
/// telemetry off it stays 0; after «off» it stops moving).
pub fn passed() -> u64 {
    PASSED.load(Ordering::Relaxed)
}

/// Whether the `bakin-perf` writer thread is alive (it ends once «off» has drained it).
pub fn writer_running() -> bool {
    G.get()
        .and_then(|g| g.writer.lock().ok().map(|w| w.as_ref().is_some_and(|h| !h.is_finished())))
        .unwrap_or(false)
}

/// `BAKIN_TELEMETRY`: `Some(true)` for `1`, `Some(false)` for `0`, else None (the setting decides).
/// Only a test copy (`BAKIN_HOME` set) listens to it: on the user's install no variable turns
/// telemetry on (or off), only Configuración does (QA C1046).
pub fn env_override() -> Option<bool> {
    env_override_for(std::env::var_os("BAKIN_HOME").as_deref(), std::env::var("BAKIN_TELEMETRY").ok().as_deref())
}

/// [`env_override`] for given `BAKIN_HOME` and `BAKIN_TELEMETRY` values.
pub fn env_override_for(home: Option<&std::ffi::OsStr>, value: Option<&str>) -> Option<bool> {
    if home.is_none_or(|h| h.is_empty()) {
        return None;
    }
    match value?.trim() {
        "1" => Some(true),
        "0" => Some(false),
        _ => None,
    }
}

/// What decides at start: the variable when it's set, else the setting (`ui-state.json`).
pub fn wanted(setting_on: bool) -> bool {
    env_override().unwrap_or(setting_on)
}

/// Starts telemetry for this data folder if [`wanted`] (once per process; later calls only change
/// the switch). Nothing runs and nothing is written while it's off.
pub fn init(data_dir: &Path, setting_on: bool) {
    let _ = G.get_or_init(|| Global {
        dir: data_dir.to_path_buf(),
        started: Instant::now(),
        age_at_init_ms: sys::process_age_ms().unwrap_or(0.0),
        tx: Mutex::new(None),
        writer: Mutex::new(None),
        frames: Mutex::default(),
        samples: Mutex::default(),
        counts: Mutex::default(),
        pending: Mutex::default(),
        startup_done: Mutex::default(),
        from_start: wanted(setting_on),
    });
    set_enabled(wanted(setting_on));
}

/// Whether it's measuring now.
#[inline]
pub fn enabled() -> bool {
    ON.load(Ordering::Relaxed)
}

/// The switch (Configuración): on starts the writer if it isn't running; off stops measuring at
/// once (the writer writes what it had and goes).
pub fn set_enabled(on: bool) {
    let Some(g) = G.get() else { return };
    let was = ON.swap(on, Ordering::SeqCst);
    if on && !was {
        let mut tx = g.tx.lock().unwrap_or_else(|e| e.into_inner());
        if tx.is_none() {
            let mut w = g.writer.lock().unwrap_or_else(|e| e.into_inner());
            // an «off» just before: its writer was disconnected and is ending; two writers must
            // never append to the same file
            if let Some(old) = w.take() {
                let _ = old.join();
            }
            let (s, r) = std::sync::mpsc::sync_channel(CHANNEL);
            let path = file(&g.dir);
            if let Ok(h) = std::thread::Builder::new().name("bakin-perf".into()).spawn(move || writer(r, path)) {
                *tx = Some(s);
                *w = Some(h);
            }
        }
        drop(tx);
        if gate() {
            send(Line::new("session", "on", None, vec![("cpus", std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1) as f64)]));
        }
    } else if !on && was {
        send(Line::new("session", "off", None, vec![]));
        // the writer drains what it has and ends (a later «on» starts another)
        if let Some(tx) = g.tx.lock().unwrap_or_else(|e| e.into_inner()).take() {
            drop(tx);
        }
        g.frames.lock().unwrap_or_else(|e| e.into_inner()).clear();
        g.samples.lock().unwrap_or_else(|e| e.into_inner()).clear();
        g.counts.lock().unwrap_or_else(|e| e.into_inner()).clear();
        g.pending.lock().unwrap_or_else(|e| e.into_inner()).clear();
    }
}

fn send(line: Line) {
    let Some(g) = G.get() else { return };
    let tx = g.tx.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(tx) = tx.as_ref() {
        match tx.try_send(Msg::Line(line)) {
            Ok(()) | Err(TrySendError::Full(_)) | Err(TrySendError::Disconnected(_)) => {}
        }
    }
}

/// One record: `kind` and `name` are literals of Bakin's code, `fields` numbers.
pub fn event(kind: &'static str, name: &'static str, ms: Option<f64>, fields: &[(&'static str, f64)]) {
    if gate() {
        send(Line::new(kind, name, ms, fields.to_vec()));
    }
}

/// A startup mark: ms since the process started (once per stage), only when telemetry was on
/// from the start. Turned on later in Configuración, the window's first render after that is
/// not the startup's: it was logged as `first_render` at the process's age (a p95 of 40.26 s in
/// the user's log, 2026-12-09, QA C1035).
pub fn startup(stage: &'static str, fields: &[(&'static str, f64)]) {
    if !gate() {
        return;
    }
    let Some(g) = G.get() else { return };
    if !g.from_start {
        return;
    }
    {
        let mut done = g.startup_done.lock().unwrap_or_else(|e| e.into_inner());
        if done.contains(&stage) {
            return;
        }
        done.push(stage);
    }
    let ms = g.age_at_init_ms + g.started.elapsed().as_secs_f64() * 1000.0;
    send(Line::new("startup", stage, Some(ms), fields.to_vec()));
}

/// A timing that repeats a lot (a thumbnail, a list read): summed into a histogram, written as
/// one `agg` line every [`SUMMARY_EVERY`].
pub fn sample(name: &'static str, ms: f64) {
    if !gate() {
        return;
    }
    if let Some(g) = G.get() {
        g.samples.lock().unwrap_or_else(|e| e.into_inner()).entry(name).or_default().add(ms);
    }
}

/// A counter (buffer underruns…), written as one `count` line every [`SUMMARY_EVERY`].
pub fn count(name: &'static str, n: f64) {
    if n == 0.0 || !gate() {
        return;
    }
    if let Some(g) = G.get() {
        *g.counts.lock().unwrap_or_else(|e| e.into_inner()).entry(name).or_default() += n;
    }
}

/// A frame of `window` took `ms` of work (render to the end of paint), while scrolling or not.
/// Then whatever waited for this window's paint ([`until_paint`]) is written.
pub fn frame(window: &'static str, ms: f64, scrolling: bool) {
    if !gate() {
        return;
    }
    let Some(g) = G.get() else { return };
    {
        let mut f = g.frames.lock().unwrap_or_else(|e| e.into_inner());
        let w = f.entry(window).or_default();
        if scrolling {
            w.scroll.add(ms);
        } else {
            w.still.add(ms);
        }
    }
    let ready: Vec<UntilPaint> = {
        let mut p = g.pending.lock().unwrap_or_else(|e| e.into_inner());
        if p.is_empty() {
            return;
        }
        let (now, later): (Vec<_>, Vec<_>) = p.drain(..).partition(|u| u.window == window);
        *p = later;
        now
    };
    for u in ready {
        send(Line::new(u.kind, u.name, Some(u.since.elapsed().as_secs_f64() * 1000.0), u.fields));
    }
}

/// Measures from `since` until `window`'s next painted frame (a screen's first paint, a search's
/// results on screen).
pub fn until_paint(window: &'static str, kind: &'static str, name: &'static str, since: Instant, fields: &[(&'static str, f64)]) {
    if !gate() {
        return;
    }
    if let Some(g) = G.get() {
        let mut p = g.pending.lock().unwrap_or_else(|e| e.into_inner());
        // one per kind and name: a newer one replaces it (typing fast, switching quickly)
        p.retain(|u| !(u.window == window && u.kind == kind && u.name == name));
        if p.len() < 64 {
            p.push(UntilPaint { window, kind, name, since, fields: fields.to_vec() });
        }
    }
}

/// A timed piece of work: [`Span::end`] writes it (dropped without `end`: written with no fields).
pub struct Span {
    kind: &'static str,
    name: &'static str,
    since: Option<Instant>,
}

impl Span {
    pub fn end(mut self, fields: &[(&'static str, f64)]) -> f64 {
        let Some(t) = self.since.take() else { return 0.0 };
        let ms = t.elapsed().as_secs_f64() * 1000.0;
        event(self.kind, self.name, Some(ms), fields);
        ms
    }
    /// Forget it (it failed, or it was too small to say).
    pub fn cancel(mut self) {
        self.since = None;
    }
}

impl Drop for Span {
    fn drop(&mut self) {
        if let Some(t) = self.since.take() {
            event(self.kind, self.name, Some(t.elapsed().as_secs_f64() * 1000.0), &[]);
        }
    }
}

/// Starts timing a piece of work (`work` for long ones: scans, imports, downloads…).
pub fn span(kind: &'static str, name: &'static str) -> Span {
    Span { kind, name, since: gate().then(Instant::now) }
}

/// A UI action: written (`slow`) only when it took longer than [`SLOW_MS`].
pub struct Action {
    name: &'static str,
    since: Option<Instant>,
}

impl Drop for Action {
    fn drop(&mut self) {
        if let Some(t) = self.since.take() {
            let ms = t.elapsed().as_secs_f64() * 1000.0;
            if ms > SLOW_MS {
                event("slow", self.name, Some(ms), &[]);
            }
        }
    }
}

/// Times a UI action handler until the guard drops.
pub fn action(name: &'static str) -> Action {
    Action { name, since: gate().then(Instant::now) }
}

/// Quitting: the summaries and the memory's peak now, and waits (up to a second) for the writer.
pub fn finish() {
    if !gate() {
        return;
    }
    let Some(g) = G.get() else { return };
    let (tx, rx) = std::sync::mpsc::channel();
    let sent = g.tx.lock().unwrap_or_else(|e| e.into_inner()).as_ref().is_some_and(|s| s.try_send(Msg::Flush(tx)).is_ok());
    if sent {
        let _ = rx.recv_timeout(Duration::from_secs(1));
    }
}

// ------------------------------------------------------------------ the writer thread

fn writer(rx: Receiver<Msg>, path: PathBuf) {
    let mut out = Rotating::new(path, MAX_BYTES, BACKUPS);
    let mut batch: Vec<String> = Vec::new();
    let mut bytes = 0usize;
    let mut last_flush = Instant::now();
    let mut last_summary = Instant::now();
    let mut last_memory: Option<Instant> = None;
    let mut peak = (0u64, 0u64);
    let mut extra: Vec<Line> = Vec::new();
    loop {
        let msg = rx.recv_timeout(Duration::from_secs(1));
        let mut flush_ack = None;
        let mut closing = false;
        match msg {
            Ok(Msg::Line(l)) => {
                let t = l.text();
                bytes += t.len();
                batch.push(t);
            }
            Ok(Msg::Flush(ack)) => flush_ack = Some(ack),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => closing = true,
        }
        let quitting = flush_ack.is_some() || closing;
        if quitting || last_summary.elapsed() >= SUMMARY_EVERY {
            let period = last_summary.elapsed().as_secs_f64();
            last_summary = Instant::now();
            if let Some(g) = G.get() {
                let frames = std::mem::take(&mut *g.frames.lock().unwrap_or_else(|e| e.into_inner()));
                let samples = std::mem::take(&mut *g.samples.lock().unwrap_or_else(|e| e.into_inner()));
                let counts = std::mem::take(&mut *g.counts.lock().unwrap_or_else(|e| e.into_inner()));
                summary_lines(frames, samples, counts, period, &mut extra);
            }
        }
        if (!closing && last_memory.is_none_or(|t| t.elapsed() >= MEMORY_EVERY)) || quitting {
            last_memory = Some(Instant::now());
            if let Some(m) = sys::memory() {
                peak = (peak.0.max(m.private), peak.1.max(m.working_set));
                // `private_mb` is the committed memory (PrivateUsage), more than the Task Manager
                // shows; `tm_mb` is the Task Manager's number (private working set of Bakin and the
                // processes it started), what the budgets count (QA C1031)
                #[allow(unused_mut)]
                let mut fields = vec![("private_mb", mb(m.private)), ("ws_mb", mb(m.working_set)), ("peak_ws_mb", mb(m.peak_working_set))];
                #[cfg(feature = "measure")]
                if !quitting {
                    fields.push(("tm_mb", (crate::measure::sample_once().mb * 10.0).round() / 10.0));
                }
                extra.push(Line::new("memory", "process", None, fields));
            }
        }
        if quitting {
            extra.push(Line::new("memory", "peak", None, vec![("private_mb", mb(peak.0)), ("ws_mb", mb(peak.1))]));
        }
        for l in extra.drain(..) {
            let t = l.text();
            bytes += t.len();
            batch.push(t);
        }
        if !batch.is_empty() && (quitting || bytes >= BATCH_BYTES || last_flush.elapsed() >= FLUSH_EVERY) {
            out.write_lines(&batch);
            batch.clear();
            bytes = 0;
            last_flush = Instant::now();
        }
        if let Some(ack) = flush_ack {
            let _ = ack.send(());
        }
        if closing {
            return;
        }
    }
}

fn mb(bytes: u64) -> f64 {
    (bytes as f64 / 1_048_576.0 * 10.0).round() / 10.0
}

// ------------------------------------------------------------------ the process

pub struct Memory {
    pub private: u64,
    pub working_set: u64,
    pub peak_working_set: u64,
}

#[cfg(all(windows, any(feature = "measure", feature = "thumbs")))]
mod sys {
    use windows::Win32::Foundation::FILETIME;
    use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX};
    use windows::Win32::System::SystemInformation::GetSystemTimeAsFileTime;
    use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};

    fn ft(t: FILETIME) -> u64 {
        ((t.dwHighDateTime as u64) << 32) | t.dwLowDateTime as u64
    }

    pub fn process_age_ms() -> Option<f64> {
        let (mut c, mut e, mut k, mut u) = (FILETIME::default(), FILETIME::default(), FILETIME::default(), FILETIME::default());
        // SAFETY: the pseudo-handle of this process and four correctly typed out-parameters.
        unsafe { GetProcessTimes(GetCurrentProcess(), &mut c, &mut e, &mut k, &mut u).ok()? };
        // SAFETY: no arguments; returns the time by value.
        let now = ft(unsafe { GetSystemTimeAsFileTime() });
        Some(now.saturating_sub(ft(c)) as f64 / 10_000.0)
    }

    pub fn memory() -> Option<super::Memory> {
        let mut c = PROCESS_MEMORY_COUNTERS_EX { cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32, ..Default::default() };
        // SAFETY: a correctly sized counters struct for this process's pseudo-handle.
        unsafe { GetProcessMemoryInfo(GetCurrentProcess(), &mut c as *mut PROCESS_MEMORY_COUNTERS_EX as *mut PROCESS_MEMORY_COUNTERS, c.cb).ok()? };
        Some(super::Memory { private: c.PrivateUsage as u64, working_set: c.WorkingSetSize as u64, peak_working_set: c.PeakWorkingSetSize as u64 })
    }
}

#[cfg(not(all(windows, any(feature = "measure", feature = "thumbs"))))]
mod sys {
    pub fn process_age_ms() -> Option<f64> {
        None
    }
    pub fn memory() -> Option<super::Memory> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// QA C900: no record carries a path, a title, an artist, a search or a URL, whatever a caller
    /// passes as a name or a field (fuzzed with library-like sample data and random text).
    #[test]
    fn no_record_contains_paths_or_titles() {
        let samples = [
            r"C:\Users\user\Music\Queen - Bohemian Rhapsody.mp3",
            "C:/Users/user/Pictures/wallhaven-abc123.jpg",
            "/home/user/Música/Daft Punk/One More Time.flac",
            r"\\server\share\canción.opus",
            "Bohemian Rhapsody",
            "Daft Punk",
            "Soda Stereo – De Música Ligera",
            "café tacvba",
            "https://www.youtube.com/watch?v=dQw4w9WgXcQ&list=PL1234",
            "https://wallhaven.cc/w/abc123",
            "youtube.com/watch",
            "search: rock nacional 80s",
            "one more time.mp3",
            "track01.flac",
            "cover.jpg",
            "Cookie: SID=abc123",
            "música",
            "ren@example.com",
            "C:",
            "..\\..\\secret",
            "{\"injected\":1}",
            "a\"b",
            "MiPlaylist",
            "",
        ];
        let mut rng = 0x2545_f491_4f6c_dd1du64;
        let mut random = Vec::new();
        const CHARS: &[u8] = b"abcXYZ019 ./\\:_-?=&\"{}%\xc3\xa9";
        for _ in 0..2000 {
            let n = (rng % 24) as usize;
            let mut s = Vec::new();
            for _ in 0..n {
                rng ^= rng << 13;
                rng ^= rng >> 7;
                rng ^= rng << 17;
                s.push(CHARS[(rng % CHARS.len() as u64) as usize]);
            }
            random.push(String::from_utf8_lossy(&s).into_owned());
        }
        for s in samples.iter().map(|s| s.to_string()).chain(random) {
            let line = record_line(1, 2.0, &s, &s, Some(3.5), &[(&s, 4.0), ("rows", 5.0)]);
            let v: serde_json::Value = serde_json::from_str(&line).unwrap_or_else(|e| panic!("{line}: {e}"));
            let o = v.as_object().unwrap();
            for (k, val) in o {
                assert_eq!(safe_name(k), k.as_str(), "key {k:?} in {line}");
                match k.as_str() {
                    "k" | "n" => assert_eq!(safe_name(val.as_str().unwrap()), val.as_str().unwrap(), "{line}"),
                    _ => assert!(val.is_number(), "{k} is not a number in {line}"),
                }
            }
            assert_eq!(line.matches(':').count(), o.len(), "a ':' outside the keys in {line}");
            for bad in ["\\", "/", " ", "http", ".mp3", ".flac", ".jpg", ".opus", "@", "?", "="] {
                assert!(!line.contains(bad), "{bad:?} in {line} (from {s:?})");
            }
            if s.chars().any(|c| !c.is_ascii_lowercase()) && s.chars().filter(|c| c.is_alphanumeric()).count() >= 2 {
                assert!(!line.contains(&format!("\"{s}\"")), "{s:?} written in {line}");
            }
        }
        // what Bakin's own names look like goes through untouched
        assert_eq!(safe_name("music.songs"), "music.songs");
        assert_eq!(safe_name("settings.general"), "settings.general");
        assert_eq!(safe_name("p95"), "p95");
        assert_eq!(safe_name("song.mp3"), "other");
        assert_eq!(safe_name("Music"), "other");
        assert_eq!(safe_name("a..b"), "other");
    }

    #[test]
    fn numbers_are_rounded_and_never_nan() {
        let l = record_line(5, 1.23456, "screen", "music.songs", Some(12.3456), &[("rows", 5200.0), ("bad", f64::NAN), ("ms", 9.0)]);
        assert_eq!(l, r#"{"t":5,"up":1.23,"k":"screen","n":"music.songs","ms":12.35,"rows":5200,"bad":null}"#);
    }

    #[test]
    fn percentiles_and_dropped_frames() {
        let mut h = Hist::default();
        assert_eq!(h.percentile(50.0), None);
        for i in 1..=100 {
            h.add(i as f64 * 0.5); // 0.5 … 50 ms
        }
        assert_eq!(h.count(), 100);
        let near = |a: Option<f64>, b: f64| (a.unwrap() - b).abs() <= 0.11;
        assert!(near(h.percentile(50.0), 25.0) && near(h.percentile(99.0), 49.5), "{:?} {:?}", h.percentile(50.0), h.percentile(99.0));
        assert_eq!(h.over, 67); // over 16.67 ms
        h.add(5000.0);
        assert_eq!(h.percentile(100.0), Some(5000.0));
        let mut out = Vec::new();
        let mut frames = HashMap::new();
        frames.insert("main", Frames { still: h, scroll: Hist::default() });
        let mut samples = HashMap::new();
        let mut t = Hist::default();
        t.add(3.0);
        samples.insert("thumb.render", t);
        summary_lines(frames, samples, HashMap::from([("player.underrun", 2.0)]), 10.0, &mut out);
        let text: Vec<String> = out.iter().map(Line::text).collect();
        assert!(text.iter().any(|l| l.contains(r#""k":"frames","n":"main""#) && l.contains(r#""frames":101"#) && l.contains(r#""dropped":68"#) && l.contains(r#""scrolling":0"#)), "{text:?}");
        assert!(text.iter().any(|l| l.contains(r#""k":"agg","n":"thumb.render""#)), "{text:?}");
        assert!(text.iter().any(|l| l.contains(r#""k":"count","n":"player.underrun""#) && l.contains(r#""count":2"#)), "{text:?}");
    }

    #[test]
    fn it_rotates_at_the_size_and_keeps_three_old_copies() {
        // QA C905
        let t = tempfile::tempdir().unwrap();
        let path = file(t.path());
        let mut r = Rotating::new(path.clone(), 2_000, BACKUPS);
        for i in 0..200 {
            r.write_lines(&[record_line(i, 0.0, "screen", "music.songs", Some(i as f64), &[("rows", 1.0)])]);
        }
        let names: Vec<String> = std::fs::read_dir(t.path().join("logs")).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        assert!(names.contains(&FILE.to_string()) && names.contains(&format!("{FILE}.3")), "{names:?}");
        assert!(!names.iter().any(|n| n.ends_with(".4")), "{names:?}");
        for e in std::fs::read_dir(t.path().join("logs")).unwrap() {
            assert!(e.unwrap().metadata().unwrap().len() <= 2_000);
        }
        // every line whole
        for l in std::fs::read_to_string(&path).unwrap().lines() {
            serde_json::from_str::<serde_json::Value>(l).unwrap();
        }
    }

    /// QA C903, C904: off (the default) nothing runs and nothing is written; on, the records land
    /// in `logs/perf.jsonl`; off again, nothing more is added. (One test: the switch is global.)
    #[test]
    fn off_writes_nothing_on_writes_lines_off_again_stops() {
        // before init, every call is a no-op
        frame("main", 3.0, false);
        event("screen", "music.songs", Some(1.0), &[]);
        assert!(!enabled());
        let t = tempfile::tempdir().unwrap();
        let path = file(t.path());
        // a fresh profile: the setting is off (unless the variable forces it for this run)
        init(t.path(), false);
        if env_override().is_none() {
            assert!(!enabled());
            event("screen", "music.songs", Some(1.0), &[]);
            frame("main", 3.0, false);
            sample("thumb.render", 2.0);
            let _ = span("work", "library.scan").end(&[]);
            drop(action("key"));
            finish();
            assert!(!path.exists(), "written while off");
        }
        set_enabled(true);
        assert!(enabled());
        event("screen", "music.songs", Some(12.0), &[("rows", 5200.0)]);
        until_paint("main", "screen", "photos.all", Instant::now(), &[]);
        frame("main", 4.0, false);
        frame("main", 30.0, true);
        sample("thumb.render", 2.0);
        count("player.underrun", 1.0);
        startup("first_frame", &[]);
        startup("first_frame", &[]); // once
        finish();
        let text = std::fs::read_to_string(&path).unwrap();
        for want in [r#""k":"session","n":"on""#, r#""k":"screen","n":"music.songs""#, r#""n":"photos.all""#, r#""k":"frames","n":"main""#, r#""dropped":1"#, r#""scrolling":1"#, r#""k":"agg","n":"thumb.render""#, r#""k":"count","n":"player.underrun""#, r#""k":"memory","n":"peak""#] {
            assert!(text.contains(want), "{want} missing in:
{text}");
        }
        // QA C1035: turned on mid-session, no startup marks (they'd be the process's age, not
        // the startup's); on from the start (the variable), once
        let want = usize::from(env_override() == Some(true));
        assert_eq!(text.matches(r#""n":"first_frame""#).count(), want, "{text}");
        for l in text.lines() {
            serde_json::from_str::<serde_json::Value>(l).unwrap();
        }
        // QA C1044: turned off mid-session, the writer thread ends, nothing passes the switch any
        // more and the file doesn't change, whatever is called afterwards
        assert!(writer_running(), "no writer while on");
        set_enabled(false);
        let mut gone = false;
        for _ in 0..100 {
            if !writer_running() {
                gone = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(gone, "the bakin-perf thread still runs after «off»");
        let len = std::fs::metadata(&path).unwrap().len();
        let mtime = std::fs::metadata(&path).unwrap().modified().unwrap();
        let passed_at_off = passed();
        for _ in 0..50 {
            event("screen", "music.songs", Some(1.0), &[]);
            frame("main", 3.0, false);
            sample("thumb.render", 2.0);
            count("player.underrun", 1.0);
            until_paint("main", "screen", "photos.all", Instant::now(), &[]);
            startup("first_frame", &[]);
            let _ = span("work", "library.scan").end(&[("rows", 1.0)]);
            drop(action("key"));
        }
        finish();
        std::thread::sleep(Duration::from_millis(1200));
        assert_eq!(passed(), passed_at_off, "calls went through the switch after «off»");
        assert!(!writer_running());
        assert_eq!(std::fs::metadata(&path).unwrap().len(), len, "written after it was turned off");
        assert_eq!(std::fs::metadata(&path).unwrap().modified().unwrap(), mtime, "touched after it was turned off");
        // on and off again quickly: one writer at a time, and it goes again
        set_enabled(true);
        assert!(writer_running());
        set_enabled(false);
        set_enabled(true);
        set_enabled(false);
        for _ in 0..100 {
            if !writer_running() {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(!writer_running(), "a writer outlived «off» after a quick on/off");
        for l in std::fs::read_to_string(&path).unwrap().lines() {
            serde_json::from_str::<serde_json::Value>(l).unwrap_or_else(|e| panic!("a broken line (two writers?) {l}: {e}"));
        }
    }

    /// QA C1046: `BAKIN_TELEMETRY` is only heard in a test copy (`BAKIN_HOME` set and not empty);
    /// on the user's install no variable turns telemetry on or off.
    #[test]
    fn the_variable_counts_only_in_a_test_copy() {
        use std::ffi::OsStr;
        let home = Some(OsStr::new(r"C:\Temp\copia"));
        assert_eq!(env_override_for(home, Some("1")), Some(true));
        assert_eq!(env_override_for(home, Some(" 0 ")), Some(false));
        assert_eq!(env_override_for(home, Some("yes")), None);
        assert_eq!(env_override_for(home, None), None);
        for v in ["1", "0", "true"] {
            assert_eq!(env_override_for(None, Some(v)), None, "BAKIN_TELEMETRY={v} heard without BAKIN_HOME");
            assert_eq!(env_override_for(Some(OsStr::new("")), Some(v)), None, "an empty BAKIN_HOME is no test copy");
        }
        // and what decides at start follows: without a copy, only the setting
        if std::env::var_os("BAKIN_HOME").is_none_or(|h| h.is_empty()) {
            assert_eq!(env_override(), None);
            assert!(!wanted(false) && wanted(true));
        }
    }

    /// The source of this module without its tests (the fuzz samples above carry URLs on purpose).
    fn source_without_tests(src: &str) -> &str {
        src.split("#[cfg(test)]\nmod tests").next().unwrap_or(src)
    }

    /// QA C1045: every way to measure or write goes through the switch. Each function of this file
    /// that sends a record, adds to what's gathered in memory or starts timing must ask [`gate`]
    /// first; only the switch itself, the writer thread and the plumbing they share are exempt. So
    /// anything measured later (like `tm_mb`) is covered by the same check without a new test.
    #[test]
    fn every_record_goes_through_the_switch() {
        let src = include_str!("perf.rs").replace("\r\n", "\n");
        let body = source_without_tests(&src);
        // the plumbing (each only reachable from a gated function, or the switch itself)
        let exempt = ["gate", "send", "set_enabled", "init", "writer", "new", "text", "summary_lines", "passed", "writer_running", "end", "drop", "cancel"];
        let marks = ["send(", ".frames.lock", ".samples.lock", ".counts.lock", ".pending.lock", ".startup_done.lock", "Instant::now", "Msg::Flush"];
        let mut checked = 0;
        let mut bad = Vec::new();
        let starts: Vec<usize> = body.match_indices("fn ").map(|(i, _)| i).filter(|&i| i == 0 || matches!(body.as_bytes()[i - 1], b' ' | b'\n')).collect();
        for (n, &at) in starts.iter().enumerate() {
            let end = starts.get(n + 1).copied().unwrap_or(body.len());
            let f = &body[at..end];
            let name: String = f[3..].chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
            let first_mark = marks.iter().filter_map(|m| f.find(m)).min();
            let Some(first_mark) = first_mark else { continue };
            if exempt.contains(&name.as_str()) {
                continue;
            }
            checked += 1;
            match f.find("gate()") {
                Some(g) if g < first_mark => {}
                _ => bad.push(name),
            }
        }
        assert!(bad.is_empty(), "these measure or write without asking gate() first: {bad:?}");
        assert!(checked >= 8, "the scan found only {checked} record paths: is it still reading this file?");
        // `enabled()` is the read-only answer for callers; nothing here records on it alone
        assert_eq!(body.matches("ON.load").count(), 2, "the switch is read only in gate() and enabled()");
        // and outside this file nobody writes the log or reads the switch's atomics
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        let mut outside = Vec::new();
        for crate_dir in ["app", "gui", "core", "media"] {
            visit(&root.join(crate_dir).join("src"), &mut |p, text| {
                if p == root.join("core").join("src").join("perf.rs") {
                    return;
                }
                let code: String = text.lines().filter(|l| !l.trim_start().starts_with("//")).collect::<Vec<_>>().join("\n");
                for bad in ["perf.jsonl", "perf::Rotating", "perf::record_line", "perf::FILE"] {
                    if code.contains(bad) {
                        outside.push(format!("{}: {bad}", p.display()));
                    }
                }
            });
        }
        assert!(outside.is_empty(), "the telemetry log is written only by perf.rs: {outside:?}");
    }

    fn visit(dir: &Path, f: &mut dyn FnMut(&Path, &str)) {
        let Ok(rd) = std::fs::read_dir(dir) else { return };
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                visit(&p, f);
            } else if p.extension().is_some_and(|x| x == "rs" || x == "go") {
                if let Ok(t) = std::fs::read_to_string(&p) {
                    f(&p, &t);
                }
            }
        }
    }

    /// QA C1047: no network code in the telemetry, in what feeds it from the window, nor in the
    /// tool that reads it (`tools/perfreport`): it never uploads anything.
    #[test]
    fn telemetry_has_no_network_code() {
        let src = include_str!("perf.rs").replace("\r\n", "\n");
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        let mut files: Vec<(String, String)> = vec![("core/src/perf.rs".into(), source_without_tests(&src).to_string())];
        let gui = root.join("gui").join("src").join("main_window").join("perf.rs");
        files.push(("gui/src/main_window/perf.rs".into(), std::fs::read_to_string(&gui).expect("the window's telemetry")));
        let tool = root.parent().unwrap().join("tools").join("perfreport");
        let mut go = 0;
        visit(&tool, &mut |p, t| {
            if !p.to_string_lossy().ends_with("_test.go") {
                go += 1;
                files.push((p.display().to_string(), t.to_string()));
            }
        });
        assert!(go >= 1, "tools/perfreport not found at {}", tool.display());
        let forbidden = [
            "std::net", "TcpStream", "UdpSocket", "TcpListener", "reqwest", "ureq", "hyper", "WinHttp", "crate::net", "bakin_core::net", "axum", "tokio",
            "http://", "https://", "\"net/http\"", "\"net\"", "net.Dial", "socket",
        ];
        let mut bad = Vec::new();
        for (name, text) in &files {
            for f in forbidden {
                if text.contains(f) {
                    bad.push(format!("{name}: {f}"));
                }
            }
        }
        assert!(bad.is_empty(), "network code in the telemetry: {bad:?}");
    }
}
