//! What replaces Tauri and WebView2 at the system level for the main window (PLAN-1.0 β B2):
//! the tray, the global shortcuts, «Iniciar con Windows» and the updater, behind
//! `bakin_ui::system` (the screens and the probe call it by method name).
//!
//! What the user wants from each, and where Bakin must not limit them without saying so:
//! * **The tray**: Bakin there with the window closed (music, downloads), back in one click,
//!   gone when it quits. Every item does what it says or says why not yet.
//! * **Shortcuts**: work with a game in front; one another program holds is kept and warned
//!   about at start (a line in the window and the tray's tooltip), never silently dead.
//! * **Start with Windows**: quiet (`--background`: the tray, no window); if Task Manager turned it
//!   off or Bakin moved, the switch says so instead of lying.
//! * **Updates**: by themselves in the background, installed only on an OK; never cutting a
//!   download, and asking before cutting the music.
//!
//! A test copy (`BAKIN_HOME`) gets fakes for everything that would touch the user's Windows: the
//! shortcuts ([`bakin_core::hotkeys::pick`]), the Run key ([`bakin_core::autolaunch::store`]), the
//! feed ([`bakin_core::update::source`]); notifications aren't shown by this layer at all.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use bakin_core::autolaunch;
use bakin_core::hotkeys::{self, Hotkeys, RegError, Registrar};
use bakin_core::i18n::tr;
use bakin_ui::main_window::MainWindow;
use bakin_ui::window::Gesture;
use futures::channel::mpsc::unbounded;
use futures::StreamExt;
use gpui::{AnyWindowHandle, App, WeakEntity};
use serde_json::{json, Value};

use crate::tray::Tray;

/// β part 2: the rotation, the mini, notifications, P10's pill and Novedades, the extension's host
#[path = "system_beta2.rs"]
mod beta2;
use crate::update::{Phase, Updater, VERSION};

// ------------------------------------------------------------------ Windows' shortcuts

/// `global-hotkey` on GPUI's thread (its hidden window is pumped by GPUI's loop). Built only
/// outside a test copy ([`hotkeys::pick`]).
struct WinRegistrar {
    mgr: global_hotkey::GlobalHotKeyManager,
    ids: Arc<Mutex<HashMap<u32, String>>>,
}

impl Registrar for WinRegistrar {
    fn register(&mut self, code: &str) -> Result<(), RegError> {
        let hk: global_hotkey::hotkey::HotKey = code.parse().map_err(|e: global_hotkey::hotkey::HotKeyParseError| RegError::Other(e.to_string()))?;
        match self.mgr.register(hk) {
            Ok(()) => {
                self.ids.lock().unwrap().insert(hk.id(), code.to_string());
                Ok(())
            }
            Err(global_hotkey::Error::AlreadyRegistered(_)) => Err(RegError::Taken),
            Err(e) => Err(RegError::Other(e.to_string())),
        }
    }
    fn unregister(&mut self, code: &str) {
        if let Ok(hk) = code.parse::<global_hotkey::hotkey::HotKey>() {
            let _ = self.mgr.unregister(hk);
            self.ids.lock().unwrap().remove(&hk.id());
        }
    }
    fn kind(&self) -> &'static str {
        "windows"
    }
}

// ------------------------------------------------------------------ the layer

pub struct Sys {
    data_dir: PathBuf,
    exe: PathBuf,
    hotkeys: RefCell<Hotkeys>,
    autolaunch: Box<dyn autolaunch::Store>,
    tray: RefCell<Option<Tray>>,
    main: RefCell<Option<(AnyWindowHandle, WeakEntity<MainWindow>)>>,
    /// the main window's HWND (read without entering the window: the probe's calls already are in it)
    hwnd: std::cell::Cell<isize>,
    rt: Option<Arc<crate::downloads::Runtime>>,
    upd: Arc<Updater>,
    notices: RefCell<Vec<String>>,
    /// «Actualizar» pressed while music played: a second press within a minute confirms
    confirming: RefCell<Option<Instant>>,
    background: bool,
    b2: beta2::Beta2,
}

