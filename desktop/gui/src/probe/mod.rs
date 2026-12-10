//! The test probe (PLAN-1.0 A5, TEST §3.2): what CDP is for the web smoke, for the native window.
//! Compiled only with `feature = "probe"` (never in `default`, never in a build that ships:
//! `release.ps1` builds without it and fails if the exe contains [`MARKER`]), and even then it
//! starts only in a test copy: `BAKIN_HOME` set **and** `BAKIN_PROBE=1`.
//!
//! HTTP/1.1 on `127.0.0.1:<random port>`; the port and a 32-byte random token go to
//! `%BAKIN_HOME%\probe.json`. Every request needs `Authorization: Bearer <token>` (else 401) and a
//! loopback `Host` (else 403). Endpoints (JSON in and out):
//!
//! | | |
//! |---|---|
//! | `GET /tree` | the registry after a fresh frame: every node's id, role, label, text, bounds (logical and physical px), visible, enabled, focused, clipped, tab index |
//! | `GET /state` | the window (size, scale, active), the focused node, open dialogs, `problems` (panics and logged errors), the foreground watch, what views published |
//! | `POST /action {name, data?}` | dispatches a GPUI action by name |
//! | `POST /invoke {id}` | a click on the node, inside GPUI (no Windows message, no cursor) |
//! | `POST /mouse {id \| x,y, kind}` | `move`/`click`/`double`/`right`/`wheel`/`leave` **posted** to our own HWND (`PostMessage`, never `SendInput`) |
//! | `POST /keys {keys}` | keystrokes (`"tab shift-tab enter"`) dispatched to the window (down and up), no OS focus needed |
//! | `POST /resize {w, h}` | the client area in logical px, without activating (not GPUI's `resize`) |
//! | `POST /dpi {dpi}` | another display scale (144 = 150 %): a `WM_DPICHANGED` to its own window; `/resize` after it (B13) |
//! | `POST /window {op}` | what Windows does to the window, never activating it: `minimize`, `restore`, `hide`, `show`, `maximize`, `unmaximize`, `theme`, `settings`, `composition`, `drop_accent` (the accent gone behind Bakin's back), `state`; answers the accent read back from Windows and the keeper's count (C1001) |
//! | `GET /cursor?id=` (or `?x=&y=`) | the pointer Windows shows there: a posted move, the window's hit test, its `WM_SETCURSOR` read back on its own thread (C1003) |
//! | `GET /ring?id=` | how many pixels around a focused node its focus ring changes (C182) |
//! | `GET /screenshot?id=` | PNG of **our** window's client area (or one node): `PrintWindow(PW_RENDERFULLCONTENT)` |
//! | `POST /engine {method, params}` | the engine, through the same method list the shell allows |
//! | `GET /metrics[?reset]` | first frame, frames, each frame's work (`frame_ms`: n, p50, p95, max since the last `?reset`), GPU, memory, `measure.json`'s numbers |
//! | `POST /system {method, params}` | the system layer (`crate::system`: tray, shortcuts, autostart, updater) |
//! | `POST /quit` | closes the app |
//!
//! It never touches the user's mouse, keyboard or foreground: input goes into our own window
//! only, and a watcher records whether the foreground ever became ours (`/state.foreground`).

mod http;
mod win;

use std::net::TcpListener;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{sync_channel, SyncSender};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use futures::channel::mpsc::{unbounded, UnboundedSender};
use futures::StreamExt;
use gpui::{
    AnyWindowHandle, App, Keystroke, KeyUpEvent, Modifiers, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, OperatingSystem, PlatformInput, Window,
};
use serde_json::{json, Value};

use http::{Request, Response};

use crate::registry::{self, Node, Role};

/// The probe's unique string: the `Server` header of every answer. `release.ps1` and
/// `tests/test_probe_release.py` fail if a shipped exe contains it.
pub const MARKER: &str = "bakin-probe/1";

/// Whether this process may run the probe: a test copy that asked for it.
pub fn enabled() -> bool {
    let home = std::env::var_os("BAKIN_HOME").is_some_and(|v| !v.is_empty());
    home && std::env::var("BAKIN_PROBE").is_ok_and(|v| v == "1")
}

/// Whether this test copy's windows go off every monitor (`BAKIN_PROBE_OFFSCREEN=1`, with the
/// probe): the smoke and the capture tool then size them freely, even past what the monitors hold.
pub fn offscreen() -> bool {
    enabled() && std::env::var("BAKIN_PROBE_OFFSCREEN").is_ok_and(|v| v == "1")
}

// ------------------------------------------------------------------ problems («sin errores»)

static PROBLEMS: Mutex<Vec<String>> = Mutex::new(Vec::new());
/// Set while the probe calls into GPUI for itself (logged errors then aren't Bakin's).
static QUIET: AtomicBool = AtomicBool::new(false);

fn problem(text: String) {
    if let Ok(mut p) = PROBLEMS.lock() {
        if p.len() < 200 {
            p.push(text);
        }
    }
}

struct ProblemLog;

impl log::Log for ProblemLog {
    fn enabled(&self, m: &log::Metadata) -> bool {
        m.level() <= log::Level::Error
    }
    fn log(&self, r: &log::Record) {
        if !self.enabled(r.metadata()) {
            return;
        }
        let text = r.args().to_string();
        // debug builds only: GPUI asks for the D3D debug layer, which exists only with Windows'
        // optional «Graphics Tools» (DXGI_ERROR_SDK_COMPONENT_MISSING); not a problem of Bakin
        if cfg!(debug_assertions) && text.contains("0x887A002D") {
            return;
        }
        // what the probe itself provokes: GPUI logs that AMD's AGS dll isn't there while
        // answering `gpu_specs()` (only /metrics asks)
        if QUIET.load(Ordering::Relaxed) {
            return;
        }
        // GPUI's VSync redraw (or broadcast) reaching a window it already closed: GPUI's, harmless
        // (C510, `window::is_gpui_redraw_of_a_closed_window`)
        if crate::window::is_gpui_redraw_of_a_closed_window(r.file(), &text) {
            return;
        }
        // where it was logged, too (GPUI's `log_err` leaves the target empty)
        let at = match (r.file(), r.line()) {
            (Some(f), Some(l)) => format!(" @ {f}:{l}"),
            _ => String::new(),
        };
        problem(format!("error [{}]: {text}{at}", r.target()));
    }
    fn flush(&self) {}
}

