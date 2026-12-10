//! The shell's log (PLAN-1.0 P3): `tracing` events and what GPUI and the other crates say through
//! `log`, in `<data>/logs/shell.log`, rotated like the engine's (`bakin/redact.py`: 2 MB, three old
//! copies, so it never grows past ~8 MB). A test copy logs into its own `BAKIN_HOME`.
//!
//! **Every line goes through the redactor before it reaches the disk**: `bakin_core::redact` (the
//! port of `redact.py`: cookie and session names, header lines, cookies.txt lines, tokens in URLs,
//! the exact secrets registered at run time like the LAN code), plus two rules only the log needs:
//! a user and password inside a URL, and the home server's Subsonic credentials (`t`, `s`, `p` in
//! a query). Panics are logged the same way, then the previous hook runs.
//!
//! No `tracing-subscriber`: a small subscriber of our own (events only, spans ignored) is enough
//! and adds nothing to the build. `BAKIN_LOG=debug` turns on the debug lines.

use std::fmt::Write as _;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, RwLock};

use regex::Regex;

pub const MAX_BYTES: u64 = 2 * 1024 * 1024;
pub const BACKUPS: usize = 3;

/// The shell's log file in a data folder.
pub fn file(data_dir: &Path) -> PathBuf {
    data_dir.join("logs").join("shell.log")
}

/// What only the log scrubs on top of `bakin_core::redact` (which also takes a URL's
/// `user:password@` since B5): the home server's Subsonic credentials in a request line (u stays:
/// it isn't secret). Not in the shared redactor: `?t=` is also YouTube's time in a link.
fn extra() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"([?&](?:t|s|p)=)[^&\s#]+").unwrap())
}

/// One line as it may be written: no secret survives.
pub fn scrub(line: &str) -> String {
    let s = bakin_core::redact::redact(line);
    extra().replace_all(&s, "${1}[REDACTED]").into_owned()
}

/// A file that rotates by size: `shell.log` → `shell.log.1` → … → `shell.log.{backups}`.
pub struct Sink {
    path: PathBuf,
    max: u64,
    backups: usize,
    file: Mutex<Option<std::fs::File>>,
    size: AtomicU64,
}

impl Sink {
    pub fn new(path: PathBuf, max: u64, backups: usize) -> Sink {
        let size = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
        Sink { path, max, backups, file: Mutex::new(None), size: AtomicU64::new(size) }
    }

    fn rotated(&self, n: usize) -> PathBuf {
        let mut p = self.path.clone().into_os_string();
        p.push(format!(".{n}"));
        PathBuf::from(p)
    }

    fn rotate(&self, slot: &mut Option<std::fs::File>) {
        *slot = None; // closed before it's renamed
        let _ = std::fs::remove_file(self.rotated(self.backups));
        for n in (1..self.backups).rev() {
            let _ = std::fs::rename(self.rotated(n), self.rotated(n + 1));
        }
        let _ = std::fs::rename(&self.path, self.rotated(1));
        self.size.store(0, Ordering::Relaxed);
    }

    /// Writes one line (scrubbed here, whatever the caller did). Never fails loudly: a log that
    /// can't be written is not a reason for Bakin to stop.
    pub fn line(&self, text: &str) {
        let mut line = scrub(text);
        line.push_str("\r\n");
        let Ok(mut slot) = self.file.lock() else { return };
        if self.size.load(Ordering::Relaxed) + line.len() as u64 > self.max && self.size.load(Ordering::Relaxed) > 0 {
            self.rotate(&mut slot);
        }
        if slot.is_none() {
            if let Some(dir) = self.path.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            *slot = std::fs::OpenOptions::new().create(true).append(true).open(&self.path).ok();
            self.size.store(std::fs::metadata(&self.path).map(|m| m.len()).unwrap_or(0), Ordering::Relaxed);
        }
        if let Some(f) = slot.as_mut() {
            if f.write_all(line.as_bytes()).is_ok() {
                self.size.fetch_add(line.len() as u64, Ordering::Relaxed);
            }
        }
    }
}