/// Starts the layer: tray, shortcuts, the autostart check, the updater. `background`: started by
/// Windows (`--background`), the window stays hidden.
pub fn start(data_dir: PathBuf, rt: Option<Arc<crate::downloads::Runtime>>, background: bool, updated_from: Option<String>, covers: Option<Arc<crate::covers::CoverKeys>>, cx: &mut App) -> Rc<Sys> {
    let exe = std::env::current_exe().unwrap_or_default();
    // the window's language (main.rs set it from ui-settings.json; Configuración changes it live)
    let english = bakin_core::i18n::lang() == bakin_core::i18n::Lang::En;

    // shortcuts: pressed keys reach a GPUI task by their code
    let (key_tx, mut key_rx) = unbounded::<String>();
    let ids: Arc<Mutex<HashMap<u32, String>>> = Arc::default();
    let reg = {
        let ids = ids.clone();
        let tx = key_tx.clone();
        hotkeys::pick(move || {
            let seen = ids.clone();
            global_hotkey::GlobalHotKeyEvent::set_event_handler(Some(move |e: global_hotkey::GlobalHotKeyEvent| {
                if e.state() == global_hotkey::HotKeyState::Pressed {
                    if let Some(code) = seen.lock().unwrap().get(&e.id()).cloned() {
                        let _ = tx.unbounded_send(code);
                    }
                }
            }));
            match global_hotkey::GlobalHotKeyManager::new() {
                Ok(mgr) => Box::new(WinRegistrar { mgr, ids }),
                // no shortcuts at all on this PC: say so like a taken one, never fail
                Err(_) => Box::new(NoRegistrar),
            }
        })
    };
    let hk = Hotkeys::new(&data_dir, reg);

    // start with Windows: the one fix made without asking (the entry starts a Bakin that's gone)
    let store = autolaunch::store();
    if let Some(s) = autolaunch::repair_if_moved(store.as_ref(), &exe) {
        eprintln!("bakin: «Iniciar con Windows» apuntaba a un Bakin que ya no existe; ahora abre este ({})", s.as_str());
    }

    let (wake_tx, mut wake_rx) = unbounded::<()>();
    let upd = Updater::start(&data_dir, exe.clone(), wake_tx);

    let sys = Rc::new(Sys {
        data_dir: data_dir.clone(),
        exe,
        hotkeys: RefCell::new(hk),
        autolaunch: store,
        tray: RefCell::new(None),
        main: RefCell::new(None),
        hwnd: std::cell::Cell::new(0),
        rt,
        upd,
        notices: RefCell::new(Vec::new()),
        confirming: RefCell::new(None),
        background,
        b2: beta2::Beta2::new(&data_dir, covers, updated_from.clone()),
    });

    // the last update, told once: a way back (the helper's note), or this Bakin is the new one
    if let Some(note) = bakin_core::update::take_result(&data_dir).and_then(|v| bakin_core::update::result_note(&v)) {
        sys.notices.borrow_mut().push(note);
    }
    if let Some(from) = updated_from {
        if let Some(note) = bakin_core::update::result_note(&json!({ "result": "ok", "from": from, "to": VERSION })) {
            sys.notices.borrow_mut().push(note);
        }
    }
    sys.warn_taken();

    let (tray_tx, mut tray_rx) = unbounded::<&'static str>();
    match crate::tray::build(english, tray_tx) {
        Ok(mut t) => {
            let (rotating, paused) = crate::tray::rotation(&data_dir);
            t.set_rotation(rotating, paused);
            *sys.tray.borrow_mut() = Some(t);
        }
        Err(e) => eprintln!("bakin: no tray icon ({e})"),
    }
    sys.refresh_tray();
    sys.refresh_downloads();
    bakin_ui::system::install(sys.clone(), cx);
    cx.set_global(Me(sys.clone()));

    let s = sys.clone();
    cx.spawn(async move |cx| {
        while let Some(item) = tray_rx.next().await {
            let _ = cx.update(|cx| s.on_tray(item, cx));
        }
    })
    .detach();
    // the downloads item follows the queue (anything that changes it: the window, the tray, the
    // worker, a limit), a burst of changes read once
    if let Some(rt) = &sys.rt {
        let (q_tx, mut q_rx) = unbounded::<()>();
        rt.watch(Box::new(move || {
            let _ = q_tx.unbounded_send(());
        }));
        let s = sys.clone();
        cx.spawn(async move |cx| {
            while q_rx.next().await.is_some() {
                while q_rx.try_recv().is_ok() {}
                let _ = cx.update(|_| s.refresh_downloads());
            }
        })
        .detach();
    }
    let s = sys.clone();
    cx.spawn(async move |cx| {
        while let Some(code) = key_rx.next().await {
            let _ = cx.update(|cx| s.pressed(&code, cx));
        }
    })
    .detach();
    let s = sys.clone();
    cx.spawn(async move |cx| {
        while wake_rx.next().await.is_some() {
            let _ = cx.update(|cx| {
                s.refresh_tray();
                s.push_update_info(cx);
            });
        }
    })
    .detach();
    // taken shortcuts are tried again every 10 minutes (another program may have let go)
    let s = sys.clone();
    cx.spawn(async move |cx| loop {
        cx.background_executor().timer(Duration::from_secs(600)).await;
        let _ = cx.update(|_| {
            if s.hotkeys.borrow_mut().retry_taken() {
                s.refresh_tray();
            }
        });
    })
    .detach();
    // whatever ends Bakin (the tray, the probe's /quit): the icon goes now, not later (C350)
    sys.beta2_start(cx);
    let s = sys.clone();
    cx.on_app_quit(move |_| {
        s.tray.borrow_mut().take();
        async {}
    })
    .detach();
    sys
}

