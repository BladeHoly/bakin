//! The native binary's download queue (PLAN-1.0 α6): `bakin_core::queue` + `bakin_core::scheduler`
//! run here (the 0.x Tauri shell ran them too, before β B3), and the jobs run in Rust as well
//! (`bakin_core::downloads`: yt-dlp and ffmpeg in Job objects, below normal in game mode). Only
//! Wallhaven, the catalogue and Spotify still ask the Python sidecar ([`crate::engine`]); the tools'
//! installer, yt-dlp's daily update and the thumbnails' disk cache are Rust (WinHTTP; saved files in
//! a test copy), and Windows' notifications come from here when the user is away.
//!
//! * One writer of `queue.json` and `follows.json` (this process); today's engine never opens
//!   them (the old frozen `bakin-engine.exe`, a fallback, still gets `BAKIN_QUEUE=rust` and
//!   `BAKIN_LIB=rust` from [`crate::engine`] so it leaves them alone too). `media.json` is written by bakin-core's mediadl.
//! * The worker takes the next job (lanes, holds, the hours and the daily limit), runs it, and the
//!   queue does the rest (pushback holds, the link first, the yt-dlp check).
//! * The scheduler, every 15 s: holds that ran out, follows every 5 min, yt-dlp once a day (never
//!   in the first minutes, never mid-game, never mid-download).
//! * The events become Descargas' rows ([`Board`]); the window is told when something changed.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use bakin_core::downloads::{self as dl, Ctx, Hooks, Start};
use bakin_core::job::Cancel;
use bakin_core::mediadl as m;
use bakin_core::queue::{Item, Outcome, Queue};
use bakin_core::scheduler::{self, YtdlpCheck};
use bakin_core::tools::Tools;
use bakin_ui::main_window::dl_data::{pause_of, Board, ConvertFile, Snapshot, Waiting};
use serde_json::{json, Map, Value};

use crate::engine::Engine;

const SHORT: Duration = Duration::from_secs(20);

/// The user isn't looking at Bakin: its window isn't the one in front.
fn away() -> bool {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};
        let mut pid = 0u32;
        GetWindowThreadProcessId(GetForegroundWindow(), Some(&mut pid));
        pid != std::process::id()
    }
    #[cfg(not(windows))]
    true
}

fn now() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0)
}

type Watcher = Box<dyn Fn() + Send + Sync>;

pub struct Runtime {
    data: PathBuf,
    q: Mutex<Queue>,
    wake: Condvar,
    board: Mutex<Board>,
    watchers: Mutex<Vec<Watcher>>,
    cancel: Mutex<Option<Cancel>>,
    ytdlp: Mutex<YtdlpCheck>,
    follows: Mutex<()>,
    /// Folders of the jobs that ended («Abrir carpeta»), by the row's key order.
    dirs: Mutex<Vec<(u64, PathBuf)>>,
    engine: Arc<Engine>,
    started: f64,
    /// The tools' installer runs (one at a time) and how far each tool got.
    tools_busy: AtomicBool,
    tools_progress: Mutex<std::collections::BTreeMap<String, (u64, Option<u64>)>>,
    /// The queue's last (total, paused, reason), for Windows' notifications.
    seen: Mutex<Option<(i64, bool, String)>>,
    me: std::sync::Weak<Runtime>,
    /// The image cache's keys: a remote thumbnail is drawn by key, never by path.
    keys: Mutex<Option<Arc<crate::covers::CoverKeys>>>,
    /// The engine's sp_track / sp_done for the Spotify list being matched (read by the window).
    sp: Mutex<Vec<Value>>,
    /// Something landed: the library reads its folders again.
    pub changed: AtomicBool,
    /// Tags for hand-copied wallpapers being asked (one at a time), and no more before this (a 429).
    wh_tagging: AtomicBool,
    wh_tag_hold: Mutex<f64>,
}

impl Runtime {
    pub fn start(data: &Path) -> Arc<Runtime> {
        bakin_core::vault::sweep(data); // plain cookies a crash left behind
        bakin_core::tools::sweep(data); // an install Bakin closed mid-way
        let q = Queue::load(&data.join("queue.json"));
        let rt = Arc::new_cyclic(|weak: &std::sync::Weak<Runtime>| {
            let w = weak.clone();
            Runtime {
                data: data.to_path_buf(),
                q: Mutex::new(q),
                wake: Condvar::new(),
                board: Mutex::new(Board::default()),
                watchers: Mutex::new(Vec::new()),
                cancel: Mutex::new(None),
                ytdlp: Mutex::new(YtdlpCheck::default()),
                follows: Mutex::new(()),
                dirs: Mutex::new(Vec::new()),
                // the engine's events (Wallhaven's progress, Spotify's songs) are rows too
                engine: Engine::new(move |ev| {
                    if let Some(rt) = w.upgrade() {
                        rt.event(ev);
                    }
                }),
                started: now(),
                tools_busy: AtomicBool::new(false),
                tools_progress: Mutex::new(Default::default()),
                seen: Mutex::new(None),
                me: weak.clone(),
                keys: Mutex::new(None),
                sp: Mutex::new(Vec::new()),
                changed: AtomicBool::new(false),
                wh_tagging: AtomicBool::new(false),
                wh_tag_hold: Mutex::new(0.0),
            }
        });
        let w = rt.clone();
        std::thread::Builder::new().name("bakin-queue".into()).spawn(move || w.worker()).ok();
        let t = rt.clone();
        std::thread::Builder::new().name("bakin-scheduler".into()).spawn(move || t.ticker()).ok();
        rt
    }

    fn lock(&self) -> MutexGuard<'_, Queue> {
        self.q.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn persist(&self, q: &mut Queue) {
        if q.dirty {
            q.dirty = false;
            if let Err(e) = q.save(&self.data.join("queue.json")) {
                eprintln!("bakin: could not save the queue: {e}");
            }
        }
    }

    fn notify(&self) {
        for w in self.watchers.lock().unwrap().iter() {
            w();
        }
    }

    /// The queue changed: saved, the worker woken, the window told.
    fn changed_queue(&self) {
        let st = {
            let mut q = self.lock();
            self.persist(&mut q);
            q.state(0, 0)
        };
        self.wake.notify_all();
        self.notify();
        self.windows_notice(&st);
    }

    /// The queue finished or paused while the user isn't looking at Bakin: a Windows notification
    /// (`notifyIfAway`), if «Avisos de Windows» is on. A test copy writes it to a file instead.
    fn windows_notice(&self, st: &Value) {
        let total = st.get("total").and_then(Value::as_i64).unwrap_or(0);
        let paused = st.get("paused").and_then(Value::as_bool).unwrap_or(false);
        let reason = st.get("reason").and_then(Value::as_str).unwrap_or("").to_string();
        let notice = {
            let mut seen = self.seen.lock().unwrap();
            let n = bakin_core::notify::queue_notice(seen.as_ref(), total, paused, &reason);
            *seen = Some((total, paused, reason));
            n
        };
        if let Some((title, body)) = notice {
            if away() && bakin_core::notify::wanted(&self.data) {
                let _ = bakin_core::notify::show(&self.data, &bakin_core::i18n::tr(title), &bakin_core::i18n::tr(&body));
            }
        }
    }

    // ------------------------------------------------------------------ the tools

