//! β part 2 inside the main binary (PLAN-1.0 β B1/B2, α7 P6/P10): what the tray items used to
//! answer with «llega en una etapa próxima».
//!
//! * **The wallpaper rotation** ([`bakin_core::rotation`]): a tick every 30 s off the window's
//!   thread, «Siguiente fondo» / «Pausar» from the tray, Configuración › Fondos (it writes
//!   `wallpapers.json`, then `wallpaper_sync` shows a monitor's first photo at once), «Volver al
//!   anterior». A background put from Windows stops that monitor's rotation and says so once.
//!   A test copy never sets a wallpaper (`wallpaper-dry.json` under BAKIN_HOME).
//! * **The mini** with the main window's player (no second player, no second process): the tray's
//!   «Modo mínimo», the «mini» and «gaming» shortcuts, «Salir del modo gaming»; ⤢ brings the
//!   window back, «Cerrar y seguir en la bandeja» leaves only the tray.
//! * **Windows' notifications with Bakin's AUMID**: told in the window when the user is looking
//!   at it, as a toast when not (and only with «Avisos de Windows» on). A test copy writes them
//!   to `notifications.jsonl` and never registers the AUMID (`aumid.json` says what it would).
//! * **P10**: the updater's status for the top bar's pill and its dialog (`update` info),
//!   Novedades after an update, and the extension's host (`extension_status` /
//!   `extension_register`; a test copy writes a fake, never the registry).

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use bakin_core::i18n::tr;
use bakin_core::rotation::{Advance, MetaRef, Rgb, Rotation};
use bakin_ui::main_window::{Lyrics, Playback};
use bakin_ui::mini::{Command, HostEvent, MiniView, NowPlaying, Port, Song};
use futures::channel::mpsc::{unbounded, UnboundedSender};
use gpui::{App, AppContext as _, Entity, WindowHandle};
use serde_json::{json, Value};

use super::{hwnd_shown, Me, Sys};
use crate::covers::CoverKeys;
use crate::update::{Phase, VERSION};

/// The part of the layer this file adds.
pub(super) struct Beta2 {
    rot: Arc<Rotation>,
    /// a turn is running (the timer doesn't stack turns behind a slow folder walk)
    turning: Cell<bool>,
    mini: RefCell<Option<(WindowHandle<MiniView>, Entity<MiniView>)>>,
    /// the open mini's wake-up (the player's watcher is added once and outlives minis)
    mini_wake: Arc<Mutex<Option<UnboundedSender<()>>>>,
    watching: Cell<bool>,
    covers: Option<Arc<CoverKeys>>,
    /// the update version a notification was shown for (once per version)
    told_update: RefCell<Option<String>>,
    pub(super) updated_from: Option<String>,
}

impl Beta2 {
    pub(super) fn new(data_dir: &std::path::Path, covers: Option<Arc<CoverKeys>>, updated_from: Option<String>) -> Beta2 {
        Beta2 {
            rot: Arc::new(Rotation::new(data_dir)),
            turning: Cell::new(false),
            mini: RefCell::new(None),
            mini_wake: Arc::default(),
            watching: Cell::new(false),
            covers,
            told_update: RefCell::new(None),
            updated_from,
        }
    }
}

fn me(cx: &App) -> Option<Rc<Sys>> {
    cx.try_global::<Me>().map(|m| m.0.clone())
}

/// Bakin's own window is the one in front.
fn ours_in_front() -> bool {
    #[cfg(windows)]
    // SAFETY: plain queries
    unsafe {
        use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};
        let mut pid = 0u32;
        GetWindowThreadProcessId(GetForegroundWindow(), Some(&mut pid));
        return pid == std::process::id();
    }
    #[allow(unreachable_code)]
    false
}

/// The average colour of a song's cover (the cache, or its tags), for «Que siga la portada».
fn cover_rgb(data_dir: &std::path::Path, path: &str) -> Option<Rgb> {
    let bytes = bakin_media::covers::cached_in(data_dir, path).or_else(|| bakin_core::thumbs::cover(std::path::Path::new(path)))?;
    let px = image::load_from_memory(&bytes).ok()?.thumbnail(1, 1).to_rgb8();
    let p = px.get_pixel(0, 0);
    Some((p[0], p[1], p[2]))
}