/// A record seen by the app's own `log` logger (the shell's log file, `app/src/logs.rs`): there is
/// only one `log` logger per process, so that one hands every record here too.
pub fn note_log(r: &log::Record) {
    log::Log::log(&ProblemLog, r);
}

/// Collects panics and logged errors for the smoke's «sin pánicos ni errores» (call first thing
/// in `main`). The previous panic hook still runs.
pub fn install_hooks() {
    if !enabled() {
        return;
    }
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        problem(format!("panic: {info}"));
        previous(info);
    }));
    if log::set_boxed_logger(Box::new(ProblemLog)).is_ok() {
        log::set_max_level(log::LevelFilter::Error);
    }
}

// ------------------------------------------------------------------ published state

static PUBLISHED: Mutex<Option<serde_json::Map<String, Value>>> = Mutex::new(None);

/// A view says something about itself for `/state` (the current view, the queue...).
pub fn publish(key: &str, value: Value) {
    if let Ok(mut p) = PUBLISHED.lock() {
        p.get_or_insert_with(Default::default).insert(key.to_string(), value);
    }
}

// ------------------------------------------------------------------ engine

type EngineFn = dyn Fn(&str, Value) -> Result<Value, String> + Send + Sync;
static ENGINE: OnceLock<Box<EngineFn>> = OnceLock::new();

/// Connects `/engine` to the app's engine client (when the native app has one).
pub fn set_engine(f: impl Fn(&str, Value) -> Result<Value, String> + Send + Sync + 'static) {
    let _ = ENGINE.set(Box::new(f));
}

/// The methods the Tauri shell let its page call (its `ENGINE_METHODS`, frozen here when β B3
/// removed the shell): the probe never allows more than the web page could.
const PAGE_METHODS: &[&str] = &[
    "get_state", "job_running",
    "start", "cancel", "cancel_current", "remove_queued", "resume_queue", "pause_queue", "set_out_dir", "undo_move", "open_dir", "log_info", "open_logs", "sleep_if_idle", "resume_due", "wallpaper_sources", "wallhaven_account", "wallhaven_account_set", "wallhaven_account_clear", "wallhaven_my_collections", "wallhaven_follow", "wallhaven_collection", "queue_pause", "queue_resume",
    "library_overview", "library_items", "library_set_favorite", "library_tag", "library_delete",
    "library_deleted", "library_restore", "library_forget", "library_add_folder",
    "library_remove_folder", "library_open", "library_reveal",
    "media_settings", "media_analyze", "music_tracks", "music_cover", "music_played", "music_state_get", "music_state_set", "music_overview", "music_groups", "music_playlist_save", "music_playlist_add", "music_playlist_remove", "music_playlist_delete", "music_playlist_export", "music_mirror_set", "music_mirror_off", "music_mirror_sync", "music_mirror_open", "lan_library", "lan_star", "lan_scrobble", "lan_cover", "lan_lyrics", "lan_download", "lan_code", "first_run_done", "cookies_status", "set_hours", "follows_list", "follow_add", "follow_remove", "follow_check_now", "media_save_preset", "media_delete_preset", "media_restore_builtins", "media_set_option",
    "media_import_presets", "media_set_site_pref", "media_scan_folder", "media_redownload", "media_maintenance",
    "tools_install", "tools_check",
    "library_upgrade_audio", "convert_formats", "convert_inspect", "convert_start", "convert_open",
    "wallhaven_search", "wallhaven_download", "wallhaven_open", "music_search_open", "cookies_vault", "cookies_import", "cookies_delete_original", "cookies_forget", "cookies_use_vault", "cookies_take_incoming", "library_redownload", "music_clean_propose", "music_clean_apply", "music_tags_undo", "music_mb_start", "music_mb_enable", "catalog_search", "catalog_page", "catalog_thumbs", "catalog_download", "spotify_resolve", "spotify_cancel", "read_text_file", "settings_set", "music_loudness_scan", "music_gains", "music_lyrics", "music_lyrics_fetch", "data_dir_info", "data_dir_move", "backup_export", "backup_inspect", "backup_import", "music_mb_cancel", "music_dupes", "music_dupes_resolve", "music_stats",
];
/// Methods of the native binary's runtime with no engine method of the same name.
pub const NATIVE_METHODS: &[&str] = &["wallpaper_monitors", "wallpaper_set", "wallpaper_focus_set", "lockscreen_set", "wh_have", "wh_selection", "wh_queue", "wh_delete", "wh_undo_delete", "data_dir_restore"];

pub fn engine_methods() -> &'static [String] {
    static LIST: OnceLock<Vec<String>> = OnceLock::new();
    LIST.get_or_init(|| PAGE_METHODS.iter().chain(NATIVE_METHODS).map(|m| m.to_string()).collect())
}

// ------------------------------------------------------------------ the server

type Run = Box<dyn FnOnce(&mut Window, &mut App, Reply) + Send>;

struct Job {
    run: Run,
    reply: Reply,
}

#[derive(Clone)]
struct Reply(SyncSender<Response>);

impl Reply {
    fn send(&self, r: Response) {
        let _ = self.0.try_send(r);
    }
}

struct Shared {
    port: u16,
    token: String,
    hwnd: isize,
    started: Instant,
    first_frame_ms: f64,
    jobs: UnboundedSender<Job>,
    foreground_samples: AtomicU64,
    foreground_owned: AtomicU64,
    /// The request being served (or last served), and the one when the foreground first was ours:
    /// to tell what did it.
    last_request: std::sync::Mutex<String>,
    owned_first_at: std::sync::Mutex<Option<String>>,
    quitting: AtomicBool,
}

/// What [`start`] opened.
pub struct Probe {
    pub port: u16,
}