/// No shortcuts on this PC (the manager couldn't start): every one shows as unavailable.
struct NoRegistrar;

impl Registrar for NoRegistrar {
    fn register(&mut self, _: &str) -> Result<(), RegError> {
        Err(RegError::Other("sin atajos globales".into()))
    }
    fn unregister(&mut self, _: &str) {}
    fn kind(&self) -> &'static str {
        "none"
    }
}

impl Sys {
    /// The main window, once open: notices go to it, and `--background` hides it.
    pub fn set_main(&self, handle: AnyWindowHandle, view: WeakEntity<MainWindow>, cx: &mut App) {
        *self.main.borrow_mut() = Some((handle, view));
        let _ = handle.update(cx, |_, w, _| {
            if let Some(h) = bakin_ui::window::hwnd(w) {
                self.hwnd.set(h.0 as isize);
            }
        });
        if self.background {
            let _ = handle.update(cx, |_, window, cx| bakin_ui::shell::close_to_tray(window, cx));
        } else {
            self.tell_notices(cx);
            self.news_after_start(cx);
        }
    }

    /// A second launch: this Bakin's window, to the front (R14).
    pub fn reopen(&self, cx: &mut App) {
        self.show_main(Some(Gesture::SecondInstance), cx);
    }

    fn view(&self) -> Option<WeakEntity<MainWindow>> {
        self.main.borrow().as_ref().map(|(_, v)| v.clone())
    }

    /// A line in the window (after the current update: a call may come from inside the window).
    fn toast(&self, text: String, cx: &mut App) {
        if let Some(v) = self.view() {
            cx.defer(move |cx| {
                let _ = v.update(cx, |m, cx| m.show_toast(text, cx));
            });
        }
    }

    /// What waited to be told (a taken shortcut, the last update), in the window, once.
    fn tell_notices(&self, cx: &mut App) {
        let all: Vec<String> = self.notices.borrow().clone();
        if !all.is_empty() {
            self.toast(all.join(" "), cx);
        }
        #[cfg(feature = "probe")]
        bakin_ui::probe::publish("system_notices", json!(all));
    }

    fn warn_taken(&self) {
        let taken = self.hotkeys.borrow().taken();
        if taken.is_empty() {
            return;
        }
        let list = taken.iter().map(|(_, l)| l.as_str()).collect::<Vec<_>>().join(", ");
        let text = tr("{combo}: ese atajo ya lo usa otro programa, así que no hace nada en Bakin. Elige otro en Configuración › Atajos (Bakin lo vuelve a probar cada tanto).").replace("{combo}", &list);
        self.notices.borrow_mut().push(text);
    }

    fn music_playing(&self, cx: &App) -> bool {
        self.view().and_then(|v| v.upgrade()).is_some_and(|v| v.read(cx).playback.state().playing)
    }

    fn busy(&self) -> bool {
        self.rt.as_ref().is_some_and(|r| r.call("job_running", json!({})).ok() == Some(json!(true)))
    }

    /// The tray's tooltip and «Actualizar…» item from the current state.
    fn refresh_tray(&self) {
        let mut t = self.tray.borrow_mut();
        let Some(tray) = t.as_mut() else { return };
        let taken = !self.hotkeys.borrow().taken().is_empty();
        let mut tip = "Bakin".to_string();
        if taken {
            tip.push_str(" · ");
            tip.push_str(&tr("un atajo no está disponible"));
        }
        let update = match self.upd.phase() {
            Phase::Ready { version, .. } => {
                tip.push_str(" · ");
                tip.push_str(&tr("actualización lista"));
                let confirming = self.confirming.borrow().is_some_and(|t| t.elapsed() < Duration::from_secs(60));
                Some(if confirming {
                    (tr("Confirmar: reiniciar y actualizar (la música se corta unos segundos)").into_owned(), true)
                } else {
                    (tr("Actualizar a Bakin {v} y reiniciar").replace("{v}", &version), true)
                })
            }
            _ => None,
        };
        tray.set_update(update);
        tray.set_tooltip(&tip);
        #[cfg(feature = "probe")]
        bakin_ui::probe::publish("update", self.upd.status_json(false, false));
    }