impl Sys {
    /// Starts this part: the rotation's timer, the AUMID and the extension's host, the update's
    /// info for the window.
    pub(super) fn beta2_start(self: &Rc<Self>, cx: &mut App) {
        let s = self.clone();
        cx.spawn(async move |cx| loop {
            let _ = cx.update(|cx| s.rotation_turn(None, false, cx));
            cx.background_executor().timer(Duration::from_secs(30)).await;
        })
        .detach();
        // introductions to Windows, off the window's thread: only the installed Bakin writes the
        // registry; a test copy (or a build in target/) writes what it would (aumid.json,
        // native-host/registered.json)
        let (data, exe) = (self.data_dir.clone(), self.exe.clone());
        std::thread::spawn(move || {
            let real = bakin_core::notify::installed(&exe);
            let _ = bakin_core::notify::register_aumid(&data, include_bytes!("../../../assets/brand/icons/128x128.png"), real);
            if real {
                let _ = crate::links::nmhost::register(&data, &exe, true);
            }
        });
        self.push_update_info(cx);
    }

    // ------------------------------------------------------------------ the rotation

    fn library_metas(&self, cx: &App) -> Vec<MetaRef> {
        let Some(v) = self.view().and_then(|v| v.upgrade()) else { return Vec::new() };
        v.read(cx)
            .library
            .collections()
            .into_iter()
            .filter(|c| !c.music && c.exists)
            .map(|c| MetaRef { root: c.path.to_string(), meta: bakin_core::meta::meta_path(&c.id, std::path::Path::new(c.path.as_ref()), &self.data_dir).display().to_string() })
            .collect()
    }

    /// The song playing now (its path), for the cover's colour.
    fn playing_path(&self, cx: &App) -> Option<String> {
        let v = self.view()?.upgrade()?;
        let st = v.read(cx).playback.state();
        st.playing.then(|| st.track.map(|t| t.path.to_string())).flatten().filter(|p| !p.is_empty())
    }

    /// One turn of the rotation off the window's thread: the monitors whose time came (or
    /// `only` / all rotating ones when `force`), after showing the first photo of a monitor just
    /// turned on.
    pub(super) fn rotation_turn(self: &Rc<Self>, only: Option<String>, force: bool, cx: &mut App) {
        if self.b2.turning.replace(true) && !force {
            return;
        }
        self.b2.rot.set_library(self.library_metas(cx));
        let playing = self.playing_path(cx);
        let (rot, data) = (self.b2.rot.clone(), self.data_dir.clone());
        let task = cx.background_executor().spawn(async move {
            let cover = playing.and_then(|p| cover_rgb(&data, &p));
            let mut out = rot.sync(cover);
            let next = rot.advance(only.as_deref(), force, cover);
            match (&mut out, next) {
                (Ok(a), Ok(b)) => {
                    a.changed.extend(b.changed);
                    a.stopped.extend(b.stopped);
                }
                (Ok(_), Err(e)) => out = Err(e),
                _ => {}
            }
            (out, rot.status(), rot.summary())
        });
        let s = self.clone();
        cx.spawn(async move |cx| {
            let r = task.await;
            let _ = cx.update(|cx| s.rotation_done(r, cx));
        })
        .detach();
    }

    fn rotation_done(&self, (res, mut status, (rotating, paused)): (Result<Advance, String>, Value, (bool, bool)), cx: &mut App) {
        self.b2.turning.set(false);
        if let Some(t) = self.tray.borrow_mut().as_mut() {
            t.set_rotation(rotating, paused);
        }
        match &res {
            Ok(a) => {
                for (_, n) in &a.stopped {
                    let text = tr("Pusiste otro fondo en el monitor {n} desde Windows: Bakin dejó de rotar ese monitor para no pisarlo. Para volver a rotarlo: Configuración › Fondos de pantalla.").replace("{n}", &n.to_string());
                    self.tell(&tr("Rotación de fondos"), &text, cx);
                }
                status["last"] = json!({ "changed": a.changed, "stopped": a.stopped.iter().map(|s| &s.0).collect::<Vec<_>>() });
            }
            Err(e) => status["error"] = json!(e),
        }
        #[cfg(feature = "probe")]
        bakin_ui::probe::publish("rotation", status.clone());
        bakin_ui::system::set_info("rotation", status, cx);
    }

    fn rotation_status_sync(&self) -> Value {
        self.b2.rot.status()
    }

    // ------------------------------------------------------------------ notifications