    /// Installs the tools named (all, if none) off this thread; `tools_progress` and `tools_done`
    /// are events like the engine's (Herramientas reads them).
    fn tools_install(self: &Arc<Self>, names: Vec<String>) -> Value {
        if self.lock().current.as_ref().is_some_and(|c| c.kind() == "media") {
            return json!({"ok": false, "error": "Espera a que termine la descarga de música/video."});
        }
        if self.tools_busy.swap(true, Ordering::SeqCst) {
            return json!({"ok": false, "error": "Ya se están instalando herramientas."});
        }
        let names: Vec<String> = if names.is_empty() { bakin_core::tools::TOOLS.iter().map(|t| t.0.to_string()).collect() } else { names.into_iter().filter(|n| bakin_core::tools::TOOLS.iter().any(|t| t.0 == n)).collect() };
        let rt = self.clone();
        std::thread::Builder::new()
            .name("bakin-tools".into())
            .spawn(move || {
                let fetch = bakin_core::net::for_copy();
                let (mut done, mut failed) = (Vec::new(), Vec::new());
                for n in &names {
                    rt.tools_progress.lock().unwrap().insert(n.clone(), (0, None));
                    rt.event(json!({"kind": "tools_progress", "name": n, "done": 0, "total": null}));
                    let last = std::sync::atomic::AtomicU64::new(0);
                    let progress = |d: u64, t: Option<u64>| {
                        rt.tools_progress.lock().unwrap().insert(n.clone(), (d, t));
                        // a redraw every MB, not every chunk
                        if d - last.load(Ordering::Relaxed) >= 1 << 20 || Some(d) == t {
                            last.store(d, Ordering::Relaxed);
                            rt.notify();
                        }
                    };
                    match bakin_core::tools::install(&rt.data, n, fetch.as_ref(), &progress, None) {
                        Ok(v) => done.push(format!("{n} {v}")),
                        Err(e) => failed.push(format!("{n}: {e}")),
                    }
                }
                rt.tools_progress.lock().unwrap().clear();
                rt.tools_busy.store(false, Ordering::SeqCst);
                let msg = if failed.is_empty() { format!("Herramientas listas: {}.", done.join(", ")) } else { format!("No se pudo instalar: {}", failed.join("; ")) };
                rt.event(json!({"kind": if failed.is_empty() { "success" } else { "error" }, "message": msg}));
                rt.event(json!({"kind": "tools_done", "ok": failed.is_empty(), "installed": done, "failed": failed, "tools": bakin_core::tools::status(&rt.data)}));
            })
            .ok();
        json!({"ok": true})
    }

    /// Which managed tools have a newer release (`tools_check`).
    fn tools_check(&self) -> Value {
        let fetch = bakin_core::net::for_copy();
        let mut up = Map::new();
        for (n, _, _) in bakin_core::tools::TOOLS {
            let v = bakin_core::tools::update_available(&self.data, n, fetch.as_ref()).ok().flatten();
            if v.is_some() {
                bakin_core::tools::mark_checked(&self.data, n);
            }
            up.insert(n.into(), json!(v));
        }
        json!({"updates": up, "tools": bakin_core::tools::status(&self.data)})
    }

    /// yt-dlp kept current, quietly (`media_maintenance`): once a day and right after YouTube
    /// stops a download; never mid-download or with another install running.
    fn ytdlp_maintenance(&self) {
        if !bakin_core::tools::managed_path(&self.data, "yt-dlp", None).is_file() {
            return;
        }
        let fetch = bakin_core::net::for_copy();
        match bakin_core::tools::update_available(&self.data, "yt-dlp", fetch.as_ref()) {
            Ok(Some(true)) => {
                if self.lock().current.as_ref().is_some_and(|c| c.kind() == "media") || self.tools_busy.swap(true, Ordering::SeqCst) {
                    return;
                }
                let r = bakin_core::tools::install(&self.data, "yt-dlp", fetch.as_ref(), &|_, _| {}, None);
                self.tools_busy.store(false, Ordering::SeqCst);
                if let Ok(v) = r {
                    self.event(json!({"kind": "info", "message": format!("yt-dlp se actualizó a {v}.")}));
                }
                bakin_core::tools::mark_checked(&self.data, "yt-dlp");
            }
            Ok(_) => bakin_core::tools::mark_checked(&self.data, "yt-dlp"),
            Err(_) => {}
        }
    }

    /// The catalogue's / Wallhaven's thumbnails through the disk cache (≤ 4 at a time): url → file.
    fn remote_thumbs(&self, urls: Vec<String>) -> Value {
        let dir = self.data.join("cache").join("remote");
        let fetch = bakin_core::net::for_copy();
        let got = bakin_core::net::thumbs(&dir, &urls.into_iter().take(120).collect::<Vec<_>>(), fetch.as_ref());
        bakin_core::net::prune(&dir, 200 * 1024 * 1024);
        let keys = self.keys.lock().unwrap().clone();
        let mut out = Map::new();
        for (u, p) in got {
            let path = p.display().to_string();
            out.insert(u.clone(), json!(match &keys {
                Some(k) => k.key_for(&u, &path),
                None => path,
            }));
        }
        json!({"thumbs": out})
    }

    /// The window's image cache: remote thumbnails get keys in it.
    pub fn set_covers(&self, keys: Arc<crate::covers::CoverKeys>) {
        *self.keys.lock().unwrap() = Some(keys);
    }

    fn event(&self, ev: Value) {
        // Spotify's songs as they're found: the hub reads them, they're not Descargas' rows
        if ev.get("kind").and_then(Value::as_str).is_some_and(|k| k.starts_with("sp_")) {
            let mut ev = ev;
            crate::catalog::mark(&mut ev, &crate::catalog::have_ids(&self.data));
            self.sp.lock().unwrap().push(ev);
            self.notify();
            return;
        }
        self.board.lock().unwrap().apply(&ev);
        // the row «Listas · hoy» just made keeps its folder («Abrir carpeta»)
        if ev.get("kind").and_then(Value::as_str) == Some("finished") && ev.get("outcome").and_then(Value::as_str) != Some("error") {
            if let Some(d) = ev.get("dir").and_then(Value::as_str) {
                let key = self.board.lock().unwrap().done.first().map(|x| x.key).unwrap_or(0);
                self.dirs.lock().unwrap().push((key, PathBuf::from(d)));
            }
        }
        self.notify();
    }

    fn tools(&self) -> Tools {
        Tools::find(&self.data)
    }

    pub fn shutdown(&self) {
        {
            let mut q = self.lock();
            q.shutdown();
            self.persist(&mut q);
        }
        if let Some(c) = self.cancel.lock().unwrap().as_ref() {
            c.set();
        }
        self.wake.notify_all();
        self.engine.shutdown();
    }

    // ------------------------------------------------------------------ the worker

    fn worker(self: Arc<Self>) {
        loop {
            let item = {
                let mut q = self.lock();
                loop {
                    if q.closing {
                        return;
                    }
                    if let Some(next) = q.peek_next() {
                        let ms = scheduler::MediaSettings::load(&self.data.join("media.json"));
                        if let Some(g) = scheduler::gate(next, &ms, scheduler::local_now(), scheduler::local_ts) {
                            q.pause(&g.reason, Some(g.until), g.scope);
                            self.persist(&mut q);
                            drop(q);
                            self.notify();
                            q = self.lock();
                            continue;
                        }
                        break q.start_next().expect("a runnable job");
                    }
                    q = self.wake.wait_timeout(q, Duration::from_secs(scheduler::TICK_SECS)).unwrap_or_else(|e| e.into_inner()).0;
                }
            };
            self.changed_queue();
            let out = self.run(&item);
            let after = self.lock().finish(&item, &out, now());
            if after.check_ytdlp {
                *self.ytdlp.lock().unwrap() = YtdlpCheck { checked_at: 0.0, force: true };
            }
            if !self.lock().closing {
                self.changed_queue();
            }
        }
    }

