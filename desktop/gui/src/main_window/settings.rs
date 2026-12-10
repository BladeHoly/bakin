//! Configuración (PLAN-1.0 α7 P7, P8; PAR §15): the dialog's state and what each control does.
//! Drawn by `settings_view.rs`.
//!
//! What the user comes here for: to make Bakin work their way once and then forget about it. So
//! every setting lives here once (C27), opens on the section asked for, takes effect at once and
//! can be put back the same way; a choice that might surprise (a very transparent window, moving
//! the downloads) warns or asks instead of being refused, and what changed from outside (a
//! settings file edited by hand, a device unplugged) is read again each time it opens.
//!
//! Where the values live (the same files as the web app, so nothing is lost either way):
//! * `ui-settings.json` ([`bakin_core::settings`]): language, lyrics, MusicBrainz, the catalogue,
//!   even volume, «En tu casa».
//! * `ui-state.json` ([`Prefs`](super::Prefs)): the window's own choices (Apariencia, ⏮⏭'s
//!   seconds, background, clipboard, the mini's dimming).
//! * The download queue's `media.json` and hours (through [`Downloads`](super::Downloads)), the
//!   player's own state (fade, EQ, output), `hotkeys.json`, `mini.json`.
//! * Things other parts of Bakin own come through [`SettingsHost`] (start with Windows, the data
//!   folder's move, the home server, what Bakin uses): until they're wired, the control says why
//!   it can't do it yet instead of pretending.

use std::path::PathBuf;
use std::rc::Rc;

use gpui::{Context, Entity, SharedString, Window};
use gpui_kit::component::input::InputState;
use serde_json::{json, Map, Value};

use super::{prefs, t, MainWindow};
use crate::look::{self, Look, Preset};

/// The sections, in the web's order (`#settings-nav`): (key, name).
pub const SECTIONS: [(&str, &str); 9] = [
    ("general", "General"),
    ("appearance", "Apariencia"),
    ("wallpapers", "Fondos de pantalla"),
    ("music", "Música"),
    ("keys", "Atajos"),
    ("downloads", "Descargas"),
    ("accounts", "Cuentas"),
    ("home", "En tu casa"),
    ("usage", "Consumo"),
];

/// `ui-state.json` keys used here (the web's `bakin.*` names without the prefix).
pub const PREF_NOTIFY: &str = "notify";
pub const PREF_CLIPBOARD: &str = "clipboard";
pub const PREF_MINI_DIM: &str = "mini.dim";
/// What «Descargar › Buscar música» reads for its covers (the hub's own key).
pub const PREF_CATALOG_COVERS: &str = "catalog.covers";
/// The section Configuración opened on last.
pub const PREF_SECTION: &str = "settings.section";

/// What other parts of Bakin answer for Configuración. Every method has a default that says the
/// part isn't there yet; the app fills in what it has.
pub trait SettingsHost {
    /// The data folder (`ui-settings.json`, `hotkeys.json`, `mini.json`, `logs/`).
    fn data_dir(&self) -> PathBuf;
    /// Whether settings are written to disk (a test copy, or the native app as the installed
    /// one); otherwise they hold for this session only.
    fn writable(&self) -> bool {
        true
    }
    /// «Iniciar con Windows»: None while this binary can't (the switch says so).
    fn autostart(&self) -> Option<bool> {
        None
    }
    fn set_autostart(&self, _on: bool) -> Result<(), String> {
        Err(t("Iniciar con Windows llega con la bandeja nativa.").to_string())
    }
    /// The global shortcuts changed in `hotkeys.json` (register them again).
    fn hotkeys_changed(&self) {}
    /// While a combination is being recorded, Bakin lets its own go (Windows would swallow them).
    fn hotkeys_pause(&self, _paused: bool) {}
    /// «Datos de Bakin › Mover…»: None while this binary can't move them.
    fn data_move(&self) -> Option<Rc<dyn Fn(&mut Window, &mut gpui::App)>> {
        None
    }
    /// Consumo: measures (what, MB) of each of Bakin's processes now; run off the window's thread.
    fn usage(&self) -> Option<fn() -> Vec<(String, f64)>> {
        None
    }
    /// Bakin's game mode (Apariencia draws Sobrio meanwhile).
    fn game_mode(&self) -> bool {
        false
    }
    /// «En tu casa»: the home server; None when this binary can't serve (the section says so).
    fn home(&self) -> Option<super::settings_backup::Home> {
        None
    }
    /// «Copia de seguridad»: None while this binary can't write the user's data.
    fn backup(&self) -> Option<super::settings_backup::Backups> {
        None
    }
    /// The clipboard watch, on or off.
    fn set_clipboard(&self, _on: bool) {}
    /// Explorer on a folder (never in a test copy).
    fn open_folder(&self, _path: &std::path::Path) {}
    /// «Extensión del navegador…»: where it is (None while this binary doesn't carry it).
    fn extension_folder(&self) -> Option<PathBuf> {
        None
    }
    /// The monitors' sizes in physical px, in Windows' order (None: ask GPUI's displays).
    fn monitors(&self) -> Option<Vec<(i32, i32)>> {
        if crate::window::is_test_copy() {
            if let Ok(spec) = std::env::var("BAKIN_DRY_MONITORS") {
                return Some(spec.split(',').filter_map(|m| {
                    let (w, h) = m.trim().split_once('x')?;
                    Some((w.parse().ok()?, h.parse().ok()?))
                }).collect());
            }
        }
        None
    }
    /// Moves Bakin's download folders (`relocate::move_accounts`): (from, to, folders, progress
    /// 0–1 and what) → the folders moved. None while this binary can't.
    fn mover(&self) -> Option<Mover> {
        None
    }
}