    /// Something to tell while the user may not be looking: in the window when it's in front,
    /// else a Windows notification («Avisos de Windows» on) and a line when the window is next
    /// shown.
    pub(super) fn tell(&self, title: &str, text: &str, cx: &mut App) {
        if hwnd_shown(self.hwnd.get()) && ours_in_front() {
            self.toast(text.to_string(), cx);
            return;
        }
        if bakin_core::notify::wanted(&self.data_dir) {
            let _ = bakin_core::notify::show(&self.data_dir, title, text);
        }
        self.notices.borrow_mut().push(text.to_string());
    }

    /// The updater's status for the window (the pill, its dialog), and a notification once per
    /// version when one is ready while the user is elsewhere.
    pub(super) fn push_update_info(&self, cx: &mut App) {
        let st = self.upd.status_json(self.music_playing(cx), self.busy());
        bakin_ui::system::set_info("update", st, cx);
        if let Phase::Ready { version, .. } = self.upd.phase() {
            let told = self.b2.told_update.borrow().clone();
            if told.as_deref() != Some(version.as_str()) {
                *self.b2.told_update.borrow_mut() = Some(version.clone());
                if !(hwnd_shown(self.hwnd.get()) && ours_in_front()) && bakin_core::notify::wanted(&self.data_dir) {
                    let body = tr("Bakin {v} está lista para instalarse: se instala cuando la elijas (en la bandeja o arriba en la ventana).").replace("{v}", &version);
                    let _ = bakin_core::notify::show(&self.data_dir, &tr("Actualización de Bakin"), &body);
                }
            }
        }
    }

    /// After the window opened: Novedades once after an update (or after a new version came by
    /// the installer), never on a first run.
    pub(super) fn news_after_start(&self, cx: &mut App) {
        let Some(v) = self.view().and_then(|v| v.upgrade()) else { return };
        let from = self.b2.updated_from.clone();
        v.update(cx, |m, cx| m.news_after_start(VERSION, from.as_deref(), cx));
    }

    // ------------------------------------------------------------------ the mini

    /// «Modo mínimo»: the mini with the window's player; the big window goes to the tray.
    pub(super) fn open_mini(&self, cx: &mut App) -> bool {
        let cur = self.b2.mini.borrow().clone();
        if let Some((h, _)) = cur {
            if h.update(cx, |_, _, _| ()).is_ok() {
                return true;
            }
        }
        let Some(view) = self.view().and_then(|v| v.upgrade()) else { return false };
        let playback = view.read(cx).playback.clone();
        if !self.b2.watching.replace(true) {
            let wake = self.b2.mini_wake.clone();
            playback.watch(Box::new(move || {
                if let Some(tx) = wake.lock().ok().and_then(|w| w.clone()) {
                    let _ = tx.unbounded_send(());
                }
            }));
        }
        let (tx, rx) = unbounded::<()>();
        *self.b2.mini_wake.lock().unwrap() = Some(tx);
        let port: Rc<dyn Port> = Rc::new(PlaybackPort { pb: playback, covers: self.b2.covers.clone(), lyrics: RefCell::new((String::new(), None)) });
        let options = crate::mini::window_options(&self.data_dir, None, cx);
        let data_dir = self.data_dir.clone();
        let mut built = None;
        let Ok(handle) = cx.open_window(options, |window, cx| {
            let v = cx.new(|cx| MiniView::new(port, rx, data_dir, window, cx).on_host(on_host));
            built = Some(v.clone());
            v
        }) else {
            return false;
        };
        let Some(v) = built else { return false };
        *self.b2.mini.borrow_mut() = Some((handle, v));
        if let Some((h, _)) = self.main.borrow().clone() {
            let _ = h.update(cx, |_, window, cx| bakin_ui::shell::close_to_tray(window, cx));
        }
        #[cfg(feature = "probe")]
        bakin_ui::probe::publish("mini_main", json!({ "open": true }));
        true
    }

    fn close_mini(&self, window: &mut gpui::Window, cx: &mut App) {
        if let Some(t) = self.tray.borrow_mut().as_mut() {
            t.set_mouse(false);
        }
        window.remove_window();
        *self.b2.mini.borrow_mut() = None;
        *self.b2.mini_wake.lock().unwrap() = None;
        #[cfg(feature = "probe")]
        bakin_ui::probe::publish("mini_main", json!({ "open": false }));
        let _ = cx;
    }

