//! Global shortcuts without Tauri (PLAN-1.0 β B2): the actions, `hotkeys.json` (the same file and
//! format the Tauri shell keeps: action → `"ctrl+shift+KeyG"`, `""` = none) and what Windows said
//! about each one. The keys themselves are taken by a [`Registrar`]: the app's real one
//! (`global-hotkey`, on GPUI's thread) or, in a test copy, [`FakeRegistrar`], which only writes
//! `%BAKIN_HOME%\hotkeys-registered.json` and never asks Windows for anything (a copy must never
//! steal the user's keys: QA C352).
//!
//! What the user wants from a shortcut is that it works with a game in front, and to know when it
//! doesn't. So a combination another program holds is **kept** (not refused): it shows as «la usa
//! otro programa», Bakin warns once at start and tries again later (C353); only a combination that
//! makes no sense (a letter alone, two actions on the same keys) is refused, with the reason.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};

/// (id, name shown in Configuración › Atajos, default): the Tauri shell's list, same order.
pub const ACTIONS: [(&str, &str, &str); 7] = [
    ("gaming", "Modo gaming: modo mínimo encima de todo, el mouse pasa a través", "ctrl+shift+KeyG"),
    ("mini", "Modo mínimo (abrir o volver a la ventana)", ""),
    ("toggle", "Reproducir o pausar", ""),
    ("next", "Tema siguiente", ""),
    ("prev", "Tema anterior", ""),
    ("wallpaper", "Siguiente fondo de pantalla", ""),
    ("show", "Mostrar Bakin", ""),
];

pub const FILE: &str = "hotkeys.json";
/// A test copy's stand-in for Windows: what it would have registered.
pub const FAKE_FILE: &str = "hotkeys-registered.json";
/// In a test copy, combinations to treat as held by another program (comma-separated).
pub const FAKE_TAKEN_ENV: &str = "BAKIN_FAKE_HOTKEYS_TAKEN";

const MODS: [&str; 4] = ["ctrl", "alt", "shift", "super"];

/// A combination in the shortcut plugin's spelling, made canonical: modifiers in a fixed order
/// (`ctrl`, `alt`, `shift`, `super`), then a `KeyboardEvent.code` (`KeyG`, `Digit1`, `F5`…).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Combo {
    pub mods: Vec<&'static str>,
    pub key: String,
}

/// Keys that make sense alone: nobody types them (F13–F24, media keys).
fn lone_key_ok(key: &str) -> bool {
    key.starts_with("Media") || key.starts_with("Audio") || key.strip_prefix('F').and_then(|n| n.parse::<u32>().ok()).is_some_and(|n| (13..=24).contains(&n))
}

fn known_key(key: &str) -> bool {
    let one = |p: &str, ok: fn(char) -> bool| key.strip_prefix(p).is_some_and(|r| r.chars().count() == 1 && r.chars().all(ok));
    one("Key", |c| c.is_ascii_uppercase())
        || one("Digit", |c| c.is_ascii_digit())
        || one("Numpad", |c| c.is_ascii_digit())
        || key.strip_prefix('F').and_then(|n| n.parse::<u32>().ok()).is_some_and(|n| (1..=24).contains(&n))
        || [
            "Space", "Enter", "Tab", "Backspace", "Delete", "Insert", "Home", "End", "PageUp", "PageDown", "ArrowUp", "ArrowDown",
            "ArrowLeft", "ArrowRight", "Minus", "Equal", "BracketLeft", "BracketRight", "Backslash", "Semicolon", "Quote", "Comma",
            "Period", "Slash", "Backquote", "PrintScreen", "Pause", "MediaPlayPause", "MediaTrackNext", "MediaTrackPrevious",
            "MediaStop", "AudioVolumeUp", "AudioVolumeDown", "AudioVolumeMute", "NumpadAdd", "NumpadSubtract", "NumpadMultiply",
            "NumpadDivide", "NumpadDecimal", "NumpadEnter",
        ]
        .contains(&key)
}

