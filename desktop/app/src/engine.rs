//! The Python engine as the native binary's sidecar (PLAN-1.0 α6, RYP §9, B4): what's still
//! Python — the YouTube Music catalogue (`catalog_search`/`catalog_page`/`catalog_download`),
//! Spotify's names (`spotify_resolve`/`spotify_cancel`/`spotify_download`, `read_text_file` for a
//! CSV), the jobs a Wallhaven follow or link prepares (`wallhaven_download`, `start` for a
//! wallhaven.cc link; they run here) and saving or forgetting the Wallhaven key
//! (`wallhaven_account_set`/`_clear`). The 1.0 installer ships it in `engine\` (β B3). The tools' installer and the
//! thumbnails' cache are Rust now (akin_core::tools, akin_core::net).
//! Started by the first call that needs it, never at start, never for a download (those run in
//! Rust); it goes after a minute without calls, even with the window open (Q3). In a kill-on-close
//! Job: if Bakin ends, so does it.
//!
//! JSON lines both ways, as the 0.x Tauri shell spoke to it: requests with an id get one answer;
//! `{"event": …}` lines go to the listener. Request bodies are never logged.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{json, Value};

/// It goes after this long without calls.
pub const IDLE: Duration = Duration::from_secs(60);

/// [`IDLE`], or a test copy's own wait (`BAKIN_ENGINE_IDLE_MS` with `BAKIN_HOME`: the smoke's C43
/// sees the engine go and come back in seconds, not minutes).
fn idle_after() -> Duration {
    idle_from(std::env::var_os("BAKIN_HOME").is_some(), std::env::var("BAKIN_ENGINE_IDLE_MS").ok().as_deref())
}

fn idle_from(test_copy: bool, ms: Option<&str>) -> Duration {
    match (test_copy, ms.and_then(|v| v.trim().parse::<u64>().ok())) {
        (true, Some(ms)) if ms > 0 => Duration::from_millis(ms),
        _ => IDLE,
    }
}

type Pending = Arc<Mutex<HashMap<u64, Sender<Value>>>>;
type Listener = Arc<dyn Fn(Value) + Send + Sync>;

struct Running {
    stdin: ChildStdin,
    child: Child,
}

pub struct Engine {
    inner: Mutex<Option<Running>>,
    pending: Pending,
    next_id: AtomicU64,
    last_call: Mutex<Instant>,
    in_flight: AtomicUsize,
    job: Option<bakin_core::job::Job>,
    listener: Listener,
}

const PYTHON_ARGS: [&str; 4] = ["-X", "utf8", "-m", "bakin.catalog_engine"];

/// The frozen catalogue next to the exe (`build-catalog.ps1`'s folder, as the installer lays it out);
/// last, the old whole engine (`bakin-engine.exe`), which answers the catalogue's calls the same.
const FROZEN: [&str; 6] = ["engine/bakin-catalog/bakin-catalog.exe", "engine/bakin-catalog.exe", "resources/engine/bakin-catalog/bakin-catalog.exe", "resources/engine/bakin-catalog.exe", "engine/bakin-engine.exe", "resources/engine/bakin-engine.exe"];

/// BAKIN_PYTHON, then the frozen catalogue next to the exe, then the project's .venv found walking
/// up (development).
fn find() -> Option<(PathBuf, Vec<&'static str>, PathBuf)> {
    if let Ok(p) = std::env::var("BAKIN_PYTHON") {
        let program = PathBuf::from(p);
        let cwd = program.parent()?.to_path_buf();
        return Some((program, PYTHON_ARGS.to_vec(), cwd));
    }
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?;
    for frozen in FROZEN.map(|f| dir.join(f)) {
        if frozen.is_file() {
            return Some((frozen.clone(), vec![], frozen.parent()?.to_path_buf()));
        }
    }
    let mut d: Option<&Path> = Some(dir);
    while let Some(x) = d {
        let py = x.join(".venv").join("Scripts").join("python.exe");
        if py.is_file() && x.join("bakin").join("catalog_engine.py").is_file() {
            return Some((py, PYTHON_ARGS.to_vec(), x.to_path_buf()));
        }
        d = x.parent();
    }
    None
}

impl Engine {
    pub fn new(listener: impl Fn(Value) + Send + Sync + 'static) -> Arc<Engine> {
        let e = Arc::new(Engine {
            inner: Mutex::new(None),
            pending: Arc::new(Mutex::new(HashMap::new())),
            next_id: AtomicU64::new(1),
            last_call: Mutex::new(Instant::now()),
            in_flight: AtomicUsize::new(0),
            job: bakin_core::job::Job::new(),
            listener: Arc::new(listener),
        });
        // a minute without calls: it goes (Q3), even with the window open
        let weak = Arc::downgrade(&e);
        let idle = idle_after();
        let every = Duration::from_secs(10).min(idle / 3).max(Duration::from_millis(200));
        std::thread::Builder::new()
            .name("bakin-engine-idle".into())
            .spawn(move || loop {
                std::thread::sleep(every);
                let Some(e) = weak.upgrade() else { return };
                if e.running() && e.in_flight.load(Ordering::SeqCst) == 0 && e.last_call.lock().unwrap().elapsed() > idle {
                    e.shutdown();
                }
            })
            .ok();
        e
    }