/// Starts the probe for this window if [`enabled`]: sends the window to the bottom of the z-order
/// (never over the user's game), starts the foreground watcher, the server and the UI-thread
/// worker, and writes `probe.json`. `first_frame_ms`: when the window's first frame was ready,
/// from the process start.
pub fn start(handle: AnyWindowHandle, first_frame_ms: f64, cx: &mut App) -> Option<Probe> {
    if !enabled() {
        return None;
    }
    let home = std::path::PathBuf::from(std::env::var_os("BAKIN_HOME")?);
    let hwnd = handle.update(cx, |_, window, _| crate::window::hwnd(window).map(|h| h.0 as isize)).ok().flatten()?;
    win::send_to_bottom(win::hwnd(hwnd));
    win::never_handed_the_foreground(win::hwnd(hwnd));
    // BAKIN_PROBE_OFFSCREEN=1 (the smoke and the capture tool): off every monitor, so the run
    // doesn't depend on the user's monitors (QA C730) and never shows over their work
    // (from another thread, like `/resize`: SetWindowPos sends WM_MOVE at once, and GPUI must not
    // be in the middle of an update when it arrives; we are, here)
    if offscreen() {
        std::thread::spawn(move || win::move_off_desktop(win::hwnd(hwnd)));
    }

    let listener = TcpListener::bind("127.0.0.1:0").ok()?;
    let port = listener.local_addr().ok()?.port();
    let mut raw = [0u8; 32];
    getrandom::fill(&mut raw).ok()?;
    let token: String = raw.iter().map(|b| format!("{b:02x}")).collect();

    let (tx, mut rx) = unbounded::<Job>();
    let shared = Arc::new(Shared {
        port,
        token: token.clone(),
        hwnd,
        started: Instant::now(),
        first_frame_ms,
        jobs: tx,
        foreground_samples: AtomicU64::new(0),
        foreground_owned: AtomicU64::new(0),
        last_request: std::sync::Mutex::new(String::new()),
        owned_first_at: std::sync::Mutex::new(None),
        quitting: AtomicBool::new(false),
    });

    // the UI-thread worker: every job runs with the window
    cx.spawn(async move |cx| {
        while let Some(job) = rx.next().await {
            let reply = job.reply.clone();
            let run = job.run;
            if handle.update(cx, move |_, window, cx| run(window, cx, reply)).is_err() {
                job.reply.send(Response::error(410, "la ventana se cerró"));
            }
        }
    })
    .detach();

    // the foreground watcher: was the foreground ever ours? (it must never be)
    let watch = shared.clone();
    let _ = std::thread::Builder::new().name("probe-foreground".into()).spawn(move || loop {
        win::mark_our_windows();
        watch.foreground_samples.fetch_add(1, Ordering::Relaxed);
        if win::foreground_is_ours() {
            if watch.foreground_owned.fetch_add(1, Ordering::Relaxed) == 0 {
                let last = watch.last_request.lock().map(|l| l.clone()).unwrap_or_default();
                if let Ok(mut f) = watch.owned_first_at.lock() {
                    *f = Some(format!("{last} ({} ms)", watch.started.elapsed().as_millis()));
                }
            }
        }
        std::thread::sleep(Duration::from_millis(50));
    });

    let serve = shared.clone();
    std::thread::Builder::new()
        .name("probe-http".into())
        .spawn(move || {
            for stream in listener.incoming().flatten() {
                let s = serve.clone();
                // one thread per connection: a slow capture never blocks /state
                let _ = std::thread::Builder::new().name("probe-conn".into()).spawn(move || {
                    let resp = match http::read_request(&stream) {
                        Ok(req) => handle_request(&s, req),
                        Err(e) => Response::error(400, e.to_string()),
                    };
                    let _ = http::write_response(&stream, &resp);
                });
            }
        })
        .ok()?;

    let info = json!({ "port": port, "token": token, "pid": std::process::id(), "server": MARKER });
    let path = home.join("probe.json");
    let tmp = home.join("probe.json.tmp");
    std::fs::write(&tmp, serde_json::to_vec_pretty(&info).ok()?).ok()?;
    std::fs::rename(&tmp, &path).ok()?;
    Some(Probe { port })
}

/// Runs `f` on the UI thread with the window and waits for its answer (≤ 15 s).
fn on_ui(s: &Shared, f: impl FnOnce(&mut Window, &mut App, Reply) + Send + 'static) -> Response {
    let (tx, rx) = sync_channel(1);
    let reply = Reply(tx);
    if s.jobs.unbounded_send(Job { run: Box::new(f), reply }).is_err() {
        return Response::error(410, "la app se está cerrando");
    }
    rx.recv_timeout(Duration::from_secs(15))
        .unwrap_or_else(|_| Response::error(504, "la ventana no respondió en 15 s (¿no dibuja?)"))
}

/// Calls `f` once a frame has been drawn after now (GPUI runs next-frame callbacks before that
/// tick's draw: the second one runs after it).
fn after_frame(window: &mut Window, f: impl FnOnce(&mut Window, &mut App) + 'static) {
    window.refresh();
    window.on_next_frame(move |w, _| w.on_next_frame(f));
}

/// Calls `f` after a drawn frame where `done` holds, or after `frames` frames anyway.
fn after_frame_until(
    window: &mut Window,
    frames: u32,
    done: impl Fn(&Window) -> bool + 'static,
    f: impl FnOnce(&mut Window, &mut App, bool) + 'static,
) {
    after_frame(window, move |w, cx| {
        if done(w) {
            f(w, cx, true)
        } else if frames == 0 {
            f(w, cx, false)
        } else {
            after_frame_until(w, frames - 1, done, f)
        }
    });
}