/// See [`SettingsHost::mover`]. Runs off the window's thread.
pub type Mover = fn(&std::path::Path, &std::path::Path, Option<&[String]>, &dyn Fn(f32, String)) -> Result<Vec<String>, String>;

/// A host for tests and the sample window: a folder, nothing else.
pub struct FolderHost(pub PathBuf);

impl SettingsHost for FolderHost {
    fn data_dir(&self) -> PathBuf {
        self.0.clone()
    }
}

/// «¿Mover tus descargas?» for a new folder.
#[derive(Clone, Debug, PartialEq)]
pub struct MoveAsk {
    pub from: PathBuf,
    pub to: PathBuf,
    /// Bakin's folders in the old one (only these move).
    pub folders: Vec<String>,
}

/// The dialog's state while it's open.
pub struct SettingsUi {
    pub section: &'static str,
    /// `ui-settings.json`, as loaded (and changed).
    pub values: Map<String, Value>,
    /// `media_settings` (presets, the default one, the daily limit, the hours).
    pub media: Option<Value>,
    pub cookies: Option<Value>,
    /// `cookies_vault`: Bakin's vault and the cookies.txt files presets point at.
    pub vault: Option<Value>,
    pub hotkeys: Vec<(String, String)>,
    pub recording: Option<String>,
    /// Esc just cancelled a recording (the dialog's own Esc then doesn't close it).
    pub rec_cancelled: bool,
    pub hotkey_note: Option<(String, SharedString)>,
    /// A line under the section (what just happened, or why something can't).
    pub note: Option<SharedString>,
    pub out_dir: Option<Entity<InputState>>,
    pub wh_user: Option<Entity<InputState>>,
    pub wh_key: Option<Entity<InputState>>,
    pub wh_reveal: bool,
    /// `wallhaven_account`: whether a key is saved and the user (Cuentas › Wallhaven's line).
    pub wh_account: Option<Value>,
    pub move_ask: Option<MoveAsk>,
    /// The download folders moving: (share done, what).
    pub moving: Option<(f32, SharedString)>,
    pub last_move: Option<Value>,
    /// The player's audio state (`crossfade`, `eq`, `device`) and its outputs.
    pub audio: Value,
    pub devices: Vec<(String, String)>,
    pub usage: Vec<(String, f64)>,
    pub log_size: u64,
    /// `autolaunch_get`'s answer (the system layer's «Iniciar con Windows»).
    pub autolaunch: Option<Value>,
    /// «Copia de seguridad» and «En tu casa» (`settings_backup.rs`).
    pub backup: super::settings_backup::BackupUi,
}

impl SettingsUi {
    pub fn get(&self, k: &str) -> Value {
        self.values.get(k).cloned().unwrap_or(Value::Null)
    }
    pub fn on(&self, k: &str) -> bool {
        self.values.get(k).and_then(Value::as_bool).unwrap_or(false)
    }
}

impl MainWindow {
    pub fn settings_host(&self) -> Rc<dyn SettingsHost> {
        self.host.clone()
    }

    /// The app's host (start with Windows, the data folder…).
    pub fn set_settings_host(&mut self, host: Rc<dyn SettingsHost>, cx: &mut Context<Self>) {
        self.host = host;
        // C982: a choice saved before the presets changed (2026-12-07) maps to the new one once
        if let Some(p) = look::migrate(|k| self.prefs.get(k)) {
            for (k, v) in Look::preset(p).to_prefs() {
                self.prefs.set(k, &v);
            }
            self.did(format!("apariencia: {} de antes", p.key()));
        }
        // C811: with no preset saved, save the first one now (Bakin Original), so no later start
        // changes it
        if self.prefs.get(look::PREF_PRESET).is_none() {
            let fresh = bakin_core::settings::first_run(&self.host.data_dir());
            let wish = std::env::var("BAKIN_TEST_PRESET").ok();
            let p = look::first_preset(fresh, crate::window::is_test_copy(), wish.as_deref());
            self.prefs.set(look::PREF_PRESET, p.key());
        }
        self.apply_look(cx);
    }