    pub fn running(&self) -> bool {
        self.inner.lock().unwrap().as_mut().is_some_and(|r| matches!(r.child.try_wait(), Ok(None)))
    }

    fn ensure(&self) -> Result<(), String> {
        let mut inner = self.inner.lock().unwrap();
        if inner.as_mut().is_some_and(|r| matches!(r.child.try_wait(), Ok(None))) {
            return Ok(());
        }
        let (program, args, cwd) = find().ok_or("El motor no está disponible.")?;
        let started = bakin_core::perf::span("work", "catalog.spawn");
        let mut cmd = Command::new(program);
        cmd.args(args).current_dir(cwd).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        // the catalogue reads no settings nor the queue (what it needs comes with each call); the
        // frozen old engine, its fallback, must still leave these to this binary:
        // the queue is this binary's (one writer of queue.json and follows.json, R41)
        cmd.env("BAKIN_QUEUE", "rust");
        // and so are the library's meta files (the index here is their one writer: R41)
        cmd.env("BAKIN_LIB", "rust");
        cmd.env("BAKIN_GAME_MODE", if bakin_core::job::game_mode() { "1" } else { "0" });
        let mut child = match &self.job {
            Some(j) => j.spawn(&mut cmd),
            None => cmd.spawn(),
        }
        .map_err(|e| format!("No se pudo iniciar el motor: {e}"))?;
        let stdout = child.stdout.take().expect("piped");
        let stderr = child.stderr.take().expect("piped");
        let stdin = child.stdin.take().expect("piped");
        let (pend, listener) = (self.pending.clone(), self.listener.clone());
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                let Ok(msg) = serde_json::from_str::<Value>(&line) else { continue };
                if let Some(id) = msg.get("id").and_then(Value::as_u64) {
                    if let Some(tx) = pend.lock().unwrap().remove(&id) {
                        let _ = tx.send(msg);
                    }
                } else if let Some(ev) = msg.get("event") {
                    listener(ev.clone());
                }
            }
            for (_, tx) in pend.lock().unwrap().drain() {
                let _ = tx.send(json!({"error": "El motor se detuvo."}));
            }
        });
        std::thread::spawn(move || for _ in BufReader::new(stderr).lines().map_while(Result::ok) {});
        *inner = Some(Running { stdin, child });
        started.end(&[]);
        Ok(())
    }

    /// One request and its answer (starting the engine if needed).
    pub fn call(&self, method: &str, params: Value, timeout: Duration) -> Result<Value, String> {
        self.in_flight.fetch_add(1, Ordering::SeqCst);
        let t = Instant::now();
        let r = self.request(method, params, timeout);
        if bakin_core::perf::enabled() {
            // by method (a fixed list: never the request's text)
            let name = match method {
                "catalog_search" => "catalog.search",
                "catalog_page" => "catalog.page",
                "catalog_download" | "catalog_links" => "catalog.links",
                "spotify_resolve" => "catalog.spotify_resolve",
                "spotify_download" => "catalog.spotify_download",
                "wallhaven_download" => "catalog.wallhaven",
                _ => "catalog.other",
            };
            bakin_core::perf::event("request", name, Some(t.elapsed().as_secs_f64() * 1000.0), &[("ok", r.is_ok() as u8 as f64)]);
        }
        self.in_flight.fetch_sub(1, Ordering::SeqCst);
        *self.last_call.lock().unwrap() = Instant::now();
        r
    }

    fn request(&self, method: &str, params: Value, timeout: Duration) -> Result<Value, String> {
        self.ensure()?;
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = channel();
        self.pending.lock().unwrap().insert(id, tx);
        let line = json!({"id": id, "method": method, "params": params}).to_string();
        {
            let mut g = self.inner.lock().unwrap();
            let r = g.as_mut().ok_or("El motor no está disponible.")?;
            if r.stdin.write_all(line.as_bytes()).and_then(|_| r.stdin.write_all(b"\n")).and_then(|_| r.stdin.flush()).is_err() {
                self.pending.lock().unwrap().remove(&id);
                return Err("El motor no responde.".into());
            }
        }
        let msg = rx.recv_timeout(timeout).map_err(|_| {
            self.pending.lock().unwrap().remove(&id);
            "El motor tardó demasiado en responder.".to_string()
        })?;
        match msg.get("error") {
            Some(e) => Err(e.as_str().unwrap_or("error").to_string()),
            None => Ok(msg.get("result").cloned().unwrap_or(Value::Null)),
        }
    }

    /// Close stdin: the engine saves and exits by itself; killed if it doesn't in 3 s.
    pub fn shutdown(&self) {
        if let Some(mut r) = self.inner.lock().unwrap().take() {
            drop(r.stdin);
            for _ in 0..30 {
                if let Ok(Some(_)) = r.child.try_wait() {
                    return;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
            let _ = r.child.kill();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_test_copy_shortens_the_engines_minute() {
        // QA C43: the engine goes after a minute without calls; the smoke's copy waits less
        assert_eq!(idle_from(false, None), IDLE);
        assert_eq!(idle_from(false, Some("2500")), IDLE);
        assert_eq!(idle_from(true, Some("2500")), Duration::from_millis(2500));
        assert_eq!(idle_from(true, Some("0")), IDLE);
        assert_eq!(idle_from(true, Some("pronto")), IDLE);
        assert_eq!(IDLE, Duration::from_secs(60));
    }
}