fn handle_request(s: &Arc<Shared>, req: Request) -> Response {
    if !http::host_ok(req.host.as_deref(), s.port) {
        return Response::error(403, "solo 127.0.0.1");
    }
    if !http::token_ok(req.auth.as_deref(), &s.token) {
        return Response::error(401, "falta el token de probe.json");
    }
    let body = req.json();
    if let Ok(mut l) = s.last_request.lock() {
        *l = format!("{} {}", req.method, req.path);
    }
    match (req.method.as_str(), req.path.as_str()) {
        ("GET", "/tree") => on_ui(s, |window, _, reply| {
            after_frame(window, move |w, _| reply.send(Response::ok(tree(w))));
        }),
        ("GET", "/state") => {
            let fg = json!({
                "samples": s.foreground_samples.load(Ordering::Relaxed),
                "owned": s.foreground_owned.load(Ordering::Relaxed),
                "ours_now": win::foreground_is_ours(),
                "first_owned_during": s.owned_first_at.lock().ok().and_then(|f| f.clone()),
            });
            let problems = PROBLEMS.lock().map(|p| p.clone()).unwrap_or_default();
            let published = PUBLISHED.lock().ok().and_then(|p| p.clone()).map(Value::Object).unwrap_or(json!({}));
            on_ui(s, move |window, _, reply| {
                after_frame(window, move |w, _| {
                    let nodes = registry::snapshot(w);
                    let focused = nodes.iter().find(|n| n.focused).map(|n| n.id.to_string());
                    let dialogs: Vec<String> =
                        nodes.iter().filter(|n| n.role == Role::Dialog).map(|n| n.id.to_string()).collect();
                    reply.send(Response::ok(json!({
                        "window": window_json(w),
                        "focused": focused,
                        "dialogs": dialogs,
                        "problems": problems,
                        "foreground": fg,
                        "published": published,
                    })));
                });
            })
        }
        ("POST", "/action") => {
            let Some(name) = body.get("name").and_then(Value::as_str).map(str::to_string) else {
                return Response::error(400, "falta name");
            };
            let data = body.get("data").cloned().filter(|d| !d.is_null());
            on_ui(s, move |window, cx, reply| match cx.build_action(&name, data) {
                Ok(action) => {
                    window.dispatch_action(action, cx);
                    after_frame(window, move |_, _| reply.send(Response::ok(json!({ "ok": true }))));
                }
                Err(e) => reply.send(Response::error(404, format!("acción desconocida {name}: {e}"))),
            })
        }
        ("POST", "/invoke") => {
            let Some(id) = body.get("id").and_then(Value::as_str).map(str::to_string) else {
                return Response::error(400, "falta id");
            };
            // `hold` (ms, at most 2 s): the press is held that long, with the window drawing
            // meanwhile, before the release — a slow click, the user's (QA C960)
            let hold = body.get("hold").and_then(Value::as_u64).unwrap_or(0).min(2000);
            // `frame: false`: answer right after the click, without waiting for a drawn frame —
            // for a click that hides the window (the player's ⧉ opens the mini, QA C1000)
            let frame = body.get("frame").and_then(Value::as_bool) != Some(false);
            on_ui(s, move |window, cx, reply| {
                if registry::find(window, &id).is_none() {
                    return reply.send(Response::error(404, format!("no hay un nodo {id}")));
                }
                // below (or above) the fold of a scrolling area: the wheel brings it in first, as
                // the user would scroll to it (QA C263, C271)
                scroll_into_view(window, cx, id.clone(), 8, move |window, cx| {
                    let Some(n) = registry::find(window, &id) else {
                        return reply.send(Response::error(404, format!("no hay un nodo {id}")));
                    };
                    if !n.visible || !n.enabled {
                        return reply.send(Response::error(409, format!("{id} no se puede tocar (visible {}, habilitado {})", n.visible, n.enabled)));
                    }
                    let at = n.bounds.center();
                    if hold == 0 {
                        click_inside(window, cx, at);
                        if !frame {
                            return reply.send(Response::ok(json!({ "ok": true, "id": id })));
                        }
                        return after_frame(window, move |_, _| reply.send(Response::ok(json!({ "ok": true, "id": id }))));
                    }
                    press_inside(window, cx, at);
                    let until = std::time::Instant::now() + Duration::from_millis(hold);
                    hold_then(window, until, move |w, cx| {
                        release_inside(w, cx, at);
                        after_frame(w, move |_, _| reply.send(Response::ok(json!({ "ok": true, "id": id, "hold": hold }))));
                    });
                });
            })
        }
        ("POST", "/mouse") => {
            let kind = body.get("kind").and_then(Value::as_str).unwrap_or("click").to_string();
            let wheel = body.get("delta").and_then(Value::as_i64).unwrap_or(-120) as i32;
            let id = body.get("id").and_then(Value::as_str).map(str::to_string);
            let xy = (body.get("x").and_then(Value::as_f64), body.get("y").and_then(Value::as_f64));
            let hwnd = s.hwnd;
            on_ui(s, move |window, _, reply| {
                let (x, y) = match (&id, xy) {
                    (Some(id), _) => match registry::find(window, id) {
                        Some(n) => {
                            let c = n.bounds.center();
                            (f32::from(c.x) as f64, f32::from(c.y) as f64)
                        }
                        None => return reply.send(Response::error(404, format!("no hay un nodo {id}"))),
                    },
                    (None, (Some(x), Some(y))) => (x, y),
                    _ => return reply.send(Response::error(400, "falta id o x, y")),
                };
                let scale = window.scale_factor() as f64;
                let (px_x, px_y) = ((x * scale).round() as i32, (y * scale).round() as i32);
                match win::post_mouse(win::hwnd(hwnd), &kind, px_x, px_y, wheel) {
                    // the posted messages are handled before the next frames
                    Ok(()) => after_frame(window, move |w, _| {
                        after_frame(w, move |_, _| reply.send(Response::ok(json!({ "ok": true, "x": x, "y": y }))))
                    }),
                    Err(e) => reply.send(Response::error(400, e)),
                }
            })
        }
        ("POST", "/keys") => {
            let Some(keys) = body.get("keys").and_then(Value::as_str).map(str::to_string) else {
                return Response::error(400, "falta keys");
            };
            on_ui(s, move |window, cx, reply| {
                let mut handled = Vec::new();
                for k in keys.split_whitespace() {
                    let Ok(ks) = Keystroke::parse_with_os(k, OperatingSystem::Windows) else {
                        return reply.send(Response::error(400, format!("tecla inválida: {k}")));
                    };
                    handled.push(window.dispatch_keystroke(ks.clone(), cx));
                    window.dispatch_event(PlatformInput::KeyUp(KeyUpEvent { keystroke: ks }), cx);
                }
                after_frame(window, move |w, _| {
                    let focused = registry::snapshot(w).into_iter().find(|n| n.focused).map(|n| n.id.to_string());
                    reply.send(Response::ok(json!({ "ok": true, "handled": handled, "focused": focused })));
                });
            })
        }
        ("POST", "/resize") => {
            let (Some(w), Some(h)) = (body.get("w").and_then(Value::as_f64), body.get("h").and_then(Value::as_f64)) else {
                return Response::error(400, "faltan w, h");
            };
            let scale = on_ui(s, |window, _, reply| reply.send(Response::ok(json!(window.scale_factor()))));
            let scale: f64 = serde_json::from_slice(&scale.body).ok().and_then(|v: Value| v.as_f64()).unwrap_or(1.0);
            // from this thread: SetWindowPos sends WM_SIZE to the window at once, and GPUI must
            // not be in the middle of an update when it arrives (that's why GPUI's own resize
            // defers it too)
            win::resize_client(win::hwnd(s.hwnd), (w * scale).round() as i32, (h * scale).round() as i32);
            on_ui(s, move |window, _, reply| {
                let want = (w as f32, h as f32);
                after_frame_until(
                    window,
                    60,
                    move |win| {
                        let v = win.viewport_size();
                        (f32::from(v.width) - want.0).abs() < 1.5 && (f32::from(v.height) - want.1).abs() < 1.5
                    },
                    move |win, _, ok| {
                        let v = win.viewport_size();
                        let r = json!({ "ok": ok, "viewport": { "w": f32::from(v.width), "h": f32::from(v.height) } });
                        reply.send(if ok { Response::ok(r) } else { Response::json(409, &r) });
                    },
                );
            })
        }
        ("POST", "/dpi") => {
            // B13: another display scale for the captures (`{"dpi": 144}` = 150 %); then /resize
            let Some(dpi) = body.get("dpi").and_then(Value::as_u64).filter(|d| (48..=480).contains(d)) else {
                return Response::error(400, "falta dpi (48–480)");
            };
            let scale = on_ui(s, |window, _, reply| reply.send(Response::ok(json!(window.scale_factor()))));
            let scale: f64 = serde_json::from_slice(&scale.body).ok().and_then(|v: Value| v.as_f64()).unwrap_or(1.0);
            win::emulate_dpi(win::hwnd(s.hwnd), dpi as u32, scale);
            on_ui(s, move |window, _, reply| after_frame(window, move |w, _| reply.send(Response::ok(json!({ "ok": true, "scale": w.scale_factor() })))))
        }
        ("POST", "/window") => {
            // QA C1001: what Windows does to the window (minimize, restore, hide, show, maximize,
            // unmaximize, theme…), from this thread like /resize; then what the window has
            let Some(op) = body.get("op").and_then(Value::as_str).map(str::to_string) else {
                return Response::error(400, "falta op");
            };
            if op == "drop_accent" {
                // the accent gone the way DWM lets it go: set to none behind Bakin's back
                return on_ui(s, |window, _, reply| {
                    crate::window::drop_accent(window);
                    reply.send(Response::ok(json!({ "ok": true, "accent_now": crate::window::read_accent(window) })));
                });
            }
            // `state`: nothing done, only read back
            if op != "state" {
                if let Err(e) = win::window_op(win::hwnd(s.hwnd), &op) {
                    return Response::error(400, e);
                }
            }
            let h = s.hwnd;
            // a minimized or hidden window draws no frame: answer on the next task instead
            let (iconic, _, shown) = win::window_state(win::hwnd(h));
            on_ui(s, move |window, _, reply| {
                let answer = move |w: &mut Window| {
                    let (iconic, zoomed, shown) = win::window_state(win::hwnd(h));
                    let (n, last) = crate::window::accent_reapplied(w);
                    Response::ok(json!({
                        "ok": true,
                        "op": op,
                        "iconic": iconic,
                        "zoomed": zoomed,
                        "shown": shown,
                        "accent_now": crate::window::read_accent(w),
                        "reapplied": n,
                        "reapplied_after": last,
                    }))
                };
                if iconic || !shown {
                    reply.send(answer(window));
                } else {
                    after_frame(window, move |w, _| reply.send(answer(w)));
                }
            })
        }
        ("GET", "/cursor") => {
            // QA C1003: the pointer Windows shows over a node — our window's hit test there, then
            // its WM_SETCURSOR answer after a (posted) mouse move, read back on its own thread
            // a node's center (`id`), or a point in logical px (`x`, `y`: the window's edge)
            let id = req.param("id").map(str::to_string);
            let xy = (req.param("x").and_then(|v| v.parse::<f32>().ok()), req.param("y").and_then(|v| v.parse::<f32>().ok()));
            let h = s.hwnd;
            let at = on_ui(s, move |window, _, reply| {
                let (c, registered) = match (&id, xy) {
                    (Some(id), _) => {
                        let Some(n) = registry::find(window, id) else {
                            return reply.send(Response::error(404, format!("no hay un nodo {id}")));
                        };
                        if !n.visible {
                            return reply.send(Response::error(409, format!("{id} no se ve")));
                        }
                        (n.bounds.center(), n.cursor.map(|c| format!("{c:?}")))
                    }
                    (None, (Some(x), Some(y))) => (gpui::point(gpui::px(x), gpui::px(y)), None),
                    _ => return reply.send(Response::error(400, "falta id o x, y")),
                };
                let scale = window.scale_factor();
                let (x, y) = ((f32::from(c.x) * scale).round() as i32, (f32::from(c.y) * scale).round() as i32);
                if let Err(e) = win::post_mouse(win::hwnd(h), "move", x, y, 0) {
                    return reply.send(Response::error(400, e));
                }
                // the posted move is handled before the next frames; GPUI picks its pointer then
                after_frame(window, move |w, _| {
                    after_frame(w, move |_, _| reply.send(Response::ok(json!({ "x": x, "y": y, "registered": registered }))))
                });
            });
            if at.status != 200 {
                return at;
            }
            let v: Value = serde_json::from_slice(&at.body).unwrap_or(json!({}));
            let (x, y) = (v["x"].as_i64().unwrap_or(0) as i32, v["y"].as_i64().unwrap_or(0) as i32);
            let ht = win::hit_test(win::hwnd(h), x, y);
            let registered = v["registered"].clone();
            on_ui(s, move |_, _, reply| {
                let cursor = win::cursor_for_hit(win::hwnd(h), ht);
                // the mouse leaves again (nothing stays hovered for the next check)
                let _ = win::post_mouse(win::hwnd(h), "leave", 0, 0, 0);
                reply.send(Response::ok(json!({ "cursor": cursor, "hit": ht, "registered": registered })));
            })
        }
        ("GET", "/ring") => ring(s, req.param("id").map(str::to_string)),
        ("GET", "/screenshot") => screenshot(s, req.param("id").map(str::to_string), req.param("plain") == Some("1")),
        ("POST", "/engine") => {
            let method = body.get("method").and_then(Value::as_str).unwrap_or("").to_string();
            if !engine_methods().contains(&method) {
                return Response::error(403, format!("método no permitido: {method}"));
            }
            let params = body.get("params").cloned().unwrap_or(json!({}));
            match ENGINE.get() {
                Some(f) => match f(&method, params) {
                    Ok(v) => Response::ok(json!({ "result": v })),
                    Err(e) => Response::json(502, &json!({ "error": e })),
                },
                None => Response::error(503, "la ventana nativa todavía no tiene motor (llega con α3/α5)"),
            }
        }
        ("GET", "/metrics") => {
            let first_frame_ms = s.first_frame_ms;
            let uptime_ms = s.started.elapsed().as_secs_f64() * 1000.0;
            let clear = req.param("reset").is_some();
            let mut out = on_ui(s, move |window, _, reply| {
                let work = registry::frame_times(window, clear);
                QUIET.store(true, Ordering::Relaxed);
                let specs = window.gpu_specs();
                QUIET.store(false, Ordering::Relaxed);
                let gpu = specs.map(|g| {
                    json!({ "software": g.is_software_emulated, "device": g.device_name, "driver": g.driver_name, "info": g.driver_info })
                });
                reply.send(Response::ok(json!({
                    "first_frame_ms": first_frame_ms,
                    "frames": registry::frames(window),
                    // render → end of paint of the frames since the last `?reset` (windows that
                    // measure themselves: the main window), for `scroll_frame_p95_ms`
                    "frame_ms": {
                        "n": work.len(),
                        "p50": registry::percentile(&work, 50.0),
                        "p95": registry::percentile(&work, 95.0),
                        "max": work.iter().copied().fold(0.0f32, f32::max),
                    },
                    "gpu_specs": gpu,
                    "window": window_json(window),
                    "probe_uptime_ms": uptime_ms,
                })));
            });
            if out.status == 200 {
                let mut v: Value = serde_json::from_slice(&out.body).unwrap_or(json!({}));
                let tree = bakin_core::measure::sample_once();
                v["private_ws_mb"] = json!(tree.mb);
                v["processes"] = json!(tree.processes.iter().map(|(pid, n, mb)| json!({"pid": pid, "name": n, "mb": mb})).collect::<Vec<_>>());
                v["measure"] = bakin_core::measure::start_from_env().map(|m| m.to_json()).unwrap_or(Value::Null);
                out = Response::ok(v);
            }
            out
        }
        ("GET", "/leaks") => {
            // QA C1039: what the leak suite watches, read at once off the UI thread (committed
            // memory, the Task Manager's, GPU memory, handles, GDI and USER objects); C1044/C1048:
            // the telemetry's switch, how many calls passed it, its writer thread and its file
            let perf_file = bakin_core::paths::test_home().map(|h| bakin_core::perf::file(&h));
            let perf_meta = perf_file.as_ref().and_then(|f| std::fs::metadata(f).ok());
            let mut v = if req.param("only") == Some("perf") { json!({}) } else { bakin_core::measure::counters().to_json() };
            v["perf"] = json!({
                "enabled": bakin_core::perf::enabled(),
                "passed": bakin_core::perf::passed(),
                "writer_running": bakin_core::perf::writer_running(),
                "file_bytes": perf_meta.as_ref().map(|m| m.len()),
                "file_mtime_ms": perf_meta.and_then(|m| m.modified().ok()).and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_millis() as u64),
            });
            Response::ok(v)
        }
        ("POST", "/system") => {
            // the system layer (tray, shortcuts, start with Windows, updater: crate::system), on
            // the UI thread; a test copy's fakes answer, never Windows' (QA C352)
            let method = body.get("method").and_then(Value::as_str).unwrap_or("").to_string();
            let params = body.get("params").cloned().unwrap_or(json!({}));
            on_ui(s, move |_, cx, reply| match crate::system::call(&method, params, cx) {
                Ok(v) => reply.send(Response::ok(json!({ "result": v }))),
                Err(e) => reply.send(Response::json(422, &json!({ "error": e }))),
            })
        }
        ("POST", "/quit") => {
            s.quitting.store(true, Ordering::Relaxed);
            on_ui(s, |_, cx, reply| {
                reply.send(Response::ok(json!({ "ok": true })));
                bakin_core::measure::finish();
                bakin_core::perf::finish();
                cx.defer(|cx| cx.quit());
            })
        }
        _ => Response::error(404, format!("no existe {} {}", req.method, req.path)),
    }
}