    /// Opens Configuración on a section (the last one, else General) and focuses it.
    pub fn open_settings(&mut self, section: Option<&str>, cx: &mut Context<Self>) {
        let _slow = bakin_core::perf::action("settings.open");
        let section = section
            .map(str::to_string)
            .or_else(|| self.prefs.get(PREF_SECTION))
            .and_then(|s| SECTIONS.iter().find(|(k, _)| *k == s).map(|(k, _)| *k))
            .unwrap_or("general");
        let data = self.host.data_dir();
        // each monitor's rotation as it is now (Fondos shows why one stopped, «Volver al anterior»)
        if let Ok(v) = crate::system::call("wallpaper_rotation_get", json!({}), cx) {
            crate::system::set_info("rotation", v, cx);
        }
        // read again every time: a file changed by hand (or by the other app) shows as it is
        let values = match &self.settings_mem {
            Some(m) if !self.host.writable() => m.clone(),
            _ => bakin_core::settings::load(&data),
        };
        self.settings = Some(SettingsUi {
            section,
            values,
            media: None,
            cookies: None,
            vault: None,
            hotkeys: bakin_core::settings::hotkeys_load(&data),
            recording: None,
            rec_cancelled: false,
            hotkey_note: None,
            note: None,
            out_dir: None,
            wh_user: None,
            wh_key: None,
            wh_reveal: false,
            wh_account: None,
            move_ask: None,
            moving: None,
            last_move: None,
            audio: self.playback.audio(),
            devices: Vec::new(),
            usage: Vec::new(),
            log_size: bakin_core::settings::log_size(&data),
            autolaunch: None,
            backup: Default::default(),
        });
        let hk = self.settings_hotkeys_load(cx);
        if let Some(s) = self.settings.as_mut() {
            s.hotkeys = hk;
        }
        self.settings_autolaunch(None, cx);
        // the presets and the tools (the dot by «Descargas» shows from any section, like the web's
        // MEDIA loaded at start)
        self.dl_do("media_settings", json!({}), |m, r, cx| {
            if let (Some(s), Ok(v)) = (m.settings.as_mut(), r) {
                s.media = Some(v);
            }
            cx.notify();
        }, cx);
        self.pending = Some(super::Pending::Settings);
        self.tabs_menu = false;
        self.did(format!("abre Configuración ({section})"));
        self.settings_section_opened(section, cx);
        cx.notify();
    }

    pub fn close_settings(&mut self, cx: &mut Context<Self>) {
        if let Some(s) = &self.settings {
            if s.recording.is_some() {
                self.host.hotkeys_pause(false);
            }
        }
        self.settings = None;
        self.pending = None;
        cx.notify();
    }

    pub fn settings_section(&mut self, section: &str, cx: &mut Context<Self>) {
        let _slow = bakin_core::perf::action("settings.section");
        let Some(k) = SECTIONS.iter().find(|(k, _)| *k == section).map(|(k, _)| *k) else { return };
        if let Some(s) = self.settings.as_mut() {
            s.section = k;
            s.note = None;
        }
        self.prefs.set(PREF_SECTION, k);
        self.did(format!("Configuración › {k}"));
        self.settings_section_opened(k, cx);
        cx.notify();
    }

    /// What a section reads when it shows (from the queue, the player, the system).
    fn settings_section_opened(&mut self, section: &str, cx: &mut Context<Self>) {
        match section {
            "downloads" | "accounts" => {
                self.dl_do("media_settings", json!({}), |m, r, cx| {
                    if let (Some(s), Ok(v)) = (m.settings.as_mut(), r) {
                        s.media = Some(v);
                    }
                    cx.notify();
                }, cx);
                self.settings_cookies(cx);
                if section == "accounts" {
                    self.settings_wallhaven_account(cx);
                }
                let data = self.host.data_dir();
                if let Some(s) = self.settings.as_mut() {
                    s.last_move = last_move(&data);
                }
            }
            "music" => {
                let devices = self.playback.devices();
                if let Some(s) = self.settings.as_mut() {
                    s.audio = self.playback.audio();
                    s.devices = devices;
                }
            }
            "usage" => self.settings_measure(cx),
            "general" => self.backup_opened(),
            "home" => self.home_opened(cx),
            _ => {}
        }
    }

    /// The cookies' state: per preset (Descargas' amber line) and Bakin's vault (Cuentas).
    pub fn settings_cookies(&mut self, cx: &mut Context<Self>) {
        self.dl_do("cookies_status", json!({}), |m, r, cx| {
            if let (Some(s), Ok(v)) = (m.settings.as_mut(), r) {
                s.cookies = Some(v);
            }
            cx.notify();
        }, cx);
        self.dl_do("cookies_vault", json!({}), |m, r, cx| {
            if let (Some(s), Ok(v)) = (m.settings.as_mut(), r) {
                s.vault = Some(v);
            }
            cx.notify();
        }, cx);
    }

    pub fn settings_measure(&mut self, cx: &mut Context<Self>) {
        let size = bakin_core::settings::log_size(&self.host.data_dir());
        if let Some(s) = self.settings.as_mut() {
            s.log_size = size;
        }
        if let Some(f) = self.host.usage() {
            let task = cx.background_executor().spawn(async move { f() });
            cx.spawn(async move |this, cx| {
                let usage = task.await;
                let _ = this.update(cx, |m, cx| {
                    if let Some(s) = m.settings.as_mut() {
                        s.usage = usage;
                    }
                    cx.notify();
                });
            })
            .detach();
        }
        cx.notify();
    }