    fn run(&self, item: &Item) -> Outcome {
        let cancel = Cancel::new();
        let wh_cancel = cancel.clone();
        *self.cancel.lock().unwrap() = Some(cancel.clone());
        // the telemetry's stages (prepare → download → post-process), from the job's own events
        let stages = std::cell::RefCell::new(Stages::new());
        let emit = |e: Value| {
            if bakin_core::perf::enabled() {
                stages.borrow_mut().saw(&e);
            }
            self.event(e)
        };
        let ctx = Ctx { app_dir: &self.data, tools: self.tools(), emit: &emit, cancel, hooks: self };
        let v = match item.kind() {
            "media" => dl::media_job(&ctx, &item.data),
            "expand" => dl::expand_job(&ctx, &item.data),
            "convert" => {
                let v = dl::convert_job(&ctx, &item.data);
                self.changed.store(true, Ordering::SeqCst);
                v
            }
            // Wallhaven runs here (α7 P1): the disk says what you have, never an archive
            _ => self.wh_run(item, &wh_cancel),

        };
        *self.cancel.lock().unwrap() = None;
        if bakin_core::perf::enabled() {
            let name = match item.kind() {
                "media" => "download.media",
                "expand" => "download.expand",
                "convert" => "download.convert",
                _ => "download.wallhaven",
            };
            let ok = v.get("ok").and_then(Value::as_bool).unwrap_or(false);
            stages.into_inner().done(name, ok);
        }
        // the follow's history (follows.json is this side's)
        if let (Some(h), Some(url)) = (v.get("history").filter(|h| h.is_object()), item.data.get("url").and_then(Value::as_str)) {
            let _g = self.follows.lock().unwrap();
            let f = self.data.join("follows.json");
            let mut all = scheduler::load_follows(&f);
            if scheduler::record_history(&mut all, url, h.clone()) {
                let _ = scheduler::save_follows(&f, &all);
            }
        }
        Outcome::from_value(&v)
    }

    // ------------------------------------------------------------------ the scheduler

    fn ticker(self: Arc<Self>) {
        let mut follows_checked = 0.0;
        let mut was_gaming = false;
        loop {
            std::thread::sleep(Duration::from_secs(scheduler::TICK_SECS));
            let t = now();
            let (lifted, closing, running) = {
                let mut q = self.lock();
                (q.lift_over(t), q.closing, q.current.is_some())
            };
            if closing {
                return;
            }
            if lifted {
                self.event(json!({"kind": "info", "message": "Se reanuda la cola sola, como estaba programado."}));
                self.changed_queue();
            }
            let gaming = bakin_core::job::game_mode();
            if was_gaming && !gaming {
                follows_checked = 0.0; // what came due mid-game, now
            }
            was_gaming = gaming;
            if gaming {
                continue;
            }
            let ms = scheduler::MediaSettings::load(&self.data.join("media.json"));
            let due = self.ytdlp.lock().unwrap().due(t, self.started, running, gaming, scheduler::tools_checked(&self.data, "yt-dlp")) && ms.auto_update;
            if due && !dl::fake_engine() {
                *self.ytdlp.lock().unwrap() = YtdlpCheck { checked_at: t, force: false };
                let me = self.clone();
                std::thread::spawn(move || me.ytdlp_maintenance());
            }
            if t - follows_checked >= scheduler::FOLLOWS_EVERY {
                follows_checked = t;
                let follows = scheduler::load_follows(&self.data.join("follows.json"));
                let n = scheduler::follows_due(&follows, t).iter().filter(|f| self.queue_follow(f).get("ok").and_then(Value::as_bool) == Some(true)).count();
                if n > 0 {
                    self.event(json!({"kind": "info", "message": format!("Revisando {n} seguido{}: lo nuevo se suma a la cola.", if n != 1 { "s" } else { "" })}));
                }
            }
        }
    }

    fn queue_follow(&self, f: &Value) -> Value {
        let r = if f.get("kind").and_then(Value::as_str) == Some("wallhaven") {
            self.wh_stage(f.get("job").unwrap_or(&json!({})), &json!({}))
        } else {
            self.start_link(f["url"].as_str().unwrap_or(""), &json!({ "preset": f.get("preset").cloned().unwrap_or(Value::Null) }))
        };
        let ok = r.get("ok").and_then(Value::as_bool) == Some(true);
        if ok || r.get("error").and_then(Value::as_str).unwrap_or_default().contains("ya está en la cola") {
            let _g = self.follows.lock().unwrap();
            let file = self.data.join("follows.json");
            let mut all = scheduler::load_follows(&file);
            scheduler::mark_checked(&mut all, f.get("id").and_then(Value::as_str).unwrap_or_default(), now());
            let _ = scheduler::save_follows(&file, &all);
        }
        r
    }

    // ------------------------------------------------------------------ queueing

    /// Jobs to the queue with its rules; the answer as the engine's would be.
    pub fn add(&self, items: Vec<Map<String, Value>>) -> Value {
        let (mut waiting, mut refused) = (None, Vec::new());
        {
            let mut q = self.lock();
            for it in items {
                match q.add(it) {
                    Ok(w) => waiting = Some(w),
                    Err(e) => refused.push(e),
                }
            }
        }
        self.changed_queue();
        match (waiting, refused.first()) {
            (Some(w), _) => json!({"ok": true, "waiting": w, "media": true, "refused": refused}),
            (None, Some(e)) => json!({"ok": false, "error": e}),
            (None, None) => json!({"ok": true, "waiting": 0}),
        }
    }

    /// `start`: a link to the queue.
    pub fn start_link(&self, url: &str, options: &Value) -> Value {
        match dl::start(&self.data, url, options) {
            Start::Queue(items) => self.add(items),
            Start::Answer(v) => v,
            Start::Wallhaven => match bakin_core::wallhaven::parse_url(url) {
                Some(job) => self.wh_stage(&job, options),
                None => json!({"ok": false, "field": "url", "error": "Ese enlace de Wallhaven no se puede bajar: pega un fondo, una búsqueda o una colección."}),
            },
        }
    }

    /// A pasted Wallhaven link's or a follow's job (one wallpaper, a search, a collection), checked
    /// and queued here (`_start_wallhaven`; the engine is only the catalogue now, B4). The queue's
    /// own rules say the rest (200 at most, the same job twice).
    fn wh_stage(&self, job: &Value, options: &Value) -> Value {
        let limit = options.get("limit").and_then(|v| v.as_u64().or_else(|| v.as_str().and_then(|s| s.parse().ok()))).unwrap_or(0);
        let clean = match bakin_core::wallhaven::clean_job(job, limit) {
            Ok(c) => c,
            Err(e) => return json!({"ok": false, "error": e}),
        };
        let n = clean.get("ids").and_then(Value::as_array).map(Vec::len).filter(|n| *n > 0).or_else(|| clean.get("limit").and_then(Value::as_u64).map(|n| n as usize)).unwrap_or(1);
        let label = clean.get("label").and_then(Value::as_str).unwrap_or("").to_string();
        let mut item = Map::new();
        item.insert("kind".into(), json!("wallhaven"));
        item.insert("mode".into(), json!("download"));
        item.insert("title".into(), json!(format!("Wallhaven: {label} ({n} fondo{})", if n != 1 { "s" } else { "" })));
        item.insert("job".into(), clean);
        item.insert("root".into(), json!(dl::library_root(&self.data).to_string_lossy()));
        item.insert("opts".into(), json!({"max_posts": 0}));
        self.add(vec![item])
    }

    /// «Bajar» on the catalogue's cards (or a Spotify list's matches): bakin-catalog answers their
    /// links (an album's list id may cost it a request), each joins this queue with the preset
    /// chosen, and one answer says what happened to every card (`catalog::queue_answer`).
    fn catalog_queue(&self, p: &Value) -> Value {
        let items = p.get("items").cloned().unwrap_or(json!([]));
        let preset = p.get("preset").and_then(Value::as_str).unwrap_or("").to_string();
        let found = match self.engine.call("catalog_links", crate::catalog::with_hourly(json!({ "items": items }), &self.data), SHORT * 3) {
            Ok(v) => v,
            Err(e) => return json!({"ok": false, "error": e}),
        };
        let options = if preset.is_empty() { json!({}) } else { json!({ "preset": preset }) };
        let (mut queued, mut refused) = (0, Vec::new());
        for url in found.get("links").and_then(Value::as_array).into_iter().flatten().filter_map(|l| l.get("url").and_then(Value::as_str)) {
            let r = self.start_link(url, &options);
            if r.get("ok").and_then(Value::as_bool) == Some(true) {
                queued += 1;
            } else {
                refused.push(r.get("error").and_then(Value::as_str).unwrap_or("").to_string());
            }
        }
        crate::catalog::queue_answer(&found, queued, &refused)
    }

    // ------------------------------------------------------------------ Wallhaven in Rust