impl Combo {
    /// `"Ctrl+Shift+KeyG"`, `"control+shift+g"`… → the canonical combination. A letter or digit
    /// may be written bare (`g`, `1`). Err says why, in the user's words.
    pub fn parse(text: &str) -> Result<Combo, String> {
        let parts: Vec<&str> = text.split('+').map(str::trim).filter(|p| !p.is_empty()).collect();
        let Some((last, rest)) = parts.split_last() else { return Err("Esa combinación está vacía.".into()) };
        let mut mods = Vec::new();
        for m in rest {
            let m = match m.to_ascii_lowercase().as_str() {
                "ctrl" | "control" | "cmdorctrl" | "commandorcontrol" => "ctrl",
                "alt" | "option" => "alt",
                "shift" => "shift",
                "super" | "win" | "meta" | "cmd" | "command" => "super",
                _ => return Err(format!("«{m}» no es una tecla modificadora (Ctrl, Alt, Shift o Win).")),
            };
            if !mods.contains(&m) {
                mods.push(m);
            }
        }
        mods.sort_by_key(|m| MODS.iter().position(|x| x == m));
        let key = match last.len() {
            1 if last.chars().all(|c| c.is_ascii_alphabetic()) => format!("Key{}", last.to_ascii_uppercase()),
            1 if last.chars().all(|c| c.is_ascii_digit()) => format!("Digit{last}"),
            _ => last.to_string(),
        };
        if !known_key(&key) {
            return Err(format!("Bakin no conoce la tecla «{last}»."));
        }
        if mods.is_empty() && !lone_key_ok(&key) {
            return Err("Esa combinación no sirve: usa Ctrl, Alt o Shift con una tecla.".into());
        }
        if mods == ["shift"] && !lone_key_ok(&key) && !key.starts_with('F') {
            return Err("Shift con una letra es escribir en mayúscula: suma Ctrl o Alt.".into());
        }
        Ok(Combo { mods, key })
    }

    /// The plugin's spelling (`ctrl+shift+KeyG`), what `hotkeys.json` keeps and `global-hotkey` parses.
    pub fn code(&self) -> String {
        let mut s: Vec<String> = self.mods.iter().map(|m| m.to_string()).collect();
        s.push(self.key.clone());
        s.join("+")
    }

    /// How it reads in the window: `Ctrl+Shift+G`.
    pub fn label(&self) -> String {
        let mut s: Vec<String> = self
            .mods
            .iter()
            .map(|m| match *m {
                "ctrl" => "Ctrl".to_string(),
                "alt" => "Alt".to_string(),
                "shift" => "Shift".to_string(),
                _ => "Win".to_string(),
            })
            .collect();
        let k = &self.key;
        let shown = k.strip_prefix("Key").or_else(|| k.strip_prefix("Digit")).unwrap_or(k);
        s.push(shown.to_string());
        s.join("+")
    }
}

/// Why Windows didn't give a combination to Bakin.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RegError {
    /// another program (or another Bakin) holds it
    Taken,
    /// anything else Windows said
    Other(String),
}

/// What takes the keys from Windows. The app's real one wraps `global-hotkey`; a test copy gets
/// [`FakeRegistrar`] through [`pick`], so the real one is never even built there.
pub trait Registrar {
    fn register(&mut self, code: &str) -> Result<(), RegError>;
    fn unregister(&mut self, code: &str);
    /// `"windows"` or `"fake"` (shown by the probe; the smoke checks a copy says `"fake"`).
    fn kind(&self) -> &'static str;
}

/// A test copy (`BAKIN_HOME` set and not empty).
pub fn is_test_copy() -> bool {
    std::env::var_os("BAKIN_HOME").is_some_and(|v| !v.is_empty())
}