    /// The «mini» shortcut: opens it, or (open) goes back to the window.
    pub(super) fn toggle_mini(&self, cx: &mut App) {
        let cur = self.b2.mini.borrow_mut().take();
        if let Some((h, v)) = cur {
            // the same as ⤢, from outside the mini (never inside its own update)
            v.read(cx).flush();
            if h.update(cx, |_, window, _| window.remove_window()).is_ok() {
                *self.b2.mini_wake.lock().unwrap() = None;
                if let Some(t) = self.tray.borrow_mut().as_mut() {
                    t.set_mouse(false);
                }
                #[cfg(feature = "probe")]
                bakin_ui::probe::publish("mini_main", json!({ "open": false }));
                self.show_main(None, cx);
                return;
            }
        }
        self.open_mini(cx);
    }

    /// The «gaming» shortcut: the mini on top with clicks passing through (the question the first
    /// time); pressed again, the clicks come back.
    pub(super) fn toggle_gaming(&self, cx: &mut App) {
        if !self.open_mini(cx) {
            return;
        }
        // the mini's window handle is its view already: updating the view again from inside it
        // was a second lease of the same entity, and Bakin ended on the spot («cannot update
        // MiniView while it is already being updated», QA C1016) — every press of Ctrl+Shift+G
        let cur = self.b2.mini.borrow().clone();
        if let Some((h, _)) = cur {
            let _ = h.update(cx, |m, window, cx| if m.through() { m.set_through(false, window, cx) } else { m.gaming(window, cx) });
        }
    }

    /// The tray's «Salir del modo gaming».
    pub(super) fn mini_mouse_back(&self, cx: &mut App) {
        let cur = self.b2.mini.borrow().clone();
        if let Some((h, _)) = cur {
            let _ = h.update(cx, |m, window, cx| m.set_through(false, window, cx));
        }
    }

    // ------------------------------------------------------------------ calls