    /// The cards say what's on the disk now (rule 1), not what an old archive remembers: `have`
    /// (any size), `have_sizes` («original», «1920x1080»…) and `before` (only in the history).
    fn wh_mark(&self, r: &mut Value) {
        let dest = bakin_core::wallhaven::dest(&dl::library_root(&self.data));
        let on_disk = bakin_core::wallhaven::have(&dest);
        let before = bakin_core::wallhaven::history(&dest);
        for it in r.get_mut("items").and_then(Value::as_array_mut).into_iter().flatten() {
            let id = it.get("id").and_then(Value::as_str).unwrap_or("").to_string();
            let sizes: Vec<String> = on_disk.get(&id).map(|s| s.keys().map(|k| bakin_core::wallhaven::Size::key(*k)).collect()).unwrap_or_default();
            it["have"] = json!(!sizes.is_empty());
            it["have_sizes"] = json!(sizes);
            it["before"] = json!(before.contains(&id));
        }
        self.wh_tag_later();
    }

    /// Hand-copied wallpapers get their tags later, ten at a time, 1.5 s apart; a 429 stops it for
    /// an hour (fondos rule 1). Never two at once.
    fn wh_tag_later(&self) {
        if *self.wh_tag_hold.lock().unwrap() > now() || self.wh_tagging.swap(true, Ordering::SeqCst) {
            return;
        }
        let Some(me) = self.me.upgrade() else {
            self.wh_tagging.store(false, Ordering::SeqCst);
            return;
        };
        std::thread::spawn(move || {
            let dest = bakin_core::wallhaven::dest(&dl::library_root(&me.data));
            let pace = if bakin_core::net::fixtures().is_some() { Duration::ZERO } else { Duration::from_millis(1500) };
            let fetch = bakin_core::net::for_copy();
            if let Err(e) = bakin_core::wallhaven::tag_adopted(fetch.as_ref(), &dest, 10, pace) {
                if e.starts_with("429") {
                    *me.wh_tag_hold.lock().unwrap() = now() + 3600.0;
                }
            }
            me.wh_tagging.store(false, Ordering::SeqCst);
        });
    }