/// A left click at `at` (logical px) dispatched inside GPUI, like layer 1's `simulate_click`.
/// Brings node `id` inside the area it's seen through (`Node::mask`: a scroll area, or the window)
/// with wheel steps over that area — what a user does to reach a button below the fold — then
/// calls `then`. A node already there, gone, or in an area that doesn't scroll (after `tries`
/// steps without moving) goes straight to `then`, which decides.
fn scroll_into_view(window: &mut Window, cx: &mut App, id: String, tries: u32, then: impl FnOnce(&mut Window, &mut App) + 'static) {
    let Some(n) = registry::find(window, &id) else { return then(window, cx) };
    let (b, m) = (n.bounds, n.mask);
    let screen = gpui::Bounds { origin: gpui::point(gpui::px(0.), gpui::px(0.)), size: window.viewport_size() };
    // only inside an area smaller than the window (a node off the window itself isn't scrolled to:
    // the wheel would land on whatever is in the middle), and only when its middle can't be clicked
    let inner = m != screen && m.size.height > gpui::px(0.);
    let edge = gpui::px(4.);
    let dy = if !inner || m.contains(&b.center()) {
        gpui::px(0.)
    } else if b.top() < m.top() || b.size.height > m.size.height {
        m.top() - b.top() + edge
    } else {
        m.bottom() - b.bottom() - edge
    };
    if tries == 0 || dy == gpui::px(0.) {
        return then(window, cx);
    }
    // the wheel over the area, on the node's column, near the edge it comes in from
    let y = if dy < gpui::px(0.) { m.bottom() - edge } else { m.top() + edge };
    let at = gpui::point(b.center().x.max(m.left() + edge).min(m.right() - edge), y);
    window.dispatch_event(PlatformInput::MouseMove(MouseMoveEvent { position: at, pressed_button: None, modifiers: Modifiers::default() }), cx);
    let wheel = gpui::ScrollEvent { position: at, delta: gpui::ScrollDelta::Pixels(gpui::point(gpui::px(0.), dy)), ..Default::default() };
    window.dispatch_event(PlatformInput::Scroll(wheel), cx);
    after_frame(window, move |w, cx| {
        // nothing moved: an area that doesn't scroll (or already at its end)
        let moved = registry::find(w, &id).is_some_and(|n2| n2.bounds.origin != b.origin);
        scroll_into_view(w, cx, id, if moved { tries - 1 } else { 0 }, then)
    });
}