/// The registrar for this process: in a test copy always the fake one (the real constructor is
/// not called), else `real()`.
pub fn pick(real: impl FnOnce() -> Box<dyn Registrar>) -> Box<dyn Registrar> {
    match std::env::var_os("BAKIN_HOME").filter(|v| !v.is_empty()) {
        Some(home) => Box::new(FakeRegistrar::new(PathBuf::from(home), std::env::var(FAKE_TAKEN_ENV).unwrap_or_default())),
        None => real(),
    }
}

/// Registers nothing with Windows: keeps the list in `<home>/hotkeys-registered.json`.
pub struct FakeRegistrar {
    file: PathBuf,
    taken: Vec<String>,
    held: Vec<String>,
}

impl FakeRegistrar {
    pub fn new(home: PathBuf, taken: String) -> Self {
        let taken = taken.split(',').filter_map(|c| Combo::parse(c).ok()).map(|c| c.code()).collect();
        let me = FakeRegistrar { file: home.join(FAKE_FILE), taken, held: Vec::new() };
        me.write();
        me
    }
    fn write(&self) {
        let _ = crate::write_json_atomic(&self.file, &json!({ "registrar": "fake", "registered": self.held }), Some(2));
    }
}

impl Registrar for FakeRegistrar {
    fn register(&mut self, code: &str) -> Result<(), RegError> {
        if self.taken.iter().any(|t| t == code) {
            return Err(RegError::Taken);
        }
        if !self.held.iter().any(|h| h == code) {
            self.held.push(code.to_string());
            self.write();
        }
        Ok(())
    }
    fn unregister(&mut self, code: &str) {
        self.held.retain(|h| h != code);
        self.write();
    }
    fn kind(&self) -> &'static str {
        "fake"
    }
}

/// Each action's state, as Configuración › Atajos shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum State {
    /// no combination set
    None,
    /// Bakin has it
    Active,
    /// another program holds it: kept, retried, warned about
    Taken,
    /// saved but unreadable (an old or hand-edited file)
    Invalid,
    /// let go while a combination is being recorded
    Paused,
}

impl State {
    pub fn as_str(&self) -> &'static str {
        match self {
            State::None => "none",
            State::Active => "active",
            State::Taken => "taken",
            State::Invalid => "invalid",
            State::Paused => "paused",
        }
    }
}

/// action → combination ("" = none), the defaults filled in; a missing or broken file = defaults.
pub fn load(data_dir: &Path) -> BTreeMap<String, String> {
    let saved: BTreeMap<String, String> = std::fs::read_to_string(data_dir.join(FILE)).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
    ACTIONS.iter().map(|(id, _, default)| (id.to_string(), saved.get(*id).cloned().unwrap_or_else(|| default.to_string()))).collect()
}

fn save(data_dir: &Path, map: &BTreeMap<String, String>) -> std::io::Result<()> {
    let v: serde_json::Map<String, Value> = map.iter().map(|(k, c)| (k.clone(), Value::String(c.clone()))).collect();
    crate::write_json_atomic(&data_dir.join(FILE), &Value::Object(v), Some(2))
}

/// What a change answered: saved, maybe with a warning for the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SetOutcome {
    pub state: State,
    /// e.g. «Esa combinación ya la usa otro programa…»: saved anyway
    pub warning: Option<String>,
}

/// The shortcuts of one Bakin: the saved map, the registrar and what it answered.
pub struct Hotkeys {
    data_dir: PathBuf,
    reg: Box<dyn Registrar>,
    /// canonical code → action, for what Bakin holds now
    held: BTreeMap<String, String>,
    states: BTreeMap<String, State>,
    paused: bool,
}

impl Hotkeys {
    pub fn new(data_dir: &Path, reg: Box<dyn Registrar>) -> Self {
        let mut me = Hotkeys { data_dir: data_dir.to_path_buf(), reg, held: BTreeMap::new(), states: BTreeMap::new(), paused: false };
        me.apply();
        me
    }