    /// `wh_queue {wants, label, on_exists: ask|replace|skip|each}`: with `ask`, when some are already
    /// there in that same size, nothing is queued and the window asks once (`ask` + the repeats);
    /// `each` carries the answer per want (`replace: true|false`).
    fn wh_queue(&self, p: &Value) -> Value {
        use bakin_core::wallhaven::{conflicts, dest, have, Want};
        let wants: Vec<Want> = p.get("wants").and_then(Value::as_array).into_iter().flatten().filter_map(Want::from_json).collect();
        if wants.is_empty() {
            return json!({"ok": false, "error": "No elegiste ningún fondo."});
        }
        let on = p.get("on_exists").and_then(Value::as_str).unwrap_or("ask");
        let on_disk = have(&dest(&dl::library_root(&self.data)));
        let repeated = conflicts(&wants, &on_disk);
        if on == "ask" && !repeated.is_empty() {
            let list: Vec<Value> = repeated.iter().map(|&i| json!({"index": i, "id": wants[i].id, "size": bakin_core::wallhaven::size_label(wants[i].size)})).collect();
            return json!({"ok": false, "ask": true, "repeated": list, "count": wants.len()});
        }
        // `each`: the ones answered «No» leave; then the rest replace
        let keep: Vec<Value> = match on {
            "each" => {
                let no: Vec<usize> = p.get("skip").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_u64).map(|i| i as usize).collect();
                wants.iter().enumerate().filter(|(i, _)| !no.contains(i)).map(|(_, w)| w.to_json()).collect()
            }
            "skip" => wants.iter().enumerate().filter(|(i, _)| !repeated.contains(i)).map(|(_, w)| w.to_json()).collect(),
            _ => wants.iter().map(|w| w.to_json()).collect(),
        };
        if keep.is_empty() {
            return json!({"ok": true, "waiting": 0, "queued": 0, "skipped": wants.len()});
        }
        let label = p.get("label").and_then(Value::as_str).filter(|s| !s.trim().is_empty()).unwrap_or("Selección").to_string();
        let n = keep.len();
        let mut item = Map::new();
        item.insert("kind".into(), json!("wallhaven"));
        item.insert("title".into(), json!(bakin_core::i18n::tn("{n} fondo de Wallhaven", "{n} fondos de Wallhaven", n as i64, &[])));
        item.insert("job".into(), json!({"type": "native", "wants": keep, "label": label, "on_exists": if on == "skip" { "skip" } else { "replace" }}));
        item.insert("root".into(), json!(dl::library_root(&self.data).to_string_lossy()));
        let mut r = self.add(vec![item]);
        r["queued"] = json!(n);
        r["skipped"] = json!(wants.len() - n);
        r
    }

    /// A Wallhaven job of this binary: the window's (`native`, each want with its size) or a
    /// follow's / the engine's (`ids`, `search`, `collection`: the ids from the engine's search, the
    /// originals, the ones already there skipped and counted apart).
    fn wh_run(&self, item: &Item, cancel: &Cancel) -> Value {
        use bakin_core::wallhaven::{self as wh, OnExists, Want};
        let job = item.data.get("job").cloned().unwrap_or(json!({}));
        let kind = job.get("type").and_then(Value::as_str).unwrap_or("");
        let (wants, on_exists): (Vec<Want>, OnExists) = if kind == "native" {
            let w = job.get("wants").and_then(Value::as_array).into_iter().flatten().filter_map(Want::from_json).collect();
            (w, if job.get("on_exists").and_then(Value::as_str) == Some("skip") { OnExists::Skip } else { OnExists::Replace })
        } else {
            (self.wh_ids(&job, cancel).into_iter().map(|id| Want { id, size: None, mode: wh::Mode::Fill, focus: (0.5, 0.5) }).collect(), OnExists::Skip)
        };
        let label = job.get("label").and_then(Value::as_str).map(String::from).unwrap_or_else(|| wh_label(&job));
        let root = dl::library_root(&self.data);
        let fetch = bakin_core::net::for_copy();
        let pace = if bakin_core::net::fixtures().is_some() { Duration::ZERO } else { Duration::from_millis(1500) };
        let fake = bakin_core::trash::fake_bin_from_env();
        self.event(json!({"kind": "start", "mode": "wallhaven", "title": item.data.get("title").cloned().unwrap_or(json!("Wallhaven")), "message": "Bajando fondos"}));
        let st = wh::run(
            fetch.as_ref(),
            &wh::Job { root: &root, label: &label, wants, on_exists, pace },
            &|f| bakin_core::trash::send(f, fake.as_deref()),
            &|| cancel.is_set(),
            &|e| self.event(e),
        );
        self.changed.store(true, Ordering::SeqCst);
        let mut v = st.to_json();
        let dir = wh::sub_folder(&wh::dest(&root), &label);
        self.event(json!({"kind": "finished", "outcome": v["outcome"], "message": v["message"], "dir": dir.to_string_lossy()}));
        if kind == "search" || kind == "collection" {
            v["history"] = json!({"at": now(), "outcome": if st.blocked { "error" } else { "ok" }, "new": st.done, "skipped": st.skipped, "failed": st.errors});
        }
        v
    }

    /// The ids a follow's job asks for: given, or the engine's search pages up to the job's limit.
    fn wh_ids(&self, job: &Value, cancel: &Cancel) -> Vec<String> {
        match job.get("type").and_then(Value::as_str) {
            Some("wallpaper") => job.get("id").and_then(Value::as_str).map(|s| vec![s.to_string()]).unwrap_or_default(),
            Some("ids") => job.get("ids").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).map(String::from).collect(),
            Some("search" | "collection") => {
                let limit = job.get("limit").and_then(Value::as_u64).unwrap_or(24).clamp(1, 96) as usize;
                crate::wh_search::ids(job, limit, &|| cancel.is_set(), &self.data)
            }
            _ => Vec::new(),
        }
    }

    fn cancel_running(&self) -> bool {
        let running = self.lock().current.is_some();
        if let Some(c) = self.cancel.lock().unwrap().as_ref() {
            c.set();
        }

        running
    }


    /// The window's calls (and the probe's `/engine`).
    pub fn call(&self, method: &str, p: Value) -> Result<Value, String> {
        let text = |k: &str| p.get(k).map(m::py_str).filter(|s| s != "None").unwrap_or_default();
        let ok = |v: bool| Ok(json!({ "ok": v }));
        match method {
            "start" | "download" => Ok(self.start_link(&text("url"), p.get("options").unwrap_or(&json!({})))),
            "job_running" => Ok(json!(self.lock().current.is_some())),
            "cancel" => {
                self.lock().cancel_all();
                self.cancel_running();
                self.changed_queue();
                Ok(Value::Null)
            }
            "cancel_current" => {
                let r = self.cancel_running();
                self.changed_queue();
                ok(r)
            }
            "remove_queued" => {
                let id = p.get("item_id").and_then(|v| v.as_u64().or_else(|| v.as_str().and_then(|s| s.parse().ok()))).unwrap_or(0);
                let r = self.lock().remove(id);
                self.changed_queue();
                ok(r)
            }
            "resume_queue" => {
                self.lock().resume_all();
                self.changed_queue();
                ok(true)
            }
            "pause_queue" => {
                let reason = p.get("reason").and_then(Value::as_str).unwrap_or(bakin_core::queue::PAUSED_BY_USER).to_string();
                let scope = p.get("scope").and_then(Value::as_str).unwrap_or("all").to_string();
                self.lock().pause(&reason, p.get("until").and_then(Value::as_f64), &scope);
                self.changed_queue();
                ok(true)
            }
            "get_state" | "queue_state" => {
                let (limit, used) = dl::budget(&self.data);
                let q = self.lock();
                Ok(json!({"queue": q.state(limit, used), "running": q.current.is_some()}))
            }
            "dl_clear" => {
                self.board.lock().unwrap().clear();
                self.notify();
                ok(true)
            }
            "dl_forget" => {
                self.board.lock().unwrap().drop_problem(p.get("key").and_then(Value::as_u64).unwrap_or(0));
                self.notify();
                ok(true)
            }
            "dl_retry" => {
                let pr = self.board.lock().unwrap().drop_problem(p.get("key").and_then(Value::as_u64).unwrap_or(0));
                self.notify();
                match pr {
                    Some(pr) if !pr.url.is_empty() => Ok(self.start_link(&pr.url, &json!({"preset": pr.preset}))),
                    _ => ok(false),
                }
            }
            "open_dir" => {
                let key = p.get("key").and_then(Value::as_u64).unwrap_or(0);
                // a file's folder in «Listas · hoy» (its row's key, 0: the newest), else a job's
                let row = self.board.lock().unwrap().done.iter().find(|d| d.key == key || key == 0).and_then(|d| d.dir.clone()).map(PathBuf::from);
                let dir = row.or_else(|| self.dirs.lock().unwrap().iter().rev().find(|(k, _)| *k == key || key == 0).map(|(_, d)| d.clone()));
                // never in a test copy: Explorer would take the foreground
                if let Some(d) = dir.filter(|d| d.is_dir()) {
                    if std::env::var_os("BAKIN_HOME").is_none() {
                        let _ = std::process::Command::new("explorer.exe").arg(d).spawn();
                    }
                    return ok(true);
                }
                ok(false)
            }
            "media_analyze" => Ok(dl::analyze(&self.data, &text("url"), &text("preset_id"), p.get("whole_list").and_then(Value::as_bool).unwrap_or(false), &self.tools())),
            "media_settings" => Ok(dl::settings(&self.data)),
            "media_save_preset" => Ok(dl::save_preset(&self.data, p.get("preset").unwrap_or(&json!({})))),
            "media_delete_preset" => Ok(dl::delete_preset(&self.data, &text("preset_id"))),
            "media_restore_builtins" => Ok(json!({"ok": true, "restored": m::restore_builtins(&self.data)})),
            "media_set_option" => {
                let r = dl::set_option(&self.data, &text("key"), p.get("value").unwrap_or(&Value::Null));
                self.notify();
                Ok(r)
            }
            "media_set_site_pref" => Ok(dl::set_site_pref(&self.data, &text("url"), &text("preset_id"))),
            "media_import_presets" => Ok(dl::import_presets(&self.data, Path::new(&text("path")))),
            "media_scan_folder" => Ok(dl::scan_folder(&self.data, &text("preset_id"), &self.tools())),
            "set_hours" => {
                let enabled = p.get("enabled").is_some_and(bakin_core::queue::truthy);
                let r = dl::set_hours(&self.data, enabled, p.get("start").and_then(Value::as_i64).unwrap_or(1), p.get("end").and_then(Value::as_i64).unwrap_or(8));
                if !enabled {
                    self.lock().lift_reason_prefix("Fuera del horario");
                }
                self.changed_queue();
                Ok(r)
            }
            "cookies_status" => Ok(m::cookies::status(&self.data)),
            "cookies_vault" => Ok(m::cookies::vault_and_files(&self.data)),
            "cookies_import" => Ok(m::cookies::import(&self.data, &text("path"))),
            "cookies_take_incoming" => Ok(m::cookies::take_incoming(&self.data)),
            "cookies_use_vault" => Ok(m::cookies::use_vault(&self.data)),
            "cookies_delete_original" => Ok(m::cookies::delete_original(&self.data)),
            "cookies_forget" => Ok(m::cookies::forget(&self.data)),
            "follows_list" => {
                let all = scheduler::load_follows(&self.data.join("follows.json"));
                Ok(json!({"follows": all.into_iter().filter(|f| matches!(f.get("kind").and_then(Value::as_str), Some("media" | "wallhaven"))).collect::<Vec<_>>()}))
            }
            "follow_add" => self.follow_add(&p),
            "follow_remove" => {
                let _g = self.follows.lock().unwrap();
                let file = self.data.join("follows.json");
                let id = text("follow_id");
                let mut all = scheduler::load_follows(&file);
                let before = all.len();
                all.retain(|f| f.get("id").and_then(Value::as_str) != Some(id.as_str()));
                let _ = scheduler::save_follows(&file, &all);
                ok(all.len() < before)
            }
            "follow_check_now" => {
                let id = text("follow_id");
                let f = scheduler::load_follows(&self.data.join("follows.json")).into_iter().find(|f| f.get("id").and_then(Value::as_str) == Some(id.as_str()));
                Ok(match f {
                    Some(f) => self.queue_follow(&f),
                    None => json!({"ok": false, "error": "Ya no lo sigues."}),
                })
            }
            "convert_add" => {
                let mut b = self.board.lock().unwrap();
                let mut skipped = 0;
                for raw in p.get("paths").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str) {
                    match dl::convert_input(&self.data, raw).filter(|f| bakin_core::convert::is_allowed_input(f)) {
                        Some(f) => {
                            let src = f.display().to_string();
                            if !b.convert.iter().any(|c| c.src == src) {
                                let name = f.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                                b.convert.push(ConvertFile { src, name, status: "waiting".into(), ..ConvertFile::default() });
                            }
                        }
                        None => skipped += 1,
                    }
                }
                drop(b);
                self.notify();
                Ok(json!({"ok": true, "skipped": skipped}))
            }
            "convert_clear" => {
                self.board.lock().unwrap().convert.retain(|c| c.status == "working");
                self.notify();
                ok(true)
            }
            // one file off Convertir's list (×), never the one converting now (QA C734)
            "convert_remove" => {
                let src = text("src");
                self.board.lock().unwrap().convert.retain(|c| c.src != src || c.status == "working");
                self.notify();
                ok(true)
            }
            // «Abrir» / «Mostrar» a converted file, «Ver» / «Abrir» / «Mostrar en carpeta» a file of
            // «Listas · hoy» (QA C734, C736): only a file this queue made, never any path asked
            "convert_open" | "dl_open" => {
                let path = PathBuf::from(text("path"));
                let known = {
                    let b = self.board.lock().unwrap();
                    b.convert.iter().any(|c| c.status == "done" && Path::new(&c.out) == path) || b.done.iter().any(|d| Path::new(&d.path) == path)
                };
                if !known {
                    return Ok(json!({"ok": false, "error": "Ese archivo no salió de esta lista."}));
                }
                Ok(open_file(&path, p.get("reveal").is_some_and(bakin_core::queue::truthy)))
            }
            "convert_start" => {
                let paths: Vec<String> = p.get("paths").and_then(Value::as_array).into_iter().flatten().filter_map(|x| x.as_str().map(String::from)).collect();
                match dl::convert_item(&self.data, &paths, p.get("options").unwrap_or(&json!({})), &self.tools()) {
                    Ok((item, skipped)) => {
                        let mut r = self.add(vec![item]);
                        r["skipped"] = json!(skipped);
                        Ok(r)
                    }
                    Err(v) => Ok(v),
                }
            }
            "convert_formats" => Ok(bakin_core::convert::formats(&self.tools())),
            "tools_status" => Ok(bakin_core::tools::status(&self.data)),
            "tools_check" => Ok(self.tools_check()),
            "tools_install" => {
                let names = p.get("names").and_then(Value::as_array).into_iter().flatten().filter_map(|n| n.as_str().map(String::from)).collect();
                self.me.upgrade().map(|rt| rt.tools_install(names)).ok_or_else(|| "Bakin se está cerrando.".to_string())
            }
            "tools_progress" => {
                let pr = self.tools_progress.lock().unwrap().iter().map(|(k, (d, t))| (k.clone(), json!({"done": d, "total": t}))).collect::<Map<_, _>>();
                Ok(json!({"busy": self.tools_busy.load(Ordering::SeqCst), "progress": pr}))
            }
            "spotify_events" => {
                let all = self.sp.lock().unwrap();
                let after = p.get("after").and_then(Value::as_u64).unwrap_or(0) as usize;
                Ok(json!({"events": all.iter().skip(after).cloned().collect::<Vec<_>>(), "total": all.len()}))
            }
            "spotify_resolve" => {
                self.sp.lock().unwrap().clear();
                self.engine.call(method, crate::catalog::with_hourly(p, &self.data), SHORT * 3)
            }
            // Wallhaven in Rust (α7 P1; docs/research/2026-11-11-fondos-descargas.md): what's on the disk
            // now, the «Selección» cart, and a download that asks only for the same size
            // «Carpeta de datos» (PLAN 0.18.4): moved whole or not at all, used from the next start
            "data_dir_info" => {
                let base = bakin_core::paths::redirect_base();
                Ok(json!({"path": self.data.to_string_lossy(), "default": base.to_string_lossy(), "moved": bakin_core::paths::moved_to(&base).unwrap_or_default(), "missing": bakin_core::paths::redirect_missing()}))
            }
            "data_dir_move" => Ok(match bakin_core::paths::move_data(&self.data, &bakin_core::paths::redirect_base(), Path::new(&text("dest"))) {
                Ok(t) => json!({"ok": true, "path": t.to_string_lossy(), "restart": true}),
                Err(e) => json!({"ok": false, "error": e}),
            }),
            "data_dir_restore" => Ok(match bakin_core::paths::undo_move(&bakin_core::paths::redirect_base()) {
                Ok(()) => json!({"ok": true, "restart": true}),
                Err(e) => json!({"ok": false, "error": e}),
            }),
            "wh_have" => Ok(bakin_core::wallhaven::have_json(&bakin_core::wallhaven::dest(&dl::library_root(&self.data)))),
            "wh_selection" => {
                if let Some(items) = p.get("items").and_then(Value::as_array) {
                    bakin_core::wallhaven::selection_save(&self.data, items).map_err(|e| e.to_string())?;
                }
                let items = bakin_core::wallhaven::selection_load(&self.data);
                Ok(json!({"items": items, "estimate": bakin_core::wallhaven::estimate(&items)}))
            }
            "wh_queue" => Ok(self.wh_queue(&p)),
            // the search, collections and account state in Rust (α7 P1; the key from credstore,
            // never in an answer or a log): the cards marked with what's on the disk now
            "wallhaven_search" | "wallhaven_collection" => {
                let mut r = crate::wh_search::call(method, &p, &self.data);
                self.wh_mark(&mut r);
                Ok(r)
            }
            "wallhaven_my_collections" | "wallhaven_account" => Ok(crate::wh_search::call(method, &p, &self.data)),
            // Imágenes (α7 P4–P6): «Poner de fondo», its framing, the lock screen, what each
            // monitor shows («Fondo N»)
            "wallpaper_set" | "wallpaper_focus_set" | "wallpaper_focus_get" | "lockscreen_set" | "wallpaper_shown" => crate::photos::wallpaper_call(method, &p, &self.data),
            // «Borrar» on many: each to the Recycle Bin, one «Deshacer» brings them all back
            "wh_delete" => {
                let paths: Vec<PathBuf> = p.get("paths").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).map(PathBuf::from).collect();
                let root = dl::library_root(&self.data);
                let fake = bakin_core::trash::fake_bin_from_env();
                let mut gone = Vec::new();
                for f in paths.iter().filter(|f| f.starts_with(&root) && f.is_file()) {
                    if bakin_core::trash::send(f, fake.as_deref()).is_ok() {
                        gone.push(f.to_string_lossy().into_owned());
                    }
                }
                self.changed.store(true, Ordering::SeqCst);
                Ok(json!({"ok": !gone.is_empty(), "deleted": gone}))
            }
            "wh_undo_delete" => {
                let fake = bakin_core::trash::fake_bin_from_env();
                let mut back = 0;
                for f in p.get("paths").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str) {
                    let f = Path::new(f);
                    if bakin_core::trash::restore(f, &bakin_core::trash::bin_root_of(f, fake.as_deref())).is_ok() {
                        back += 1;
                    }
                }
                self.changed.store(true, Ordering::SeqCst);
                Ok(json!({"ok": back > 0, "restored": back}))
            }
            "catalog_thumbs" | "remote_thumbs" => Ok(self.remote_thumbs(p.get("urls").and_then(Value::as_array).into_iter().flatten().filter_map(|u| u.as_str().map(String::from)).collect())),
            // what queues through the engine (it prepares, this queue takes)
            "wallhaven_download" => Ok(self.wh_stage(p.get("job").unwrap_or(&json!({})), &json!({}))),
            "wallhaven_follow" => Ok(self.wallhaven_follow(&p)),
            "wallhaven_open" => Ok(wallhaven_open(p.get("wallpaper_id").and_then(Value::as_str).unwrap_or(""))),
            // the catalogue's cards: bakin-catalog says the links, this queue takes them (B4)
            "catalog_download" | "spotify_download" => Ok(self.catalog_queue(&p)),
            // the engine's own: the catalogue, Spotify's names, Wallhaven's search
            // the monitors now (Wallhaven's «Para qué pantalla», «Poner de fondo»): never cached
            "wallpaper_monitors" => {
                let m = bakin_core::wallpaper::monitors()?;
                Ok(json!({"monitors": m.iter().map(|m| { let mut v = m.to_json(); v["label"] = json!(m.label()); v["ratio"] = json!(bakin_core::wallpaper::nearest_ratio(m.w, m.h)); v }).collect::<Vec<_>>(), "dry": bakin_core::wallpaper::dry()}))
            }
            // Cuentas › Wallhaven: the key goes to Windows' Credential Manager through the engine
            // (`credstore`, the same target as today; a test copy has its own), checked once with
            // Wallhaven; nothing here keeps, logs or echoes it
            "wallhaven_account_set" | "wallhaven_account_clear" => {
                // its answer says only whether there is a key (`key: true`), never the key
                Ok(crate::wh_search::account(method, &p, &self.data))
            }
            // bakin-catalog (B4): the hour's budget with each call, «have» from this side
            "catalog_search" | "catalog_page" => {
                let mut r = self.engine.call(method, crate::catalog::with_hourly(p, &self.data), SHORT * 3)?;
                crate::catalog::mark(&mut r, &crate::catalog::have_ids(&self.data));
                Ok(r)
            }
            "spotify_cancel" | "read_text_file" => self.engine.call(method, p, SHORT * 3),
            _ => Err(format!("«{method}» no está en este binario todavía.")),
        }
    }

    fn follow_add(&self, p: &Value) -> Result<Value, String> {
        let url = p.get("url").and_then(Value::as_str).unwrap_or("").trim().to_string();
        let file = self.data.join("follows.json");
        if scheduler::load_follows(&file).iter().any(|f| scheduler::same_link(f["url"].as_str().unwrap_or_default(), &url)) {
            return Ok(json!({"ok": false, "error": "Ya lo sigues."}));
        }
        let ms = m::load_settings(&self.data);
        let pid = p.get("preset_id").and_then(Value::as_str).filter(|s| !s.is_empty()).map(str::to_string).unwrap_or_else(|| ms["default_preset"].as_str().unwrap_or("").to_string());
        let Some(preset) = m::preset_by_id(&ms, &pid) else { return Ok(json!({"ok": false, "error": "Ese preset ya no existe."})) };
        if !m::is_web_url(&url) {
            return Ok(json!({"ok": false, "error": "Eso no es un enlace http(s)."}));
        }
        let only_new = p.get("only_new").is_some_and(bakin_core::queue::truthy);
        let mut seen = 0;
        if only_new {
            // what's there now counts as downloaded: only what comes later is fetched
            match m::run::list_entries(&url, &preset, &self.data, &self.tools()) {
                Ok(rows) => seen = m::archive::mark_seen(&m::destination(&preset, &dl::library_root(&self.data)), &rows).unwrap_or(0),
                Err(e) => return Ok(json!({"ok": false, "error": e.0})),
            }
        }
        let every = p.get("every_hours").and_then(Value::as_i64).unwrap_or(24).clamp(1, 24 * 30);
        let id: String = format!("{:x}", (now() * 1000.0) as u64);
        let follow = json!({"id": id, "kind": "media", "url": url, "preset": pid, "every_hours": every, "last_check": now(), "added": now(), "history": []});
        let _g = self.follows.lock().unwrap();
        let mut all = scheduler::load_follows(&file);
        all.push(follow.clone());
        scheduler::save_follows(&file, &all).map_err(|e| e.to_string())?;
        Ok(json!({"ok": true, "follow": follow, "seen": seen}))
    }

    /// «Seguir esta búsqueda…» in Wallhaven (the engine's `wallhaven_follow`, QA C47): a search or a
    /// collection, checked; the first ones queued now, then what is new every few hours in its own
    /// folder (Wallhaven/<name>), also with the window closed.
    fn wallhaven_follow(&self, p: &Value) -> Value {
        let file = self.data.join("follows.json");
        let entry = {
            let _g = self.follows.lock().unwrap();
            let mut all = scheduler::load_follows(&file);
            let entry = match wallhaven_follow_entry(p.get("job").unwrap_or(&Value::Null), p.get("every_hours"), &format!("{:010x}", ((now() * 1000.0) as u64) & 0xff_ffff_ffff)) {
                Ok(e) => e,
                Err(e) => return json!({"ok": false, "error": e}),
            };
            if all.iter().any(|f| f.get("kind").and_then(Value::as_str) == Some("wallhaven") && f.get("job") == entry.get("job")) {
                return json!({"ok": false, "error": "Ya la sigues."});
            }
            all.push(entry.clone());
            if let Err(e) = scheduler::save_follows(&file, &all) {
                return json!({"ok": false, "error": e.to_string()});
            }
            entry
        };
        // the first ones now (`_queue_follow`)
        let r = self.queue_follow(&entry);
        json!({"ok": true, "follow": entry, "queued": r.get("ok").and_then(Value::as_bool) == Some(true)})
    }

    /// Descargas' rows now.
    pub fn snapshot(&self) -> Snapshot {
        let (limit, used) = dl::budget(&self.data);
        let (state, waiting, total) = {
            let q = self.lock();
            let st = q.state(limit, used);
            let w: Vec<Waiting> = q.items.iter().take(100).map(|i| Waiting { id: i.id, title: i.data.get("title").map(m::py_str).unwrap_or_default(), kind: i.kind().to_string(), held: !q.runnable(i) }).collect();
            (st, w, q.items.len())
        };
        let b = self.board.lock().unwrap().clone();
        let fm = bakin_core::convert::formats(&self.tools());
        let list = |k: &str| fm[k].as_array().into_iter().flatten().filter_map(|x| x.as_str().map(String::from)).collect::<Vec<_>>();
        Snapshot {
            running: b.running.clone(),
            waiting,
            total_waiting: total,
            problems: b.problems.clone(),
            done: b.done.clone(),
            pause: pause_of(&state),
            today: (limit > 0).then_some((used, limit)),
            log: b.log.clone(),
            convert: b.convert.clone(),
            formats: (list("image"), list("audio"), list("video")),
            engine: self.engine.running(),
            finished: b.finished.clone(),
        }
    }

    /// Whether the queue is paused and how many jobs it has (running one included), for the
    /// tray. Reads nothing from disk: `get_state`'s budget reads `media.json`, which on a new
    /// Bakin writes it and the welcome would never show (C318).
    pub fn queue_brief(&self) -> (bool, i64) {
        let q = self.lock();
        (q.paused(), q.items.len() as i64 + i64::from(q.current.is_some()))
    }

    pub fn watch(&self, f: Watcher) {
        self.watchers.lock().unwrap().push(f);
    }
}