/// UTC time as `2026-11-12T20:16:22Z` (no clock crate for one line).
pub fn timestamp(unix: u64) -> String {
    let (days, secs) = ((unix / 86_400) as i64, unix % 86_400);
    // Howard Hinnant's civil_from_days
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z", secs / 3600, secs / 60 % 60, secs % 60)
}

fn now() -> String {
    timestamp(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0))
}

// ------------------------------------------------------------------ tracing

struct Fields(String);

impl tracing::field::Visit for Fields {
    fn record_str(&mut self, field: &tracing::field::Field, value: &str) {
        if field.name() == "message" {
            self.0.push_str(value);
        } else {
            let _ = write!(self.0, " {}={value}", field.name());
        }
    }
    fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
        if field.name() == "message" {
            let _ = write!(self.0, "{value:?}");
        } else {
            let _ = write!(self.0, " {}={value:?}", field.name());
        }
    }
}

struct Subscriber {
    sink: Arc<Sink>,
    max: tracing::Level,
    next: AtomicU64,
}

impl tracing::Subscriber for Subscriber {
    fn enabled(&self, m: &tracing::Metadata<'_>) -> bool {
        // more verbose levels compare greater (TRACE > DEBUG > INFO)
        *m.level() <= self.max
    }
    fn max_level_hint(&self) -> Option<tracing::level_filters::LevelFilter> {
        Some(tracing::level_filters::LevelFilter::from_level(self.max))
    }
    fn new_span(&self, _: &tracing::span::Attributes<'_>) -> tracing::span::Id {
        tracing::span::Id::from_u64(self.next.fetch_add(1, Ordering::Relaxed).max(1))
    }
    fn record(&self, _: &tracing::span::Id, _: &tracing::span::Record<'_>) {}
    fn record_follows_from(&self, _: &tracing::span::Id, _: &tracing::span::Id) {}
    fn event(&self, e: &tracing::Event<'_>) {
        let mut f = Fields(String::new());
        e.record(&mut f);
        let m = e.metadata();
        self.sink.line(&format!("{} {} {}: {}", now(), m.level(), m.target(), f.0));
    }
    fn enter(&self, _: &tracing::span::Id) {}
    fn exit(&self, _: &tracing::span::Id) {}
}

// ------------------------------------------------------------------ log (gpui and friends)

static SINK: RwLock<Option<Arc<Sink>>> = RwLock::new(None);

struct Bridge {
    debug: bool,
}

impl log::Log for Bridge {
    fn enabled(&self, m: &log::Metadata) -> bool {
        // our own crates at info (debug when asked); the others only when something went wrong
        let ours = m.target().starts_with("bakin");
        m.level() <= if ours { if self.debug { log::Level::Debug } else { log::Level::Info } } else { log::Level::Warn }
    }
    fn log(&self, r: &log::Record) {
        // the smoke's «sin pánicos ni errores» keeps seeing logged errors (only one `log` logger)
        #[cfg(feature = "probe")]
        bakin_ui::probe::note_log(r);
        if !self.enabled(r.metadata()) {
            return;
        }
        // GPUI redrawing a window it already closed (C510): harmless, not worth an ERROR line
        if r.level() == log::Level::Error
            && bakin_ui::window::is_gpui_redraw_of_a_closed_window(r.file(), &r.args().to_string())
        {
            return;
        }
        if let Some(s) = SINK.read().ok().and_then(|s| s.clone()) {
            s.line(&format!("{} {} {}: {}", now(), r.level(), r.target(), r.args()));
        }
    }
    fn flush(&self) {}
}

/// Starts the shell's log for this data folder. Once per process; later calls do nothing.
pub fn init(data_dir: &Path) {
    static ONCE: OnceLock<()> = OnceLock::new();
    if ONCE.set(()).is_err() {
        return;
    }
    let debug = std::env::var("BAKIN_LOG").is_ok_and(|v| v.eq_ignore_ascii_case("debug"));
    let sink = Arc::new(Sink::new(file(data_dir), MAX_BYTES, BACKUPS));
    if let Ok(mut s) = SINK.write() {
        *s = Some(sink.clone());
    }
    let max = if debug { tracing::Level::DEBUG } else { tracing::Level::INFO };
    let _ = tracing::subscriber::set_global_default(Subscriber { sink: sink.clone(), max, next: AtomicU64::new(1) });
    if log::set_boxed_logger(Box::new(Bridge { debug })).is_ok() {
        log::set_max_level(if cfg!(feature = "probe") { log::LevelFilter::Trace } else if debug { log::LevelFilter::Debug } else { log::LevelFilter::Info });
    }
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let at = info.location().map(|l| format!(" at {}:{}", l.file(), l.line())).unwrap_or_default();
        let what = info.payload().downcast_ref::<&str>().map(|s| s.to_string()).or_else(|| info.payload().downcast_ref::<String>().cloned()).unwrap_or_default();
        let thread = std::thread::current().name().unwrap_or("?").to_string();
        sink.line(&format!("{} ERROR panic [{thread}]{at}: {what}", now()));
        previous(info);
    }));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utc_timestamps() {
        assert_eq!(timestamp(0), "1970-01-01T00:00:00Z");
        assert_eq!(timestamp(1_794_514_582), "2026-11-12T20:16:22Z");
        assert_eq!(timestamp(951_782_400), "2000-02-29T00:00:00Z");
    }

    #[test]
    fn it_rotates_and_never_keeps_more_than_three_old_copies() {
        // QA C496
        let t = tempfile::tempdir().unwrap();
        let sink = Sink::new(file(t.path()), 4_000, BACKUPS);
        for i in 0..400 {
            sink.line(&format!("line {i} {}", "x".repeat(80)));
        }
        let names: Vec<String> = std::fs::read_dir(t.path().join("logs")).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        assert!(names.contains(&"shell.log".into()) && names.contains(&"shell.log.3".into()), "{names:?}");
        assert!(!names.iter().any(|n| n.ends_with(".4")), "{names:?}");
        for e in std::fs::read_dir(t.path().join("logs")).unwrap() {
            assert!(e.unwrap().metadata().unwrap().len() <= 4_000);
        }
        let last = std::fs::read_to_string(file(t.path())).unwrap();
        assert!(last.contains("line 399"));
    }

    #[test]
    fn nothing_secret_reaches_the_file() {
        // QA C497: cookies, headers, tokens in URLs, a URL's password, Subsonic's t/s/p, and a
        // secret registered at run time (the LAN code)
        let t = tempfile::tempdir().unwrap();
        let sink = Sink::new(file(t.path()), MAX_BYTES, BACKUPS);
        bakin_core::redact::register_secret("LANCODE12abc");
        let lines = [
            "cookie jar: SAPISID=abc123def456; __Secure-3PSID=g.a000xyz",
            "Cookie: PREF=f6=40000000; VISITOR=zzz999",
            "Authorization: Bearer abcdefabcdef1234",
            "GET https://example.com/v?token=T0KEN123&sig=S1G456&id=7",
            "proxy https://ren:hunter2pass@proxy.example:8080/",
            "lan GET /rest/stream.view?u=ren&t=0f9e8d7c6b&s=salt42&p=enc:6869&id=3",
            ".youtube.com\tTRUE\t/\tTRUE\t1900000000\tSID\tcookievalue1",
            "pairing code LANCODE12abc shown",
        ];
        for l in lines {
            sink.line(l);
        }
        let text = std::fs::read_to_string(file(t.path())).unwrap();
        for secret in ["abc123def456", "g.a000xyz", "zzz999", "abcdefabcdef1234", "T0KEN123", "S1G456", "hunter2pass", "0f9e8d7c6b", "salt42", "enc:6869", "cookievalue1", "LANCODE12abc"] {
            assert!(!text.contains(secret), "{secret} leaked:\n{text}");
        }
        assert!(text.contains("id=7") && text.contains("u=ren") && text.contains("proxy.example"));
    }
}
