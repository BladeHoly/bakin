//! Configuración's settings file, `ui-settings.json` (`service.load_settings` / `save_settings` /
//! `settings_set`, PLAN-1.0 α7 P7): the same keys, defaults, limits and bytes as the engine, so
//! either one can read what the other wrote.
//!
//! * [`load`]: the defaults with the file's known keys on top (unknown keys are ignored, like
//!   Python's `if k in DEFAULT_SETTINGS`).
//! * [`set`]: only [`SETTABLE`] keys, each cleaned like Python's lambdas (C93: the catalogue's
//!   hourly limit at most 1000, its covers a bool; `out_dir` can't be set this way).
//! * [`save`]: only the known keys plus the version stamp, written atomically.
//!
//! Also here, because Configuración shows them: the global shortcuts' file (`hotkeys.json`, the
//! shell's own format: action → combination) and the activity log's size.

use std::path::{Path, PathBuf};

use serde_json::{json, Map, Value};

pub const FILE: &str = "ui-settings.json";
/// `migrate.stamp("ui-settings.json", …)`: the file's version.
pub const VERSION: u64 = 1;

/// The keys in `DEFAULT_SETTINGS`, in its order (the file is written in this order).
pub const KEYS: [&str; 12] = [
    "out_dir",
    "wallhaven_user",
    "musicbrainz",
    "catalog_hourly",
    "catalog_covers",
    "loudness_mode",
    "loudness_preamp",
    "lyrics_online",
    "lyrics_beside",
    "lan_enabled",
    "lan_port",
    "lang",
];

/// What `settings_set` accepts (`Service.SETTABLE`).
pub const SETTABLE: [&str; 10] = [
    "catalog_hourly",
    "catalog_covers",
    "loudness_mode",
    "loudness_preamp",
    "lyrics_online",
    "lyrics_beside",
    "lan_enabled",
    "lan_port",
    "lang",
    "musicbrainz",
];

pub fn path(data_dir: &Path) -> PathBuf {
    data_dir.join(FILE)
}

/// `user_downloads_dir()`: Windows' Downloads folder of this user; a test copy's
/// `<BAKIN_HOME>/Descargas` (QA C480).
pub fn downloads_dir() -> PathBuf {
    if let Some(h) = crate::paths::test_home() {
        return crate::paths::test_downloads(&h);
    }
    std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")).map(PathBuf::from).unwrap_or_default().join("Downloads")
}

/// `DEFAULT_SETTINGS`.
pub fn defaults() -> Map<String, Value> {
    let mut m = Map::new();
    m.insert("out_dir".into(), json!(downloads_dir().display().to_string()));
    m.insert("wallhaven_user".into(), json!(""));
    m.insert("musicbrainz".into(), json!(false));
    m.insert("catalog_hourly".into(), json!(100));
    m.insert("catalog_covers".into(), json!(true));
    m.insert("loudness_mode".into(), json!("off"));
    m.insert("loudness_preamp".into(), json!(0.0));
    m.insert("lyrics_online".into(), json!(false));
    m.insert("lyrics_beside".into(), json!(true));
    m.insert("lan_enabled".into(), json!(false));
    m.insert("lan_port".into(), json!(4533));
    m.insert("lang".into(), json!("es"));
    m
}

/// `load_settings()`: the defaults, with the file's known keys over them. A missing or broken
/// file is the defaults.
pub fn load(data_dir: &Path) -> Map<String, Value> {
    let mut s = defaults();
    if let Some(Value::Object(file)) = std::fs::read(path(data_dir)).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok()) {
        for (k, v) in file {
            if KEYS.contains(&k.as_str()) {
                s.insert(k, v);
            }
        }
    }
    s
}

/// `save_settings(s)`: the known keys (defaults for missing ones) and the version, atomically.
pub fn save(data_dir: &Path, s: &Map<String, Value>) -> std::io::Result<()> {
    let d = defaults();
    let mut out = Map::new();
    out.insert("_v".into(), json!(VERSION));
    for k in KEYS {
        out.insert(k.into(), s.get(k).cloned().unwrap_or_else(|| d[k].clone()));
    }
    crate::write_json_atomic(&path(data_dir), &Value::Object(out), Some(1))
}