/// «Abrir en Wallhaven» from the preview (the engine's `wallhaven_open`): the wallpaper's page in the
/// browser. Only a wallpaper id (letters and digits); never in a test copy (the browser would take
/// the foreground): the answer says which page it would have opened (`dry`).
fn wallhaven_open(id: &str) -> Value {
    if id.is_empty() || id.len() > 16 || !id.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return json!({"ok": false, "error": "Ese fondo no es válido."});
    }
    let url = format!("https://wallhaven.cc/w/{id}");
    if std::env::var_os("BAKIN_HOME").is_some() {
        return json!({"ok": true, "dry": true, "url": url});
    }
    json!({"ok": std::process::Command::new("explorer.exe").arg(&url).spawn().is_ok()})
}

/// A file with its program, or Explorer with it selected (`reveal`). Never in a test copy: the
/// other program would take the foreground; the answer says it would have (`dry`).
fn open_file(path: &Path, reveal: bool) -> Value {
    if !path.exists() {
        return json!({"ok": false, "error": "Ese archivo ya no está."});
    }
    if reveal {
        // the file's folder with the file selected (QA C1014; a test copy writes it down)
        let mut r = bakin_core::reveal::reveal(path, &bakin_core::paths::data_dir()).unwrap_or_else(|e| json!({"ok": false, "error": e}));
        r["reveal"] = json!(true);
        return r;
    }
    if std::env::var_os("BAKIN_HOME").is_some() {
        return json!({"ok": true, "dry": true, "reveal": reveal});
    }
    json!({"ok": std::process::Command::new("explorer.exe").arg(path).spawn().is_ok()})
}