fn click_inside(window: &mut Window, cx: &mut App, at: gpui::Point<gpui::Pixels>) {
    press_inside(window, cx, at);
    release_inside(window, cx, at);
}

fn press_inside(window: &mut Window, cx: &mut App, at: gpui::Point<gpui::Pixels>) {
    let modifiers = Modifiers::default();
    window.dispatch_event(PlatformInput::MouseMove(MouseMoveEvent { position: at, pressed_button: None, modifiers }), cx);
    window.dispatch_event(
        PlatformInput::MouseDown(MouseDownEvent { button: MouseButton::Left, position: at, modifiers, click_count: 1, first_mouse: false }),
        cx,
    );
}

fn release_inside(window: &mut Window, cx: &mut App, at: gpui::Point<gpui::Pixels>) {
    let modifiers = Modifiers::default();
    window.dispatch_event(
        PlatformInput::MouseUp(MouseUpEvent { button: MouseButton::Left, position: at, modifiers, click_count: 1 }),
        cx,
    );
}

/// Frames drawn until `until` (at least one), then `f`.
fn hold_then(window: &mut Window, until: std::time::Instant, f: impl FnOnce(&mut Window, &mut App) + 'static) {
    after_frame(window, move |w, cx| {
        if std::time::Instant::now() >= until {
            f(w, cx)
        } else {
            hold_then(w, until, f)
        }
    });
}