    /// The tray's downloads item from the queue now ([`crate::tray::downloads_item`]).
    fn refresh_downloads(&self) {
        let Some(rt) = &self.rt else { return };
        let (paused, total) = rt.queue_brief();
        let item = crate::tray::downloads_item(paused, total);
        if let Some(t) = self.tray.borrow_mut().as_mut() {
            t.set_downloads(item);
        }
    }

    /// The window's language changed (Configuración, the welcome): the tray speaks it too.
    fn language_changed(&self) {
        if let Some(t) = self.tray.borrow_mut().as_mut() {
            t.set_english(bakin_core::i18n::lang() == bakin_core::i18n::Lang::En);
        }
    }

    fn show_main(&self, gesture: Option<Gesture>, cx: &mut App) {
        let Some((h, _)) = self.main.borrow().clone() else { return };
        let _ = h.update(cx, |_, window, cx| match gesture {
            Some(g) => {
                bakin_ui::window::bring_to_front(window, cx, g);
            }
            None => bakin_ui::window::show_without_activating(window),
        });
        self.tell_notices(cx);
        self.notices.borrow_mut().clear();
        #[cfg(feature = "probe")]
        {
            // what the user's Bakin does for this gesture (a test copy never activates): the smoke
            // checks the show comes first (C1007), the one step only the user's Bakin missed
            let steps = gesture.map(|g| bakin_ui::window::front_steps(g, false).iter().map(|s| format!("{s:?}")).collect::<Vec<_>>());
            let n = SHOWN.with(|c| {
                c.set(c.get() + 1);
                c.get()
            });
            bakin_ui::probe::publish("system_shown", json!({ "gesture": gesture.map(|g| format!("{g:?}")), "user_steps": steps, "count": n }));
        }
    }

    /// Runs an action of a shortcut or the tray. `gesture`: what the user pressed.
    fn run(&self, action: &str, gesture: Gesture, cx: &mut App) {
        match action {
            "open" | "show" => self.show_main(Some(gesture), cx),
            "toggle" | "next" | "prev" => {
                if let Some(v) = self.view().and_then(|v| v.upgrade()) {
                    v.read(cx).playback.post(json!({ "cmd": action }));
                }
            }
            // the tray's one downloads item: what it says now (the queue's state)
            "downloads" => {
                if let Some(r) = &self.rt {
                    let paused = r.queue_brief().0;
                    if let Err(e) = r.call(if paused { "resume_queue" } else { "pause_queue" }, json!({})) {
                        self.toast(e, cx);
                    }
                }
                self.refresh_downloads();
            }
            "mini" => self.toggle_mini(cx),
            "gaming" => self.toggle_gaming(cx),
            "mini_mouse" => self.mini_mouse_back(cx),
            "wp_next" | "wallpaper" => {
                if let Some(s) = cx.try_global::<Me>().map(|m| m.0.clone()) {
                    s.rotation_turn(None, true, cx);
                }
            }
            "wp_pause" => {
                if let Some(Err(e)) = self.beta2_call("wallpaper_pause", &json!({}), cx) {
                    self.toast(e, cx);
                }
            }
            "update" => {
                let _ = self.install(false, cx);
            }
            "quit" => self.quit(cx),
            _ => {}
        }
        #[cfg(feature = "probe")]
        bakin_ui::probe::publish("system_last_action", json!({ "action": action, "gesture": format!("{gesture:?}") }));
    }

    fn on_tray(&self, item: &'static str, cx: &mut App) {
        self.run(item, Gesture::Tray, cx);
    }

    fn on_tray_item(&self, item: &str, cx: &mut App) -> Result<Value, String> {
        let Some(id) = crate::tray::IDS.iter().find(|k| **k == item) else { return Err(format!("no hay un ítem {item}")) };
        later(id.to_string(), Gesture::Tray, cx);
        Ok(json!({ "item": id }))
    }