fn py_bool(v: &Value) -> bool {
    match v {
        Value::Bool(b) => *b,
        Value::Null => false,
        Value::Number(n) => n.as_f64().is_some_and(|x| x != 0.0),
        Value::String(s) => !s.is_empty(),
        Value::Array(a) => !a.is_empty(),
        Value::Object(o) => !o.is_empty(),
    }
}

/// Python's `int(v)` for what a page sends: numbers (floats truncated) and integer strings.
fn py_int(v: &Value) -> Option<i64> {
    match v {
        Value::Bool(b) => Some(*b as i64),
        Value::Number(n) => n.as_i64().or_else(|| n.as_f64().filter(|f| f.is_finite()).map(|f| f.trunc() as i64)),
        Value::String(s) => s.trim().parse().ok(),
        _ => None,
    }
}

fn py_float(v: &Value) -> Option<f64> {
    match v {
        Value::Bool(b) => Some(*b as i64 as f64),
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.trim().parse().ok().filter(|f: &f64| f.is_finite()),
        _ => None,
    }
}

/// One key cleaned like `Service.SETTABLE` (None: an invalid value, `Valor inválido para {k}.`).
pub fn clean(key: &str, v: &Value) -> Option<Value> {
    Some(match key {
        "catalog_hourly" => json!(py_int(v)?.clamp(0, 1000)),
        "catalog_covers" | "lyrics_online" | "lyrics_beside" | "lan_enabled" | "musicbrainz" => json!(py_bool(v)),
        "loudness_mode" => json!(match v.as_str() {
            Some(m @ ("off" | "track" | "album")) => m,
            _ => "off",
        }),
        "loudness_preamp" => json!(py_float(v)?.clamp(0.0, 6.0)),
        "lan_port" => {
            let p = py_int(v)?;
            json!(if (1024..=65535).contains(&p) { p } else { 4533 })
        }
        "lang" => json!(match v.as_str() {
            Some(l @ ("auto" | "es" | "en")) => l,
            _ => "es",
        }),
        _ => return None,
    })
}

/// `settings_set(changes)`: the settable keys cleaned, the rest ignored; saved. Answers the
/// settings after (all of them), or the engine's error for a value that isn't one.
pub fn set(data_dir: &Path, changes: &Map<String, Value>) -> Result<Map<String, Value>, String> {
    let mut s = load(data_dir);
    apply(&mut s, changes)?;
    save(data_dir, &s).map_err(|e| e.to_string())?;
    Ok(s)
}

/// [`set`] on a map in memory (a window that may not write the user's file yet).
pub fn apply(s: &mut Map<String, Value>, changes: &Map<String, Value>) -> Result<(), String> {
    for (k, v) in changes {
        if SETTABLE.contains(&k.as_str()) {
            let c = clean(k, v).ok_or_else(|| format!("Valor inválido para {k}."))?;
            s.insert(k.clone(), c);
        }
    }
    Ok(())
}

/// `set_out_dir` without a move: the download folder only (absolute, never inside the data
/// folder, like `relocate.check_target`'s first rules).
pub fn set_out_dir(data_dir: &Path, s: &mut Map<String, Value>, dir: &Path) -> Result<(), String> {
    if !dir.is_absolute() {
        return Err("Elige una carpeta completa (con su unidad).".into());
    }
    if crate::paths::is_private(dir, data_dir) {
        return Err("Esa carpeta es la de los datos de Bakin: elige otra.".into());
    }
    s.insert("out_dir".into(), json!(dir.display().to_string()));
    Ok(())
}

// ------------------------------------------------------------------ first run

/// What tells a used Bakin from a new one (`Service.USED_MARKS`).
pub const USED_MARKS: [&str; 5] = ["ui-settings.json", "media.json", "queue.json", "follows.json", "music"];

/// A new Bakin: none of [`USED_MARKS`] in the data folder (the welcome shows).
pub fn first_run(data_dir: &Path) -> bool {
    !USED_MARKS.iter().any(|m| data_dir.join(m).exists())
}

// ------------------------------------------------------------------ hotkeys.json

pub const HOTKEYS_FILE: &str = "hotkeys.json";