    /// This part's methods of `bakin_ui::system::call`; None: not one of them.
    pub(super) fn beta2_call(&self, method: &str, p: &Value, cx: &mut App) -> Option<Result<Value, String>> {
        let key = p.get("key").and_then(Value::as_str).map(str::to_string);
        let wait = p.get("wait").and_then(Value::as_bool) == Some(true);
        let rot = self.b2.rot.clone();
        Some(match method {
            "wallpaper_rotation_get" => Ok(self.rotation_status_sync()),
            // «Siguiente fondo» (one monitor or all); `wait`: on this thread (the smoke)
            "wallpaper_next" | "wallpaper_sync" => {
                let force = method == "wallpaper_next";
                if wait {
                    self.b2.rot.set_library(self.library_metas(cx));
                    let r = if force { rot.advance(key.as_deref(), true, None) } else { rot.sync(None).and_then(|mut a| rot.advance(None, false, None).map(|b| { a.changed.extend(b.changed); a.stopped.extend(b.stopped); a })) };
                    let out = r.as_ref().map(|a| json!({ "changed": a.changed, "stopped": a.stopped.iter().map(|s| &s.0).collect::<Vec<_>>() })).map_err(Clone::clone);
                    let st = rot.status();
                    let summary = rot.summary();
                    self.rotation_done((r, st, summary), cx);
                    out
                } else {
                    match me(cx) {
                        Some(s) => {
                            // after this update: the caller may be the window itself (Configuración)
                            cx.defer(move |cx| s.rotation_turn(key, force, cx));
                            Ok(json!({ "started": true }))
                        }
                        None => Err("sin capa de sistema".into()),
                    }
                }
            }
            "wallpaper_back" => {
                let k = key.unwrap_or_default();
                let r = rot.back(&k).map(|p| json!({ "path": p }));
                let st = rot.status();
                let summary = rot.summary();
                self.rotation_done((Ok(Advance::default()), st, summary), cx);
                r
            }
            "wallpaper_pause" => {
                let paused = p.get("paused").and_then(Value::as_bool).unwrap_or(!rot.summary().1);
                let r = rot.set_paused(paused).map(|_| json!({ "paused": paused }));
                let st = rot.status();
                let summary = rot.summary();
                self.rotation_done((Ok(Advance::default()), st, summary), cx);
                r
            }
            "mini_open" => {
                cx.defer(|cx| {
                    if let Some(s) = me(cx) {
                        s.open_mini(cx);
                    }
                });
                Ok(json!({ "opening": true }))
            }
            // the smoke presses the mini's own controls (⤢ = `Expand`): the probe drives the main
            // window only, so this dispatches the mini's action inside the mini's window
            #[cfg(feature = "probe")]
            "mini_action" => {
                let name = format!("mini::{}", p.get("name").and_then(Value::as_str).unwrap_or(""));
                let Some((h, _)) = self.b2.mini.borrow().clone() else { return Some(Err("el mini no está abierto".into())) };
                let action = match cx.build_action(&name, None) {
                    Ok(a) => a,
                    Err(e) => return Some(Err(format!("{name}: {e}"))),
                };
                cx.defer(move |cx| {
                    let _ = h.update(cx, |_, window, cx| window.dispatch_action(action, cx));
                });
                Ok(json!({ "ok": true }))
            }
            "mini_state" => {
                let cur = self.b2.mini.borrow().clone();
                let through = cur.as_ref().and_then(|(h, _)| h.update(cx, |m, _, _| m.through()).ok());
                let open = through.is_some();
                // the mini only ever plays through the window's player (PlaybackPort): no second one
                Ok(json!({ "open": open, "through": through.unwrap_or(false), "window_shown": hwnd_shown(self.hwnd.get()), "playback": if open { "window" } else { "" } }))
            }
            "extension_status" => {
                let mut v = crate::links::nmhost::status(&self.data_dir, &self.exe);
                v["installed"] = json!(bakin_core::notify::installed(&self.exe));
                v["test_copy"] = json!(bakin_core::hotkeys::is_test_copy());
                Ok(v)
            }
            // «Usar este Bakin para la extensión»: the user asked; a test copy writes its fake
            "extension_register" => crate::links::nmhost::register(&self.data_dir, &self.exe, !bakin_core::hotkeys::is_test_copy()).map(|mut v| {
                v["status"] = crate::links::nmhost::status(&self.data_dir, &self.exe);
                v
            }),
            "aumid" => Ok(std::fs::read(self.data_dir.join("aumid.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or(json!({ "real": !bakin_core::hotkeys::is_test_copy() }))),
            // a notification the way the layer tells one (the smoke: with the window hidden it
            // must land in notifications.jsonl, never on the screen)
            "tell" => {
                let text = p.get("text").and_then(Value::as_str).unwrap_or("").to_string();
                self.tell("Bakin", &text, cx);
                Ok(json!({ "ok": true }))
            }
            _ => return None,
        })
    }
}

/// What the mini asks of the main binary.
fn on_host(e: HostEvent, window: &mut gpui::Window, cx: &mut App) {
    let Some(s) = me(cx) else { return };
    match e {
        HostEvent::Expand => {
            s.close_mini(window, cx);
            let s2 = s.clone();
            cx.defer(move |cx| s2.show_main(None, cx));
        }
        HostEvent::CloseToTray => s.close_mini(window, cx),
        HostEvent::Through(on) => {
            if let Some(t) = s.tray.borrow_mut().as_mut() {
                t.set_mouse(on);
            }
        }
    }
}

// ------------------------------------------------------------------ the window's player, for the mini

struct PlaybackPort {
    pb: Arc<dyn Playback>,
    covers: Option<Arc<CoverKeys>>,
    /// the song whose lyrics are loaded, and them
    lyrics: RefCell<(String, Option<Lyrics>)>,
}

impl Port for PlaybackPort {
    fn now(&self) -> NowPlaying {
        let s = self.pb.state();
        let song = s.track.as_ref().map(|t| Song {
            id: t.id.clone(),
            title: if t.title.trim().is_empty() { t.name.clone() } else { t.title.clone() },
            artist: t.artist.clone(),
            album: t.album.clone(),
            cover: self.covers.as_ref().map(|c| c.key_for(&t.id, &t.path).into()),
        });
        let lyric = s.track.as_ref().and_then(|t| {
            let mut l = self.lyrics.borrow_mut();
            if l.0 != t.id.as_ref() {
                *l = (t.id.to_string(), self.pb.lyrics(&t.id, &t.path));
            }
            match &l.1 {
                Some(Lyrics::Synced(lines)) => lines.iter().rev().find(|(at, _)| *at <= s.time).map(|(_, text)| text.clone()),
                _ => None,
            }
        });
        NowPlaying { song, playing: s.playing, time: s.time, duration: s.duration, volume: s.volume, lyric }
    }

    fn send(&self, cmd: Command) {
        let c = match cmd {
            Command::Toggle => json!({ "cmd": "toggle" }),
            Command::SkipSecs(s) => json!({ "cmd": "skip_secs", "secs": s }),
            Command::Prev => json!({ "cmd": "prev" }),
            Command::Next => json!({ "cmd": "next" }),
            Command::Seek(t) => json!({ "cmd": "seek", "time": t }),
            Command::Volume(v) => json!({ "cmd": "set", "volume": v }),
        };
        self.pb.post(c);
    }
}