    // ------------------------------------------------------------------ ui-settings.json

    /// One or more `ui-settings.json` keys (cleaned like the engine's `settings_set`).
    pub fn settings_set(&mut self, changes: Value, cx: &mut Context<Self>) {
        let Some(changes) = changes.as_object().cloned() else { return };
        let data = self.host.data_dir();
        let writable = self.host.writable();
        let Some(s) = self.settings.as_mut() else { return };
        let r = if writable {
            bakin_core::settings::set(&data, &changes)
        } else {
            let mut v = s.values.clone();
            bakin_core::settings::apply(&mut v, &changes).map(|_| v)
        };
        match r {
            Ok(v) => {
                s.values = v.clone();
                if !writable {
                    self.settings_mem = Some(v);
                }
                self.did(format!("ajuste {}", Value::Object(changes.clone())));
                if let Some(l) = changes.get("lang").and_then(Value::as_str) {
                    self.set_language(l, cx);
                }
                if let Some(c) = changes.get("catalog_covers") {
                    // the hub's own switch reads this (C93)
                    let on = c.as_bool().unwrap_or(true);
                    self.prefs.set(PREF_CATALOG_COVERS, if on { "on" } else { "off" });
                }
            }
            Err(e) => {
                s.note = Some(e.into());
            }
        }
        cx.notify();
    }

    /// The interface's language now: the window, its dialogs and the tray's menu (QA C1006; it
    /// used to wait for the next start, so a Bakin switched to Español kept an English tray).
    pub fn set_language(&mut self, pref: &str, cx: &mut Context<Self>) {
        bakin_core::i18n::set_lang(bakin_core::i18n::resolve(pref));
        // no system layer (the gallery, layer-1 tests): nothing else speaks
        let _ = crate::system::call("language_changed", serde_json::json!({}), cx);
        cx.refresh_windows();
    }

    /// A window-only choice (`ui-state.json`).
    pub fn settings_pref(&mut self, key: &str, value: &str, cx: &mut Context<Self>) {
        self.prefs.set(key, value);
        self.did(format!("preferencia {key}={value}"));
        match key {
            PREF_CLIPBOARD => self.host.set_clipboard(value == "on"),
            prefs::BG_TINT => self.refresh_cover_tint(cx),
            bakin_core::perf::PREF => bakin_core::perf::set_enabled(value == "on"),
            _ => {}
        }
        cx.notify();
    }

    // ------------------------------------------------------------------ Apariencia

    /// The look saved (or a preset's).
    pub fn look(&self) -> Look {
        Look::from_prefs(|k| self.prefs.get(k))
    }

    /// Saves a look and draws it now (the window's background, every glass surface, the frost).
    pub fn set_look(&mut self, l: Look, cx: &mut Context<Self>) {
        for (k, v) in l.to_prefs() {
            self.prefs.set(k, &v);
        }
        self.did(format!("apariencia {}", l.preset.key()));
        self.apply_look(cx);
    }

    /// A preset: its values (Personalizado starts from what's drawn now, so nothing jumps).
    pub fn set_preset(&mut self, p: Preset, cx: &mut Context<Self>) {
        let l = if p == Preset::Custom { Look { preset: Preset::Custom, ..self.look() } } else { Look::preset(p) };
        self.set_look(l, cx);
    }

    /// The look in effect (game mode → Sobrio) to the app's global; the window's background is
    /// set on the next frame (it needs the window).
    pub fn apply_look(&mut self, cx: &mut Context<Self>) {
        let gaming = self.host.game_mode();
        self.look_gaming = gaming;
        let eff = self.look().effective(gaming);
        cx.set_global(look::Current(eff));
        if self.backdrop.set_frost(eff.frost()) {
            self.did("vidrio: escarcha nueva");
        }
        if self.backdrop.set_black(eff.ground == look::Ground::Black) {
            self.did("fondo: negro");
        }
        cx.refresh_windows();
    }

    /// The window's own background follows the look (DWM attribute; nothing compiles).
    pub(super) fn sync_window_look(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // game mode came or went since the look was applied: Sobrio while it lasts, the saved
        // look after (QA C1002; it used to wait for the next change of look)
        if self.host.game_mode() != self.look_gaming {
            self.apply_look(cx);
        }
        let eff = look::current(cx).unwrap_or_default();
        let want = (eff.appearance(), eff.system_backdrop());
        if self.applied_appearance != Some(want) {
            window.set_background_appearance(want.0);
            self.applied_accent = crate::window::set_system_backdrop(window, want.1);
            self.applied_appearance = Some(want);
        }
        // what the window really has now, read back from Windows (QA C980, C981)
        #[cfg(feature = "probe")]
        {
                let root_clear = crate::window::kit_root_is_clear(window, cx);
                let (reapplied, reapplied_after) = crate::window::accent_reapplied(window);
                crate::probe::publish(
                    "window_look",
                    serde_json::json!({
                        "preset": eff.preset.key(),
                        "appearance": format!("{:?}", want.0).to_lowercase(),
                        "backdrop": format!("{:?}", want.1).to_lowercase(),
                        "accent": self.applied_accent,
                        // read back from Windows now, and how often the keeper put it back (C1001)
                        "accent_now": crate::window::read_accent(window),
                        "reapplied": reapplied,
                        "reapplied_after": reapplied_after,
                        "gaming": self.look_gaming,
                        "root_clear": root_clear,
                        "base": format!("{:08x}", eff.base()),
                        "fill": eff.fill_alpha(),
                    }),
                );
        }
    }