// ------------------------------------------------------------------ the library's side of a job

impl Hooks for Runtime {
    fn invalidate(&self) {
        self.changed.store(true, Ordering::SeqCst);
    }

    /// A preset's folder outside the download folder joins the library (`_join_preset_folder`).
    fn join_folder(&self, out_dir: &Path, root: &Path) {
        if out_dir.is_dir() && !bakin_core::paths::is_inside(out_dir, root) {
            let p = bakin_core::paths::resolve(out_dir);
            if bakin_core::index::check_new_folder(&p, root, &self.data).is_none() {
                let mut all = bakin_core::index::user_folders(&self.data);
                all.push(p);
                let _ = bakin_core::index::save_user_folders(&self.data, &all);
            }
        }
    }

    /// «Mejorar calidad»: favourites, tags and plays follow the song to its new file; the old one
    /// goes to the Recycle Bin (`_finish_upgrade`).
    fn finish_upgrade(&self, replaces: &Value, files: &[String], emit: &dyn Fn(Value)) {
        let old = PathBuf::from(replaces.get("path").and_then(Value::as_str).unwrap_or(""));
        let old_name = old.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let Some(new) = files.iter().map(PathBuf::from).find(|f| f.is_file() && *f != old) else {
            emit(json!({"kind": "warn", "message": format!("{old_name}: no se pudo bajar de nuevo; se conserva el archivo actual.")}));
            return;
        };
        let id = replaces.get("id").and_then(Value::as_str).unwrap_or("");
        let (cid, old_rel) = id.split_once('|').unwrap_or(("", ""));
        let root = dl::library_root(&self.data);
        let Some(col) = bakin_core::index::collections(&root, &self.data).into_iter().find(|c| c.id == cid) else { return };
        if !old.is_file() {
            return;
        }
        let new_rel = new.strip_prefix(&col.root).map(|r| r.to_string_lossy().replace('\\', "/")).unwrap_or_default();
        let mut meta = bakin_core::meta::Meta::load(&col.meta_path);
        let kept = meta.get(old_rel);
        let follow: Map<String, Value> = kept.into_iter().filter(|(k, _)| k == "fav" || k == "tags").collect();
        if !follow.is_empty() {
            meta.update(&new_rel, follow);
            let _ = meta.save();
        }
        let new_id = format!("{cid}|{new_rel}");
        let mut music = bakin_core::music::views::Music::open(&self.data);
        music.store.move_plays(id, &new_id);
        music.playlists.rename_ids(id, &new_id);
        let new_name = new.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        match bakin_core::trash::send(&old, bakin_core::trash::fake_bin_from_env().as_deref()) {
            Ok(()) => emit(json!({"kind": "info", "message": format!("{old_name} → {new_name}; el anterior está en «Eliminadas» (Papelera).")})),
            Err(e) => emit(json!({"kind": "warn", "message": format!("Se bajó {new_name}, pero no se pudo mandar {old_name} a la Papelera: {e}")})),
        }
        self.invalidate();
    }
}