    fn pressed(&self, code: &str, cx: &mut App) {
        let action = self.hotkeys.borrow().action_for(code).map(str::to_string);
        if let Some(a) = action {
            self.run(&a, Gesture::Hotkey, cx);
        }
    }

    /// «Salir de Bakin»: with «Instalar al salir» and an update ready (and nothing downloading),
    /// it's installed now, without opening Bakin again.
    fn quit(&self, cx: &mut App) {
        let s = bakin_core::update::Saved::load(&self.data_dir);
        if s.at_quit && self.upd.ready().is_some() && !self.busy() {
            if let Err(e) = self.upd.launch(false, false) {
                eprintln!("bakin: no se pudo actualizar al salir: {e}");
            }
        }
        self.tray.borrow_mut().take();
        cx.quit();
    }

    /// The user's OK to update now. While music plays the first OK asks (a dialog from the
    /// window, or the tray's item turned into «Confirmar…»); `confirm_music` is the second one.
    fn install(&self, confirm_music: bool, cx: &mut App) -> Result<Value, String> {
        let playing = self.music_playing(cx);
        let confirmed = confirm_music || self.confirming.borrow().is_some_and(|t| t.elapsed() < Duration::from_secs(60));
        match crate::update::gate(self.upd.ready().is_some(), self.busy(), playing, confirmed) {
            crate::update::Gate::NothingReady => return Err(tr("No hay ninguna actualización lista.").into_owned()),
            crate::update::Gate::Busy => {
                let text = tr("Hay una descarga en curso: Bakin se actualiza cuando la elijas de nuevo después de que termine (o al salir, si lo activas).").into_owned();
                self.toast(text.clone(), cx);
                return Err(text);
            }
            crate::update::Gate::AskMusic => {
                *self.confirming.borrow_mut() = Some(Instant::now());
                self.refresh_tray();
                let message = tr("Para actualizar, Bakin se reinicia: la música se corta unos segundos y sigue donde estaba. ¿Actualizar ahora?").into_owned();
                self.toast(message.clone(), cx);
                return Ok(json!({ "needs_confirm": "music", "message": message }));
            }
            crate::update::Gate::Go => {}
        }
        *self.confirming.borrow_mut() = None;
        self.upd.launch(true, playing)?;
        // the player saves where it was on the way out (main.rs' on_app_quit)
        self.tray.borrow_mut().take();
        cx.quit();
        Ok(json!({ "closing": true }))
    }

    fn app_info(&self) -> Value {
        json!({
            "version": VERSION,
            "exe": self.exe,
            "test_copy": hotkeys::is_test_copy(),
            "registrar": self.hotkeys.borrow().registrar(),
            "autolaunch_store": self.autolaunch.kind(),
            "tray": self.tray.borrow().is_some(),
            "background": self.background,
        })
    }
}

impl bakin_ui::system::System for Sys {
    fn has_tray(&self) -> bool {
        self.tray.borrow().is_some()
    }