    pub fn registrar(&self) -> &'static str {
        self.reg.kind()
    }

    fn release_all(&mut self) {
        let codes: Vec<String> = self.held.keys().cloned().collect();
        for c in codes {
            self.reg.unregister(&c);
        }
        self.held.clear();
    }

    /// Lets everything go and takes every saved combination again (at start, after a change,
    /// after recording, and to retry the taken ones).
    pub fn apply(&mut self) {
        self.release_all();
        self.states.clear();
        for (action, text) in load(&self.data_dir) {
            let state = if text.is_empty() {
                State::None
            } else if self.paused {
                State::Paused
            } else {
                match Combo::parse(&text) {
                    Err(_) => State::Invalid,
                    Ok(c) if self.held.contains_key(&c.code()) => State::Invalid, // two actions on one: the first wins
                    Ok(c) => match self.reg.register(&c.code()) {
                        Ok(()) => {
                            self.held.insert(c.code(), action.clone());
                            State::Active
                        }
                        Err(_) => State::Taken,
                    },
                }
            };
            self.states.insert(action, state);
        }
    }

    /// Tries the taken ones again (cheap: nothing changes if none is taken).
    pub fn retry_taken(&mut self) -> bool {
        if self.paused || !self.states.values().any(|s| *s == State::Taken) {
            return false;
        }
        self.apply();
        true
    }

    /// The action a pressed combination runs (the registrar's code).
    pub fn action_for(&self, code: &str) -> Option<&str> {
        self.held.get(code).map(String::as_str)
    }

    pub fn state(&self, action: &str) -> State {
        self.states.get(action).cloned().unwrap_or(State::None)
    }

    /// The actions whose combination another program holds (for the warning at start).
    pub fn taken(&self) -> Vec<(String, String)> {
        let map = load(&self.data_dir);
        self.states
            .iter()
            .filter(|(_, s)| **s == State::Taken)
            .map(|(a, _)| (a.clone(), map.get(a).and_then(|c| Combo::parse(c).ok()).map(|c| c.label()).unwrap_or_default()))
            .collect()
    }

    /// For «Atajos de teclado»: each action, its combination and its state.
    pub fn list(&self) -> Value {
        let map = load(&self.data_dir);
        json!(ACTIONS
            .iter()
            .map(|(id, name, default)| {
                let combo = map.get(*id).cloned().unwrap_or_default();
                let label = Combo::parse(&combo).map(|c| c.label()).unwrap_or_default();
                let state = self.state(id);
                json!({ "id": id, "name": crate::i18n::tr(name), "combo": combo, "label": label, "default": default,
                        "state": state.as_str(), "active": matches!(state, State::Active | State::None) })
            })
            .collect::<Vec<_>>())
    }

    /// Sets (or clears, with "") an action's combination. Refused only when the action doesn't
    /// exist, the combination makes no sense, or another action of Bakin has it. Held by another
    /// program: saved anyway, with a warning (Bakin takes it when it's free).
    pub fn set(&mut self, action: &str, text: &str) -> Result<SetOutcome, String> {
        if !ACTIONS.iter().any(|(id, _, _)| *id == action) {
            return Err("Esa acción no existe.".into());
        }
        let text = text.trim();
        let mut map = load(&self.data_dir);
        let code = if text.is_empty() {
            String::new()
        } else {
            let c = Combo::parse(text)?;
            if let Some((other, _)) = map.iter().find(|(a, t)| a.as_str() != action && Combo::parse(t).is_ok_and(|o| o == c)) {
                let name = ACTIONS.iter().find(|(id, _, _)| id == other).map(|a| a.1).unwrap_or("");
                return Err(format!("{} ya es de otra acción de Bakin: «{}».", c.label(), crate::i18n::tr(name)));
            }
            c.code()
        };
        map.insert(action.to_string(), code.clone());
        save(&self.data_dir, &map).map_err(|e| e.to_string())?;
        self.apply();
        let state = self.state(action);
        let warning = (state == State::Taken).then(|| {
            let label = Combo::parse(&code).map(|c| c.label()).unwrap_or_default();
            crate::i18n::tr("{combo} ya la usa otro programa: queda guardada y Bakin la toma cuando se libere. Mientras, puedes elegir otra.").replace("{combo}", &label)
        });
        Ok(SetOutcome { state, warning })
    }

    /// While the window records a combination Windows would swallow a held one: let them all go
    /// for that moment (`true`), take them back after (`false`).
    pub fn pause(&mut self, paused: bool) {
        self.paused = paused;
        self.apply();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A registrar that records calls and refuses `taken`.
    struct Rec {
        taken: Vec<String>,
        log: std::rc::Rc<std::cell::RefCell<Vec<String>>>,
    }
    impl Registrar for Rec {
        fn register(&mut self, code: &str) -> Result<(), RegError> {
            self.log.borrow_mut().push(format!("+{code}"));
            if self.taken.iter().any(|t| t == code) {
                Err(RegError::Taken)
            } else {
                Ok(())
            }
        }
        fn unregister(&mut self, code: &str) {
            self.log.borrow_mut().push(format!("-{code}"));
        }
        fn kind(&self) -> &'static str {
            "rec"
        }
    }

    fn rec(taken: &[&str]) -> (Box<dyn Registrar>, std::rc::Rc<std::cell::RefCell<Vec<String>>>) {
        let log = std::rc::Rc::default();
        (Box::new(Rec { taken: taken.iter().map(|s| s.to_string()).collect(), log: std::rc::Rc::clone(&log) }), log)
    }

    #[test]
    fn combinations_read_like_the_plugin_and_the_recorder() {
        let c = Combo::parse("Ctrl+Shift+KeyG").unwrap();
        assert_eq!(c.code(), "ctrl+shift+KeyG");
        assert_eq!(c.label(), "Ctrl+Shift+G");
        assert_eq!(Combo::parse("shift+control+g").unwrap(), c, "order and spelling don't matter");
        assert_eq!(Combo::parse("alt+1").unwrap().code(), "alt+Digit1");
        assert_eq!(Combo::parse("F13").unwrap().code(), "F13");
        assert_eq!(Combo::parse("MediaPlayPause").unwrap().code(), "MediaPlayPause");
        assert!(Combo::parse("KeyG").is_err(), "a letter alone would steal typing");
        assert!(Combo::parse("shift+KeyG").is_err(), "a capital letter");
        assert!(Combo::parse("ctrl+hyper+KeyG").is_err());
        assert!(Combo::parse("ctrl+Banana").is_err());
        assert!(Combo::parse("").is_err());
        for (_, _, d) in ACTIONS {
            if !d.is_empty() {
                assert_eq!(Combo::parse(d).unwrap().code(), d, "the defaults are canonical");
            }
        }
    }

    #[test]
    fn the_tauri_file_is_read_as_is_and_defaults_fill_in() {
        let t = tempfile::tempdir().unwrap();
        std::fs::write(t.path().join(FILE), r#"{"toggle": "ctrl+alt+KeyP", "show": ""}"#).unwrap();
        let m = load(t.path());
        assert_eq!(m["toggle"], "ctrl+alt+KeyP");
        assert_eq!(m["gaming"], "ctrl+shift+KeyG");
        assert_eq!(m["show"], "");
        std::fs::write(t.path().join(FILE), "{broken").unwrap();
        assert_eq!(load(t.path())["gaming"], "ctrl+shift+KeyG");
    }

    #[test]
    fn a_combination_another_program_holds_is_kept_and_warned_about() {
        let t = tempfile::tempdir().unwrap();
        let (reg, log) = rec(&["ctrl+shift+KeyG", "ctrl+alt+KeyP"]);
        let mut h = Hotkeys::new(t.path(), reg);
        assert_eq!(h.state("gaming"), State::Taken, "the default is held by someone else");
        assert_eq!(h.taken(), vec![("gaming".to_string(), "Ctrl+Shift+G".to_string())]);
        let out = h.set("toggle", "ctrl+alt+p").unwrap();
        assert_eq!(out.state, State::Taken);
        assert!(out.warning.unwrap().contains("Ctrl+Alt+P"));
        assert_eq!(load(t.path())["toggle"], "ctrl+alt+KeyP", "saved anyway");
        let out = h.set("next", "ctrl+alt+KeyN").unwrap();
        assert_eq!((out.state, out.warning), (State::Active, None));
        assert_eq!(h.action_for("ctrl+alt+KeyN"), Some("next"));
        assert!(log.borrow().iter().any(|l| l == "+ctrl+alt+KeyN"));
    }

    #[test]
    fn two_actions_never_share_keys_and_nonsense_is_refused() {
        let t = tempfile::tempdir().unwrap();
        let (reg, _) = rec(&[]);
        let mut h = Hotkeys::new(t.path(), reg);
        let e = h.set("show", "ctrl+shift+g").unwrap_err();
        assert!(e.contains("Ctrl+Shift+G") && e.contains("Modo gaming"), "{e}");
        assert!(h.set("show", "g").is_err());
        assert!(h.set("nope", "ctrl+KeyX").is_err());
        assert_eq!(h.set("gaming", "").unwrap().state, State::None, "«Sin atajo»");
        assert_eq!(load(t.path())["gaming"], "");
        assert_eq!(h.set("show", "ctrl+shift+g").unwrap().state, State::Active, "now free");
    }

    #[test]
    fn recording_lets_every_key_go_and_takes_them_back() {
        let t = tempfile::tempdir().unwrap();
        let (reg, log) = rec(&[]);
        let mut h = Hotkeys::new(t.path(), reg);
        assert_eq!(h.action_for("ctrl+shift+KeyG"), Some("gaming"));
        h.pause(true);
        assert_eq!(h.action_for("ctrl+shift+KeyG"), None);
        assert_eq!(h.state("gaming"), State::Paused);
        assert_eq!(log.borrow().last().map(String::as_str), Some("-ctrl+shift+KeyG"));
        h.pause(false);
        assert_eq!(h.state("gaming"), State::Active);
    }

    #[test]
    fn a_taken_key_is_retried_and_taken_when_free() {
        let t = tempfile::tempdir().unwrap();
        let home = t.path().join("home");
        std::fs::create_dir_all(&home).unwrap();
        let mut fake = FakeRegistrar::new(home.clone(), "ctrl+shift+g".into());
        assert_eq!(fake.register("ctrl+shift+KeyG"), Err(RegError::Taken));
        fake.taken.clear();
        let mut h = Hotkeys::new(t.path(), Box::new(fake));
        assert_eq!(h.state("gaming"), State::Active);
        assert!(!h.retry_taken(), "nothing to retry");
        let written: Value = serde_json::from_str(&std::fs::read_to_string(home.join(FAKE_FILE)).unwrap()).unwrap();
        assert_eq!(written["registrar"], "fake");
        assert_eq!(written["registered"][0], "ctrl+shift+KeyG");
        assert_eq!(h.registrar(), "fake");
    }

    #[test]
    fn a_test_copy_never_builds_the_real_registrar() {
        // the env var is process-wide: this test only reads it when it's already set (the
        // smoke and `cargo test` from a test copy); the code path is the same `pick`
        if is_test_copy() {
            let r = pick(|| panic!("the real registrar in a test copy"));
            assert_eq!(r.kind(), "fake");
        }
        let src = include_str!("hotkeys.rs");
        let body = &src[src.find("pub fn pick").unwrap()..];
        let body = &body[..body.find("\n}\n").unwrap()];
        assert!(body.find("BAKIN_HOME").unwrap() < body.find("real()").unwrap(), "the copy is checked first");
    }
}