/// The window's view of the queue.
pub struct Handle(pub Arc<Runtime>);

impl bakin_ui::main_window::Downloads for Handle {
    fn snapshot(&self) -> Snapshot {
        self.0.snapshot()
    }
    fn call(&self, method: &str, params: Value) -> Result<Value, String> {
        self.0.call(method, params)
    }
    fn call_async(&self, method: &str, params: Value, done: Box<dyn FnOnce(Result<Value, String>) + Send>) {
        let rt = self.0.clone();
        let method = method.to_string();
        std::thread::spawn(move || done(rt.call(&method, params)));
    }
    fn watch(&self, f: Box<dyn Fn() + Send + Sync>) {
        self.0.watch(f);
    }
    fn live(&self) -> bool {
        true
    }
}

/// A follow's folder name when the job has no label (wallhaven.label_for).
fn wh_label(job: &Value) -> String {
    let f = job.get("filters").cloned().unwrap_or(json!({}));
    if let Some(q) = f.get("q").and_then(Value::as_str).filter(|q| !q.trim().is_empty()) {
        return q.trim().to_string();
    }
    match f.get("sorting").and_then(Value::as_str) {
        Some("toplist") => "Populares",
        Some("date_added") => "Recientes",
        Some("random") => "Al azar",
        Some("views") => "Más vistos",
        Some("favorites") => "Favoritos",
        _ => if job.get("type").and_then(Value::as_str) == Some("ids") { "Fondos sueltos" } else { "Búsqueda" },
    }
    .to_string()
}

/// The follow «Seguir esta búsqueda…» saves (the engine's `wallhaven_follow_prepare`): only a
/// search or a collection, checked, every 1 h … 30 days (24 h when it can't be read).
fn wallhaven_follow_entry(job: &Value, every: Option<&Value>, id: &str) -> Result<Value, String> {
    if !matches!(job.get("type").and_then(Value::as_str), Some("search" | "collection")) {
        return Err("Solo se puede seguir una búsqueda o una colección.".into());
    }
    let clean = bakin_core::wallhaven::clean_job(job, 0)?;
    let every = every.and_then(|v| v.as_i64().or_else(|| v.as_str().and_then(|s| s.trim().parse().ok()))).map(|h| h.clamp(1, 24 * 30)).unwrap_or(24);
    let label = clean.get("label").and_then(Value::as_str).unwrap_or("Wallhaven").to_string();
    Ok(json!({"id": id, "kind": "wallhaven", "job": clean, "url": format!("wallhaven:{label}"), "title": format!("Wallhaven: {label}"),
              "every_hours": every, "last_check": 0, "enabled": true}))
}

#[cfg(test)]
mod follow_tests {
    use super::*;

    #[test]
    fn a_wallhaven_search_or_collection_can_be_followed() {
        // QA C47: «Seguir esta búsqueda…» (the web's wallhaven_follow)
        let f = wallhaven_follow_entry(&json!({"type": "search", "filters": {"q": "montañas", "sorting": "toplist"}, "label": "montañas"}), Some(&json!(6)), "abc").unwrap();
        assert_eq!(f["kind"], "wallhaven");
        assert_eq!(f["every_hours"], 6);
        assert_eq!(f["last_check"], 0);
        assert_eq!(f["job"]["type"], "search");
        assert_eq!(f["job"]["label"], "montañas");
        assert_eq!(f["title"], "Wallhaven: montañas");
        assert_eq!(f["url"], "wallhaven:montañas");
        let c = wallhaven_follow_entry(&json!({"type": "collection", "user": "Someone", "id": "123", "label": "Mías"}), Some(&json!(99999)), "x").unwrap();
        assert_eq!(c["every_hours"], 24 * 30);
        assert_eq!(wallhaven_follow_entry(&json!({"type": "search", "filters": {}}), None, "y").unwrap()["every_hours"], 24);
        assert!(wallhaven_follow_entry(&json!({"type": "ids", "ids": ["abc123"]}), None, "z").is_err());
        assert!(wallhaven_follow_entry(&json!({"type": "collection", "user": "no válido!", "id": "1"}), None, "z").is_err());
        // the scheduler finds it due at once: the first ones come now, then every few hours
        assert_eq!(scheduler::follows_due(&[f], now()).len(), 1);
    }
}

/// A job's stages for the telemetry (`bakin_core::perf`): durations and counts only.
struct Stages {
    started: Instant,
    stage: &'static str,
    since: Instant,
    took: Vec<(&'static str, f64)>,
    files: usize,
}

impl Stages {
    fn new() -> Stages {
        let now = Instant::now();
        Stages { started: now, stage: "prepare_ms", since: now, took: Vec::new(), files: 0 }
    }

    fn enter(&mut self, stage: &'static str) {
        if stage == self.stage {
            return;
        }
        let now = Instant::now();
        let ms = now.duration_since(self.since).as_secs_f64() * 1000.0;
        match self.took.iter_mut().find(|(k, _)| *k == self.stage) {
            Some((_, t)) => *t += ms,
            None => self.took.push((self.stage, ms)),
        }
        self.stage = stage;
        self.since = now;
    }

    /// One of the job's events (`media_progress`, `media_post`, `media_file`…).
    fn saw(&mut self, e: &Value) {
        match e.get("kind").and_then(Value::as_str) {
            Some("media_progress") if e.get("status").and_then(Value::as_str) == Some("downloading") => self.enter("download_ms"),
            Some("media_post") => self.enter("post_ms"),
            Some("media_file") => self.files += 1,
            _ => {}
        }
    }

    fn done(mut self, name: &'static str, ok: bool) {
        self.enter("end");
        let total = self.started.elapsed().as_secs_f64() * 1000.0;
        let mut fields = self.took;
        fields.push(("files", self.files as f64));
        fields.push(("ok", ok as u8 as f64));
        bakin_core::perf::event("work", name, Some(total), &fields);
    }
}