    fn call(&self, method: &str, p: Value, cx: &mut App) -> Result<Value, String> {
        let flag = |k: &str| p.get(k).and_then(Value::as_bool);
        match method {
            "app_info" => {
                let mut v = self.app_info();
                v["window_shown"] = json!(hwnd_shown(self.hwnd.get()));
                Ok(v)
            }
            "hotkeys_get" => Ok(self.hotkeys.borrow().list()),
            "hotkeys_set" => {
                let action = p.get("action").and_then(Value::as_str).unwrap_or("");
                let combo = p.get("combo").and_then(Value::as_str).unwrap_or("");
                let out = self.hotkeys.borrow_mut().set(action, combo)?;
                self.refresh_tray();
                Ok(json!({ "list": self.hotkeys.borrow().list(), "state": out.state.as_str(), "warning": out.warning }))
            }
            "hotkeys_pause" => {
                self.hotkeys.borrow_mut().pause(flag("paused").unwrap_or(false));
                Ok(self.hotkeys.borrow().list())
            }
            // what a press of the combination does (the smoke presses keys of the fake registrar)
            "hotkey_press" => {
                let combo = p.get("combo").and_then(Value::as_str).unwrap_or("");
                let code = hotkeys::Combo::parse(combo)?.code();
                let action = self.hotkeys.borrow().action_for(&code).map(str::to_string);
                match action {
                    Some(a) => {
                        later(a.clone(), Gesture::Hotkey, cx);
                        Ok(json!({ "action": a }))
                    }
                    None => Ok(json!({ "action": null })),
                }
            }
            // the player bar's ⧉ (after this update: it opens another window)
            "mini_toggle" => {
                later("mini".into(), Gesture::Tray, cx);
                Ok(json!({ "ok": true }))
            }
            "autolaunch_get" => Ok(autolaunch::status(self.autolaunch.as_ref(), &self.exe).to_json()),
            "autolaunch_set" => {
                let s = autolaunch::set(self.autolaunch.as_ref(), &self.exe, flag("on").unwrap_or(false))?;
                Ok(s.to_json())
            }
            "update_status" => Ok(self.upd.status_json(self.music_playing(cx), self.busy())),
            "update_check" => {
                self.upd.check(true);
                Ok(self.upd.status_json(self.music_playing(cx), self.busy()))
            }
            "update_check_wait" => {
                // the same, waiting for the answer (the update test)
                self.upd.check_blocking(true);
                self.refresh_tray();
                Ok(self.upd.status_json(self.music_playing(cx), self.busy()))
            }
            "update_install" => self.install(flag("confirm_music").unwrap_or(false), cx),
            "update_settings" => {
                let mut s = bakin_core::update::Saved::load(&self.data_dir);
                if let Some(a) = flag("auto") {
                    s.auto = a;
                }
                if let Some(q) = flag("at_quit") {
                    s.at_quit = q;
                }
                s.save(&self.data_dir).map_err(|e| e.to_string())?;
                Ok(self.upd.status_json(self.music_playing(cx), self.busy()))
            }
            "notices" => Ok(json!(self.notices.borrow().clone())),
            // the window's ✕, as Windows sends it (WM_CLOSE to our own window: the keep-alive
            // question runs like for a click; never the user's input)
            "window_close" => {
                post_close(self.hwnd.get());
                Ok(json!({ "ok": true }))
            }
            // the window's ✕ with «Al cerrar la ventana» › «Cerrar Bakin» (QA C1011, C1012): the
            // same as the tray's «Salir de Bakin», after the close message is answered
            "quit" => {
                later("quit".into(), Gesture::Tray, cx);
                Ok(json!({ "ok": true }))
            }
            "language_changed" => {
                self.language_changed();
                Ok(json!({ "ok": true }))
            }
            // a double click on the icon, as Windows sends it, through the same rule as the
            // real handler (C1007)
            "tray_icon_double_click" => {
                let opens = crate::tray::double_click().iter().filter(|e| crate::tray::opens(e)).count();
                for _ in 0..opens {
                    later("open".into(), Gesture::Tray, cx);
                }
                Ok(json!({ "opens": opens }))
            }
            "tray_click" => {
                // a click on a tray item, the way the menu sends it (the smoke)
                let item = p.get("item").and_then(Value::as_str).unwrap_or("");
                self.on_tray_item(item, cx)
            }
            _ => self.beta2_call(method, &p, cx).unwrap_or_else(|| Err(format!("método desconocido: {method}"))),
        }
    }
}

fn post_close(hwnd: isize) {
    #[cfg(windows)]
    if hwnd != 0 {
        use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
        use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_CLOSE};
        // SAFETY: a message posted to our own window
        unsafe {
            let _ = PostMessageW(Some(HWND(hwnd as *mut _)), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
    }
    #[cfg(not(windows))]
    let _ = hwnd;
}

/// On screen: shown and not minimized.
fn hwnd_shown(hwnd: isize) -> bool {
    #[cfg(windows)]
    if hwnd != 0 {
        use windows::Win32::Foundation::HWND;
        use windows::Win32::UI::WindowsAndMessaging::{IsIconic, IsWindowVisible};
        let h = HWND(hwnd as *mut _);
        // SAFETY: plain queries on our own window
        return unsafe { IsWindowVisible(h).as_bool() && !IsIconic(h).as_bool() };
    }
    let _ = hwnd;
    false
}

#[cfg(feature = "probe")]
thread_local! {
    /// How many times the window was shown (the probe: a double click is two opens)
    static SHOWN: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// The layer as itself (the probe's calls run actions later, outside the window they come from).
struct Me(Rc<Sys>);
impl gpui::Global for Me {}

/// Runs an action after the current update (a call from inside the window can't enter it again).
fn later(action: String, gesture: Gesture, cx: &mut App) {
    cx.defer(move |cx| {
        if let Some(s) = cx.try_global::<Me>().map(|m| m.0.clone()) {
            s.run(&action, gesture, cx);
        }
    });
}