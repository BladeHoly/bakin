//! The main window's remembered state (`main_window::Prefs`) on `ui-state.json` (A12).
//!
//! `bakin_core::ui_state::Store` in the data folder (the user's, or a test copy's `BAKIN_HOME`),
//! written 400 ms after the last change and on exit. Since β B3 the native app is the installed
//! one and the file's one writer (RYP §7): a 0.24 user's file (the Tauri app wrote it, with the
//! web's values) is read as it is, so the window opens on their view and sidebar, and kept.

use std::rc::Rc;
use std::time::Duration;

use bakin_core::ui_state::Store;
use bakin_ui::main_window::Prefs;

struct Saved(Store);

impl Prefs for Saved {
    fn get(&self, key: &str) -> Option<String> {
        self.0.get(key)
    }
    fn set(&self, key: &str, value: &str) {
        if self.0.get(key).as_deref() != Some(value) {
            self.0.set(key, value);
        }
    }
    fn flush(&self) {
        let _ = self.0.flush();
    }
}

pub fn open() -> Rc<dyn Prefs> {
    let dir = bakin_core::paths::data_dir();
    let _ = std::fs::create_dir_all(&dir);
    Rc::new(Saved(Store::open(&dir, Duration::from_millis(400))))
}