    /// What the window's ground covered this frame (QA C1015), for the probe's `window_ground`:
    /// how many frames drew a fade, and the most the ground ever covered more or less than the
    /// look's fill during one (0 when a fade keeps the window as see-through as its look).
    pub(super) fn note_ground(&mut self, fill: f32, fading: bool, covered: f32) {
        #[cfg(feature = "probe")]
        {
            use std::cell::Cell;
            thread_local! {
                // (fade frames, fades seen, largest |covered − fill| during a fade, was fading)
                static G: Cell<(u64, u64, f32, bool)> = const { Cell::new((0, 0, 0.0, false)) };
            }
            let (mut frames, mut fades, mut dev, was) = G.with(Cell::get);
            if fading {
                frames += 1;
                if !was {
                    fades += 1;
                }
                dev = dev.max((covered - fill).abs());
            }
            G.with(|g| g.set((frames, fades, dev, fading)));
            if fading || was {
                crate::probe::publish(
                    "window_ground",
                    serde_json::json!({ "fade_frames": frames, "fades": fades, "max_dev": dev, "fill": fill, "covered": covered, "fading": fading }),
                );
            }
        }
        #[cfg(not(feature = "probe"))]
        let _ = (fill, fading, covered);
    }

    /// «Refractar el escritorio» (off unless the user turns it on).
    pub fn refract_on(&self) -> bool {
        self.prefs.get(look::PREF_REFRACT).as_deref() == Some("on")
    }

    // ------------------------------------------------------------------ the cover's colour

    /// With «Con el color de la portada» on, the background takes the playing song's colour (off:
    /// the usual one). The cover is read small (24 px) off the window's thread.
    pub fn refresh_cover_tint(&mut self, cx: &mut Context<Self>) {
        let on = self.prefs.get(prefs::BG_TINT).as_deref() == Some("on");
        let key = self.now_cover();
        let source = crate::images::source(cx);
        match (on, key, source) {
            (true, Some(key), Some(src)) => {
                let task = cx.background_executor().spawn(async move {
                    let bgra = src.thumbnail(&key, 24, 24).ok()?;
                    let mut rgba = bgra;
                    for p in rgba.pixels_mut() {
                        p.0.swap(0, 2);
                    }
                    crate::backdrop::cover_tint(&rgba)
                });
                cx.spawn(async move |this, cx| {
                    let tint = task.await;
                    let _ = this.update(cx, |m, cx| {
                        if m.set_cover_tint(tint, cx) {
                            m.did("fondo: color de la portada");
                        }
                    });
                })
                .detach();
            }
            _ => {
                self.set_cover_tint(None, cx);
            }
        }
    }
}

/// Windows' folder picker for the download folder, or — in a test copy with
/// `BAKIN_FAKE_PICK_DL=a;b;…` — those paths one after another (the smoke picks two folders in a
/// row without a system dialog; `BAKIN_FAKE_PICK` keeps answering the other pickers).
pub fn pick_download_folder(cx: &mut gpui::App) -> futures::future::BoxFuture<'static, Option<PathBuf>> {
    use futures::FutureExt as _;
    use std::sync::atomic::{AtomicUsize, Ordering};
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    if crate::window::is_test_copy() {
        if let Ok(list) = std::env::var("BAKIN_FAKE_PICK_DL") {
            let all: Vec<&str> = list.split(';').filter(|p| !p.is_empty()).collect();
            if !all.is_empty() {
                let i = NEXT.fetch_add(1, Ordering::Relaxed).min(all.len() - 1);
                return futures::future::ready(Some(PathBuf::from(all[i]))).boxed();
            }
        }
    }
    super::pick_folder(t("Carpeta de descargas"), cx)
}

/// `hotkeys_get`'s list → (action, combination).
fn system_hotkeys(v: &Value) -> Vec<(String, String)> {
    v.as_array()
        .into_iter()
        .flatten()
        .filter_map(|h| Some((h.get("id")?.as_str()?.to_string(), h.get("combo").and_then(Value::as_str).unwrap_or("").to_string())))
        .collect()
}

