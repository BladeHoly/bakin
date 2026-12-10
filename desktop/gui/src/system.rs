//! What the windows ask of the system layer that replaces Tauri (PLAN-1.0 β B2): the tray, the
//! global shortcuts, «Iniciar con Windows» and the updater live in the app (`desktop/app/src/
//! system.rs`); a screen reaches them through this one entry, a GPUI global, by method name with
//! JSON in and out (the same calls the test probe makes with `POST /system`).
//!
//! | method | params | answer |
//! |---|---|---|
//! | `app_info` | | `{version, exe, test_copy, registrar, autolaunch_store, tray}` |
//! | `hotkeys_get` | | `[{id, name, combo, label, default, state: none\|active\|taken\|invalid\|paused, active}]` |
//! | `hotkeys_set` | `{action, combo}` (`""` = «Sin atajo») | `{list, state, warning?}`; Err = refused, with why |
//! | `hotkeys_pause` | `{paused}` | while the recorder listens (`bakin::hotkey`) |
//! | `autolaunch_get` / `autolaunch_set` | `{on}` | `{status: off\|on\|disabled_by_windows\|missing\|elsewhere, on, note?, path?}` |
//! | `update_status` | | `{state, version?, notes?, progress?, message?, last?, auto, at_quit, music, busy}` |
//! | `update_check` | | the status after looking (by hand: always goes, even a version that failed) |
//! | `update_install` | `{confirm_music?}` | `{needs_confirm: "music", message}` while music plays, else Bakin closes and updates |
//! | `update_settings` | `{auto?, at_quit?}` | the status |
//! | `notices` | | texts to tell once (a shortcut taken by another program, how the last update went) |
//!
//! For Configuración (B): «Atajos» uses `hotkeys_*` with the recorder; General › «Iniciar con
//! Windows» uses `autolaunch_*` and shows `note` under the switch; Novedades (P10) shows the
//! update pill from `update_status` and asks with `update_install`.

use std::rc::Rc;

use gpui::{App, Global};
use serde_json::Value;

pub trait System {
    fn call(&self, method: &str, params: Value, cx: &mut App) -> Result<Value, String>;
    /// Whether a tray icon exists (closing the window then hides it instead of minimizing).
    fn has_tray(&self) -> bool;
}

struct Installed(Rc<dyn System>);

impl Global for Installed {}

pub fn install(s: Rc<dyn System>, cx: &mut App) {
    cx.set_global(Installed(s));
}

pub fn get(cx: &App) -> Option<Rc<dyn System>> {
    cx.try_global::<Installed>().map(|i| i.0.clone())
}

/// Calls the system layer; Err when there is none (the gallery, layer-1 tests).
pub fn call(method: &str, params: Value, cx: &mut App) -> Result<Value, String> {
    match get(cx) {
        Some(s) => s.call(method, params, cx),
        None => Err("sin capa de sistema".into()),
    }
}

pub fn has_tray(cx: &App) -> bool {
    get(cx).is_some_and(|s| s.has_tray())
}

// ------------------------------------------------------------------ what the app tells the screens

/// What the app keeps the screens up to date with (β part 2), by name: `update` (the updater's
/// status, for the top bar's pill and its dialog), `rotation` (each monitor's rotation, for
/// Configuración › Fondos). Set by the app as things change; read while drawing (no call).
#[derive(Default)]
struct Info(std::collections::HashMap<&'static str, Value>);

impl Global for Info {}

pub fn set_info(key: &'static str, v: Value, cx: &mut App) {
    if cx.try_global::<Info>().is_none() {
        cx.set_global(Info::default());
    }
    cx.global_mut::<Info>().0.insert(key, v);
    cx.refresh_windows();
}

pub fn info(key: &str, cx: &App) -> Option<Value> {
    cx.try_global::<Info>().and_then(|i| i.0.get(key).cloned())
}