thread_local! {
    /// The node `/ring` took the focus from for a frame, given back right after.
    static REFOCUS: std::cell::RefCell<Option<gpui::FocusHandle>> = const { std::cell::RefCell::new(None) };
}

/// `GET /ring?id=` (QA C182): does the focused node show a focus ring? The area around it (4 px
/// more on each side) is captured as it is (focused, last input the keyboard: `:focus-visible`),
/// then once more after a synthetic pointer move *inside GPUI* far outside the window (the
/// focus stays, only `:focus-visible` goes away; no OS message, the real mouse never moves). The
/// pixels that changed are the ring. The next Tab brings the keyboard modality back.
fn ring(s: &Arc<Shared>, id: Option<String>) -> Response {
    let h = win::hwnd(s.hwnd);
    if !win::is_visible(h) {
        return Response::error(409, "la ventana no está a la vista");
    }
    let Some(id) = id else { return Response::error(400, "falta id") };
    let id2 = id.clone();
    let area = on_ui(s, move |window, _, reply| {
        after_frame(window, move |w, _| {
            let scale = w.scale_factor() as f64;
            let Some(n) = registry::find(w, &id2) else { return reply.send(Response::error(404, format!("no hay un nodo {id2}"))) };
            let b = n.bounds;
            let pad = 4.0;
            reply.send(Response::ok(json!({
                "x": ((f32::from(b.origin.x) as f64 - pad) * scale).max(0.0), "y": ((f32::from(b.origin.y) as f64 - pad) * scale).max(0.0),
                "w": (f32::from(b.size.width) as f64 + 2.0 * pad) * scale, "h": (f32::from(b.size.height) as f64 + 2.0 * pad) * scale,
                "focused": n.focused, "visible": n.visible, "keyboard": w.last_input_was_keyboard(),
            })));
        });
    });
    if area.status != 200 {
        return area;
    }
    let a: Value = serde_json::from_slice(&area.body).unwrap_or(Value::Null);
    let n = |k: &str| a.get(k).and_then(Value::as_f64).unwrap_or(0.0).max(0.0).round() as u32;
    let (x, y, w, hh) = (n("x"), n("y"), n("w"), n("h"));
    let count = |a: &win::Capture, b: &win::Capture| {
        a.rgba.as_chunks::<4>().0.iter().zip(b.rgba.as_chunks::<4>().0).filter(|(p, q)| (0..3).any(|k| p[k].abs_diff(q[k]) > 40)).count()
    };
    // what DirectComposition shows can be a frame or more behind what GPUI drew, more so on a busy
    // PC, and a control can still be fading in: capture until two captures in a row agree
    let settled = || {
        std::thread::sleep(Duration::from_millis(40));
        let mut last = win::print_client(h, win::PW_RENDERFULLCONTENT).crop(x, y, w, hh);
        for _ in 0..12 {
            std::thread::sleep(Duration::from_millis(30));
            let now = win::print_client(h, win::PW_RENDERFULLCONTENT).crop(x, y, w, hh);
            let same = count(&last, &now) == 0;
            last = now;
            if same {
                break;
            }
        }
        last
    };
    let with = settled();
    on_ui(s, |window, cx, reply| {
        let far = gpui::point(gpui::px(-10_000.), gpui::px(-10_000.));
        window.dispatch_event(PlatformInput::MouseMove(MouseMoveEvent { position: far, pressed_button: None, modifiers: Modifiers::default() }), cx);
        after_frame(window, move |_, _| reply.send(Response::ok(Value::Null)));
    });
    let without = settled();
    let mut changed = count(&with, &without);
    if changed < 12 {
        // a text field keeps its ring whatever the last input was (`:focus` on an input): take
        // the focus away for one frame, capture, and give it back
        let back = id.clone();
        on_ui(s, move |window, cx, reply| {
            let f = registry::find(window, &back).and_then(|n| n.focus);
            window.blur(cx);
            after_frame(window, move |_, _| reply.send(Response::ok(Value::Null)));
            REFOCUS.with(|r| *r.borrow_mut() = f);
        });
        let blurred = settled();
        on_ui(s, |window, cx, reply| {
            if let Some(f) = REFOCUS.with(|r| r.borrow_mut().take()) {
                f.focus(window, cx);
            }
            after_frame(window, move |_, _| reply.send(Response::ok(Value::Null)));
        });
        changed = count(&with, &blurred);
    }
    Response::ok(json!({
        "id": id, "changed": changed, "area": with.w * with.h,
        "focused": a.get("focused"), "visible": a.get("visible"), "keyboard": a.get("keyboard"),
    }))
}