/// `library-moves.json`'s last move (to undo), if any.
pub fn last_move(data_dir: &std::path::Path) -> Option<Value> {
    let v: Value = serde_json::from_str(&std::fs::read_to_string(data_dir.join("library-moves.json")).ok()?).ok()?;
    let ok = |k: &str| v.get(k).and_then(Value::as_str).is_some_and(|s| !s.is_empty());
    (ok("from") && ok("to")).then_some(v)
}

// ------------------------------------------------------------------ Descargas › Carpeta

/// Bakin's own folders in a download folder (a direct child with `.bakin-media.json`): only these
/// ever move.
pub fn bakin_folders(root: &std::path::Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(root)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().is_dir() && e.path().join(".bakin-media.json").is_file() && !e.file_name().to_string_lossy().ends_with(".bakin-moving"))
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    v.sort();
    v
}

impl MainWindow {
    /// A new download folder was picked (or typed): with Bakin's folders in the old one, ask
    /// whether to move them («Mover descargas» / «Solo cambiar la carpeta» / «Cancelar»).
    pub fn settings_out_dir(&mut self, to: PathBuf, cx: &mut Context<Self>) {
        let Some(s) = self.settings.as_mut() else { return };
        let from = PathBuf::from(s.get("out_dir").as_str().unwrap_or_default());
        if from == to {
            return;
        }
        let folders = bakin_folders(&from);
        if folders.is_empty() {
            self.settings_switch_out_dir(&to, cx);
        } else {
            s.move_ask = Some(MoveAsk { from, to, folders });
            cx.notify();
        }
    }

    /// «Solo cambiar la carpeta»: new downloads go there; what's in the old one stays.
    pub fn settings_switch_out_dir(&mut self, to: &std::path::Path, cx: &mut Context<Self>) {
        let data = self.host.data_dir();
        let writable = self.host.writable();
        let Some(s) = self.settings.as_mut() else { return };
        s.move_ask = None;
        let mut v = s.values.clone();
        match bakin_core::settings::set_out_dir(&data, &mut v, to) {
            Ok(()) => {
                if writable {
                    if let Err(e) = bakin_core::settings::save(&data, &v) {
                        s.note = Some(e.to_string().into());
                        cx.notify();
                        return;
                    }
                } else {
                    self.settings_mem = Some(v.clone());
                }
                s.values = v;
                s.note = Some(bakin_core::i18n::tr_vars("Las descargas nuevas van a {dir}.", &[("dir", &to.display())]).into());
                // the field shows it on the next frame (settings_view: an unfocused field follows)
                self.did(format!("carpeta de descargas {}", to.display()));
            }
            Err(e) => s.note = Some(t(&e)),
        }
        cx.notify();
    }