/// (id, name shown, default combination): the shell's `ACTIONS`, same order.
pub const HOTKEY_ACTIONS: [(&str, &str, &str); 7] = [
    ("gaming", "Modo gaming: modo mínimo encima de todo, el mouse pasa a través", "ctrl+shift+KeyG"),
    ("mini", "Modo mínimo (abrir o volver a la ventana)", ""),
    ("toggle", "Reproducir o pausar", ""),
    ("next", "Tema siguiente", ""),
    ("prev", "Tema anterior", ""),
    ("wallpaper", "Siguiente fondo de pantalla", ""),
    ("show", "Mostrar Bakin", ""),
];

/// action → combination (`""` = none), the defaults filled in.
pub fn hotkeys_load(data_dir: &Path) -> Vec<(String, String)> {
    let saved: Map<String, Value> = std::fs::read(data_dir.join(HOTKEYS_FILE)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    HOTKEY_ACTIONS
        .iter()
        .map(|(id, _, d)| (id.to_string(), saved.get(*id).and_then(Value::as_str).unwrap_or(d).to_string()))
        .collect()
}

/// The same combination, however it was written (`Ctrl+Shift+KeyG` = `shift+ctrl+keyg`).
pub fn same_combo(a: &str, b: &str) -> bool {
    let norm = |s: &str| {
        let mut v: Vec<String> = s.split('+').map(|p| p.trim().to_ascii_lowercase()).filter(|p| !p.is_empty()).collect();
        v.sort();
        v
    };
    !a.trim().is_empty() && norm(a) == norm(b)
}

/// Sets (or clears, with `""`) an action's combination: refused for an unknown action or one
/// another action of Bakin already has (`hotkeys_set`; whether another program holds it is the
/// shell's to check when it registers).
pub fn hotkeys_set(data_dir: &Path, action: &str, combo: &str) -> Result<Vec<(String, String)>, String> {
    if !HOTKEY_ACTIONS.iter().any(|(id, _, _)| *id == action) {
        return Err("Esa acción no existe.".into());
    }
    let combo = combo.trim();
    let mut map = hotkeys_load(data_dir);
    if map.iter().any(|(a, c)| a != action && same_combo(c, combo)) {
        return Err("Esa combinación ya es de otra acción de Bakin.".into());
    }
    for (a, c) in map.iter_mut() {
        if a == action {
            *c = combo.to_string();
        }
    }
    let obj: Map<String, Value> = map.iter().map(|(a, c)| (a.clone(), json!(c))).collect();
    std::fs::create_dir_all(data_dir).map_err(|e| e.to_string())?;
    crate::write_text_atomic(&data_dir.join(HOTKEYS_FILE), &serde_json::to_string_pretty(&Value::Object(obj)).unwrap_or_default()).map_err(|e| e.to_string())?;
    Ok(map)
}

// ------------------------------------------------------------------ the activity log

/// The activity log's files (`logs/`), in bytes.
pub fn log_size(data_dir: &Path) -> u64 {
    std::fs::read_dir(data_dir.join("logs")).into_iter().flatten().flatten().filter_map(|e| e.metadata().ok()).filter(|m| m.is_file()).map(|m| m.len()).sum()
}

/// «2,4 MB», «830 KB» (`fmtBytes` in app.js, one decimal under 10).
pub fn human_size(bytes: u64, comma: bool) -> String {
    let (v, unit) = if bytes >= 1 << 30 {
        (bytes as f64 / (1u64 << 30) as f64, "GB")
    } else if bytes >= 1 << 20 {
        (bytes as f64 / (1u64 << 20) as f64, "MB")
    } else {
        return format!("{} KB", bytes.div_ceil(1024));
    };
    let s = if v < 10.0 { format!("{v:.1}") } else { format!("{v:.0}") };
    let s = if comma { s.replace('.', ",") } else { s };
    format!("{s} {unit}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn obj(v: Value) -> Map<String, Value> {
        v.as_object().unwrap().clone()
    }

    /// `tests/test_ytmusic.py::test_settings_only_take_known_keys`, ported (C93).
    #[test]
    fn settings_only_take_known_keys() {
        let t = tempfile::tempdir().unwrap();
        let r = set(t.path(), &obj(json!({"catalog_hourly": "5000", "catalog_covers": 0, "out_dir": "C:/hack"}))).unwrap();
        assert_eq!(r["catalog_hourly"], json!(1000));
        assert_eq!(r["catalog_covers"], json!(false));
        assert_eq!(set(t.path(), &obj(json!({"loudness_mode": "loud", "loudness_preamp": 9}))).unwrap()["loudness_mode"], json!("off"));
        assert_eq!(set(t.path(), &obj(json!({"loudness_preamp": 9}))).unwrap()["loudness_preamp"], json!(6.0));
        assert_ne!(load(t.path())["out_dir"], json!("C:/hack"));
        // the file: only the known keys, stamped, in DEFAULT_SETTINGS' order
        let file: Value = serde_json::from_slice(&std::fs::read(path(t.path())).unwrap()).unwrap();
        let keys: Vec<&String> = file.as_object().unwrap().keys().collect();
        assert_eq!(keys[0], "_v");
        assert_eq!(keys[1..].iter().map(|k| k.as_str()).collect::<Vec<_>>(), KEYS.to_vec());
        assert!(set(t.path(), &obj(json!({"catalog_hourly": "mucho"}))).is_err());
    }

    #[test]
    fn unknown_keys_in_the_file_are_ignored_and_known_ones_kept() {
        let t = tempfile::tempdir().unwrap();
        std::fs::write(path(t.path()), r#"{"lang": "en", "evil": 1, "out_dir": "D:\\Bajadas"}"#).unwrap();
        let s = load(t.path());
        assert_eq!(s["lang"], json!("en"));
        assert!(!s.contains_key("evil"));
        set(t.path(), &obj(json!({"lan_port": 80, "lang": "fr"}))).unwrap();
        let s = load(t.path());
        assert_eq!((s["lan_port"].clone(), s["lang"].clone(), s["out_dir"].clone()), (json!(4533), json!("es"), json!("D:\\Bajadas")));
    }

    #[test]
    fn the_out_dir_is_a_whole_folder_outside_the_data_folder() {
        let t = tempfile::tempdir().unwrap();
        let mut s = load(t.path());
        assert!(set_out_dir(t.path(), &mut s, Path::new("relativa")).is_err());
        assert!(set_out_dir(t.path(), &mut s, &t.path().join("adentro")).is_err());
        let other = tempfile::tempdir().unwrap();
        set_out_dir(t.path(), &mut s, other.path()).unwrap();
        assert_eq!(s["out_dir"], json!(other.path().display().to_string()));
    }

    #[test]
    fn a_new_data_folder_is_a_first_run() {
        let t = tempfile::tempdir().unwrap();
        assert!(first_run(t.path()));
        std::fs::write(t.path().join("ui-state.json"), "{}").unwrap();
        assert!(first_run(t.path()), "the window's own state isn't a use");
        save(t.path(), &load(t.path())).unwrap();
        assert!(!first_run(t.path()));
    }

    #[test]
    fn hotkeys_keep_the_shells_rules() {
        let t = tempfile::tempdir().unwrap();
        let m = hotkeys_load(t.path());
        assert_eq!(m[0], ("gaming".into(), "ctrl+shift+KeyG".into()));
        assert!(hotkeys_set(t.path(), "nada", "ctrl+KeyX").is_err());
        let e = hotkeys_set(t.path(), "mini", "shift+ctrl+keyg").unwrap_err();
        assert!(e.contains("otra acción"), "{e}");
        let m = hotkeys_set(t.path(), "mini", "ctrl+alt+KeyM").unwrap();
        assert_eq!(m[1].1, "ctrl+alt+KeyM");
        // cleared, and the same combination is free again for another action
        hotkeys_set(t.path(), "mini", "").unwrap();
        assert_eq!(hotkeys_set(t.path(), "toggle", "ctrl+alt+KeyM").unwrap()[2].1, "ctrl+alt+KeyM");
        assert_eq!(hotkeys_load(t.path())[1].1, "");
    }

    #[test]
    fn sizes_read_like_the_web() {
        assert_eq!(human_size(2_516_582, true), "2,4 MB");
        assert_eq!(human_size(850_000, false), "831 KB");
        assert_eq!(human_size(30 << 20, false), "30 MB");
    }
}