fn screenshot(s: &Arc<Shared>, id: Option<String>, plain: bool) -> Response {
    let h = win::hwnd(s.hwnd);
    if !win::is_visible(h) {
        return Response::error(409, "la ventana no está a la vista");
    }
    // the node's bounds (and a drawn frame) first, on the UI thread
    let crop = on_ui(s, move |window, _, reply| {
        after_frame(window, move |w, _| {
            let scale = w.scale_factor() as f64;
            let r = match &id {
                Some(id) => match registry::find(w, id) {
                    Some(n) => {
                        let b = n.bounds;
                        json!({ "x": f32::from(b.origin.x) as f64 * scale, "y": f32::from(b.origin.y) as f64 * scale,
                                "w": f32::from(b.size.width) as f64 * scale, "h": f32::from(b.size.height) as f64 * scale })
                    }
                    None => return reply.send(Response::error(404, format!("no hay un nodo {id}"))),
                },
                None => Value::Null,
            };
            reply.send(Response::ok(r));
        });
    });
    if crop.status != 200 {
        return crop;
    }
    let crop: Value = serde_json::from_slice(&crop.body).unwrap_or(Value::Null);
    let t0 = Instant::now();
    let flags = if plain { 0 } else { win::PW_RENDERFULLCONTENT };
    let mut cap = win::print_client(h, flags);
    // all black right after a resize or a show: once more after the next drawn frame
    if !plain && cap.lit() < 0.01 {
        on_ui(s, |window, _, reply| after_frame(window, move |_, _| reply.send(Response::ok(Value::Null))));
        cap = win::print_client(h, flags);
    }
    if let Some(c) = crop.as_object() {
        let n = |k: &str| c.get(k).and_then(Value::as_f64).unwrap_or(0.0).max(0.0).round() as u32;
        cap = cap.crop(n("x"), n("y"), n("w"), n("h"));
    }
    let ms = t0.elapsed().as_secs_f64() * 1000.0;
    let headers = vec![
        ("X-Lit".to_string(), format!("{:.4}", cap.lit())),
        ("X-Method".to_string(), if plain { "PrintWindow(0)" } else { "PrintWindow(PW_RENDERFULLCONTENT)" }.to_string()),
        ("X-Printed".to_string(), cap.printed.to_string()),
        ("X-Size".to_string(), format!("{}x{}", cap.w, cap.h)),
        ("X-Ms".to_string(), format!("{ms:.1}")),
    ];
    Response::png(cap.png(), headers)
}

fn window_json(w: &Window) -> Value {
    let v = w.viewport_size();
    let b = w.bounds();
    json!({
        "viewport": { "w": f32::from(v.width), "h": f32::from(v.height) },
        "bounds": { "x": f32::from(b.origin.x), "y": f32::from(b.origin.y), "w": f32::from(b.size.width), "h": f32::from(b.size.height) },
        "scale": w.scale_factor(),
        "active": w.is_window_active(),
        "frames": registry::frames(w),
    })
}

fn node_json(n: &Node, scale: f32) -> Value {
    let b = n.bounds;
    let (x, y, w, h) = (f32::from(b.origin.x), f32::from(b.origin.y), f32::from(b.size.width), f32::from(b.size.height));
    json!({
        "id": n.id.as_ref(),
        "role": format!("{:?}", n.role).to_lowercase(),
        "interactive": n.role.interactive(),
        "label": n.label.as_ref().map(|s| s.to_string()),
        "text": n.text.as_ref().map(|s| s.to_string()),
        "bounds": { "x": x, "y": y, "w": w, "h": h },
        "bounds_px": { "x": (x * scale).round(), "y": (y * scale).round(), "w": (w * scale).round(), "h": (h * scale).round() },
        "visible": n.visible,
        "enabled": n.enabled,
        "focused": n.focused,
        "clipped": n.clipped,
        "cursor": n.cursor.map(|c| format!("{c:?}")),
        "tab_index": n.tab_index,
        "checked": n.checked,
    })
}

fn tree(w: &Window) -> Value {
    let scale = w.scale_factor();
    let nodes: Vec<Value> = registry::snapshot(w).iter().map(|n| node_json(n, scale)).collect();
    json!({ "window": window_json(w), "nodes": nodes })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_engine_list_is_the_shells() {
        let m = engine_methods();
        assert!(m.len() > 100, "{}", m.len());
        for name in ["media_settings", "library_overview", "music_tracks"] {
            assert!(m.iter().any(|x| x == name), "{name}");
        }
        assert!(!m.iter().any(|x| x == "set_game_mode"), "never more than the shell allows");
        assert!(m.iter().all(|x| x.chars().all(|c| c.is_ascii_lowercase() || c == '_')), "{m:?}");
    }

    #[test]
    fn the_probe_needs_a_test_copy_and_the_flag() {
        // read-only: this process's environment decides; both are needed
        let home = std::env::var_os("BAKIN_HOME").is_some_and(|v| !v.is_empty());
        let flag = std::env::var("BAKIN_PROBE").is_ok_and(|v| v == "1");
        assert_eq!(enabled(), home && flag);
    }

    #[test]
    fn the_marker_lives_only_in_probe_code() {
        // the release check greps the exe for the marker's prefix: it must appear in no source
        // file outside this (cfg-gated) module
        let prefix = &MARKER[..MARKER.len() - 1];
        let desktop = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_path_buf();
        let probe_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src").join("probe");
        for dir in ["gui", "app", "core", "media"] {
            for file in crate::registry::tests_support::rust_files(&desktop.join(dir)) {
                if file.starts_with(&probe_dir) {
                    continue;
                }
                let text = std::fs::read_to_string(&file).unwrap();
                assert!(!text.contains(prefix), "{} names {prefix}", file.display());
            }
        }
    }
}