    /// «Mover descargas»: Bakin's folders go to the new one (copied and checked across drives),
    /// off the window's thread with its progress; then the folder changes and the move can be
    /// undone.
    pub fn settings_move(&mut self, undo: bool, cx: &mut Context<Self>) {
        let Some(mover) = self.host.mover() else {
            if let Some(s) = self.settings.as_mut() {
                s.move_ask = None;
                s.note = Some(t("Mover las descargas llega con la cola nativa; mientras, «Solo cambiar la carpeta»."));
            }
            cx.notify();
            return;
        };
        let data = self.host.data_dir();
        let Some(s) = self.settings.as_mut() else { return };
        let (from, to, only) = if undo {
            let Some(m) = s.last_move.clone() else { return };
            let moved: Vec<String> = m.get("moved").and_then(Value::as_array).into_iter().flatten().filter_map(|x| x.as_str().map(str::to_string)).collect();
            (PathBuf::from(m["to"].as_str().unwrap_or_default()), PathBuf::from(m["from"].as_str().unwrap_or_default()), Some(moved))
        } else {
            let Some(a) = s.move_ask.take() else { return };
            (a.from, a.to, None)
        };
        s.moving = Some((0.0, t("Moviendo descargas…")));
        let (tx, mut rx) = futures::channel::mpsc::unbounded::<(f32, String)>();
        let (f2, t2) = (from.clone(), to.clone());
        let job = cx.background_executor().spawn(async move {
            let progress = move |p: f32, what: String| {
                let _ = tx.unbounded_send((p, what));
            };
            mover(&f2, &t2, only.as_deref(), &progress)
        });
        cx.spawn(async move |this, cx| {
            use futures::StreamExt;
            let watch = async {
                while let Some((p, what)) = rx.next().await {
                    let _ = this.update(cx, |m, cx| {
                        if let Some(s) = m.settings.as_mut() {
                            s.moving = Some((p, what.into()));
                        }
                        cx.notify();
                    });
                }
            };
            let (r, _) = futures::join!(job, watch);
            let _ = this.update(cx, |m, cx| {
                if let Some(s) = m.settings.as_mut() {
                    s.moving = None;
                }
                match r {
                    Ok(moved) => {
                        let record = json!({"from": from.display().to_string(), "to": to.display().to_string(), "moved": moved});
                        let file = data.join("library-moves.json");
                        if undo {
                            let _ = std::fs::remove_file(&file);
                        } else {
                            let _ = bakin_core::write_json_atomic(&file, &record, Some(1));
                        }
                        m.settings_switch_out_dir(&to, cx);
                        if let Some(s) = m.settings.as_mut() {
                            s.last_move = if undo { None } else { Some(record) };
                            s.note = Some(if undo { t("Movido de vuelta.") } else { bakin_core::i18n::tr_vars("Descargas movidas a {dir}.", &[("dir", &to.display())]).into() });
                        }
                    }
                    Err(e) => {
                        if let Some(s) = m.settings.as_mut() {
                            s.note = Some(e.into());
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    // ------------------------------------------------------------------ Atajos

    pub fn settings_hotkey(&mut self, action: &str, combo: &str, cx: &mut Context<Self>) {
        // the app's system layer (β B2) registers them with Windows; without it (layer-1 tests,
        // the sample window) only `hotkeys.json` is written
        let r = if crate::system::get(cx).is_some() {
            let _ = crate::system::call("hotkeys_pause", json!({"paused": false}), cx);
            crate::system::call("hotkeys_set", json!({"action": action, "combo": combo}), cx).map(|v| {
                let warn = v.get("warning").and_then(Value::as_str).map(|w| (action.to_string(), t(w)));
                (system_hotkeys(v.get("list").unwrap_or(&Value::Null)), warn)
            })
        } else {
            self.host.hotkeys_pause(false);
            bakin_core::settings::hotkeys_set(&self.host.data_dir(), action, combo).map(|m| (m, None))
        };
        let Some(s) = self.settings.as_mut() else { return };
        s.recording = None;
        match r {
            Ok((map, warn)) => {
                s.hotkeys = map;
                s.hotkey_note = warn;
                self.host.hotkeys_changed();
                self.did(format!("atajo {action}={combo}"));
            }
            Err(e) => s.hotkey_note = Some((action.to_string(), t(&e))),
        }
        cx.notify();
    }

    pub fn settings_record(&mut self, action: Option<&str>, cx: &mut Context<Self>) {
        let Some(s) = self.settings.as_mut() else { return };
        s.rec_cancelled = action.is_none() && s.recording.is_some();
        s.recording = action.map(str::to_string);
        s.hotkey_note = None;
        if crate::system::get(cx).is_some() {
            let _ = crate::system::call("hotkeys_pause", json!({"paused": action.is_some()}), cx);
        } else {
            self.host.hotkeys_pause(action.is_some());
        }
        cx.notify();
    }

    /// The shortcuts as Configuración shows them: from the system layer if there is one.
    pub fn settings_hotkeys_load(&self, cx: &mut gpui::App) -> Vec<(String, String)> {
        match crate::system::call("hotkeys_get", json!({}), cx) {
            Ok(v) => system_hotkeys(&v),
            Err(_) => bakin_core::settings::hotkeys_load(&self.host.data_dir()),
        }
    }

    /// «Iniciar con Windows» from the system layer: `{status, on, note?}` (None without it).
    pub fn settings_autolaunch(&mut self, on: Option<bool>, cx: &mut Context<Self>) {
        let r = match on {
            Some(v) => crate::system::call("autolaunch_set", json!({"on": v}), cx),
            None => crate::system::call("autolaunch_get", json!({}), cx),
        };
        if let Some(s) = self.settings.as_mut() {
            match r {
                Ok(v) => s.autolaunch = Some(v),
                Err(e) if on.is_some() => s.note = Some(t(&e)),
                Err(_) => {}
            }
        }
        cx.notify();
    }

    // ------------------------------------------------------------------ Fondos de pantalla

    /// `wallpapers.json` (the rotation's file: `{paused, monitors: {key: Rot}, …}`), its other
    /// keys kept as they are.
    pub fn wallpapers_load(&self) -> Value {
        std::fs::read(self.host.data_dir().join("wallpapers.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).filter(Value::is_object).unwrap_or_else(|| json!({}))
    }

    /// Changes one monitor's rotation (`key` = «1920x1080», numbered when two share a size), or
    /// the pause (`key` None).
    pub fn wallpapers_set(&mut self, key: Option<&str>, change: Value, cx: &mut Context<Self>) {
        let mut cfg = self.wallpapers_load();
        match key {
            None => cfg["paused"] = change.get("paused").cloned().unwrap_or(json!(false)),
            Some(k) => {
                if !cfg["monitors"].is_object() {
                    cfg["monitors"] = json!({});
                }
                let rot = cfg["monitors"].get(k).cloned().unwrap_or_else(|| {
                    json!({"on": false, "source": {"kind": "favorites", "label": "Favoritas", "folders": [], "metas": []}, "every_min": 60, "order": "random", "fit": true, "daynight": false, "cover": false, "last_at": 0.0, "history": []})
                });
                let mut rot = rot;
                for (a, b) in change.as_object().into_iter().flatten() {
                    rot[a] = b.clone();
                }
                cfg["monitors"][k] = rot;
            }
        }
        if self.host.writable() {
            let path = self.host.data_dir().join("wallpapers.json");
            if let Err(e) = bakin_core::write_text_atomic(&path, &serde_json::to_string_pretty(&cfg).unwrap_or_default()) {
                if let Some(s) = self.settings.as_mut() {
                    s.note = Some(e.to_string().into());
                }
            }
        }
        self.did(format!("fondos {} {}", key.unwrap_or("pausa"), change));
        // the app's rotation reads the file again: a monitor just turned on (or given a new
        // source) shows its first photo now, and the tray's items follow (β part 2)
        let _ = crate::system::call("wallpaper_sync", json!({}), cx);
        cx.notify();
    }

    /// The monitors' keys (the rotation's: size, numbered when two share it).
    pub fn monitor_keys(&self, cx: &gpui::App) -> Vec<String> {
        let sizes = self.host.monitors().unwrap_or_else(|| {
            cx.displays().iter().map(|d| (f32::from(d.bounds().size.width) as i32, f32::from(d.bounds().size.height) as i32)).collect()
        });
        let mut seen: std::collections::HashMap<(i32, i32), usize> = std::collections::HashMap::new();
        sizes
            .into_iter()
            .map(|(w, h)| {
                let n = seen.entry((w, h)).or_insert(0);
                *n += 1;
                if *n == 1 { format!("{w}x{h}") } else { format!("{w}x{h}#{n}") }
            })
            .collect()
    }

    // ------------------------------------------------------------------ Cuentas

    /// Whether a Wallhaven key is saved (never the key) and the user.
    pub fn settings_wallhaven_account(&mut self, cx: &mut Context<Self>) {
        self.dl_do("wallhaven_account", json!({}), |m, r, cx| {
            if let (Some(s), Ok(v)) = (m.settings.as_mut(), r) {
                s.wh_account = Some(v);
            }
            cx.notify();
        }, cx);
    }

    /// «Guardar» the Wallhaven account: the key field is emptied whatever happens (it's never
    /// shown back).
    pub fn settings_wallhaven_save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(s) = self.settings.as_ref() else { return };
        let user = s.wh_user.as_ref().map(|i| i.read(cx).value().trim().to_string()).unwrap_or_default();
        let key = s.wh_key.as_ref().map(|i| i.read(cx).value().trim().to_string()).unwrap_or_default();
        if let Some(i) = s.wh_key.clone() {
            i.update(cx, |st, cx| st.set_value("", window, cx));
        }
        self.dl_do("wallhaven_account_set", json!({"user": user, "key": key}), |m, r, cx| {
            // like the web: a toast when it worked, the reason in the account's line when not
            let err = match r {
                Ok(v) if v.get("ok").and_then(Value::as_bool) != Some(false) => None,
                Ok(v) => Some(t(v.get("error").and_then(Value::as_str).unwrap_or("No se pudo guardar."))),
                Err(e) => Some(t(&e)),
            };
            match err {
                None => {
                    m.show_toast(t("Listo: cuenta de Wallhaven guardada."), cx);
                    m.settings_wallhaven_account(cx);
                }
                Some(e) => {
                    if let Some(s) = m.settings.as_mut() {
                        let mut a = s.wh_account.clone().filter(Value::is_object).unwrap_or(json!({}));
                        a["error"] = json!(e.to_string());
                        s.wh_account = Some(a);
                    }
                }
            }
            cx.notify();
        }, cx);
    }

    /// A cookies action (`cookies_take_incoming`, `cookies_delete_original`, `cookies_forget`…),
    /// then the state again.
    pub fn settings_cookies_do(&mut self, method: &str, params: Value, cx: &mut Context<Self>) {
        self.dl_do(method, params, |m, r, cx| {
            if let Some(s) = m.settings.as_mut() {
                s.note = match r {
                    Ok(v) if v.get("ok").and_then(Value::as_bool) == Some(false) => Some(t(v.get("error").and_then(Value::as_str).unwrap_or("No se pudo."))),
                    Ok(_) => None,
                    Err(e) => Some(t(&e)),
                };
            }
            m.settings_cookies(cx);
        }, cx);
    }
}
impl MainWindow {
    /// Esc with Configuración or the guide open but the focus outside them (on the window's own
    /// root, or nowhere): what their own Esc does. With the focus inside, they handle it
    /// themselves (a recorder or an open list gets it first).
    pub(super) fn settings_escape(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.settings.is_none() && self.welcome.is_none() {
            return false;
        }
        let root = self.focus.as_ref().is_some_and(|f| f.is_focused(window));
        if !(root || window.focused(cx).is_none()) {
            return false;
        }
        if self.welcome.is_some() {
            self.welcome_done(false, window, cx);
            return true;
        }
        // Presets or Herramientas over it: those go first
        if self.hub.is_some() {
            self.hub_back(cx);
            return true;
        }
        let Some(s) = self.settings.as_mut() else { return false };
        if s.recording.is_some() {
            return false;
        }
        if s.move_ask.take().is_some() {
            cx.notify();
            return true;
        }
        self.close_settings(cx);
        true
    }
}