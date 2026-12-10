//! Imágenes' calls that aren't the index's (PLAN-1.0 α7 P4–P6): «Poner de fondo» on a monitor or
//! all of them (`bakin_core::wallpaper`: only pictures inside the library, a copy framed to each
//! monitor; a test copy only writes down what it would do), its framing, the lock screen, what
//! each monitor shows now («Fondo N»), «Abrir con…», and deleting Wallhaven wallpapers to the
//! Recycle Bin with one «Deshacer» (`wh_delete` / `wh_undo_delete`, fondos rule 5).
//!
//! «Fondo N» is what Bakin last put on each monitor: `wallpapers.json` › `shown` (monitor number →
//! path), the same entry the rotation (`bakin_core::rotation`) and the web keep; a wallpaper
//! changed by another program isn't known until Bakin sets one again.

use std::path::{Path, PathBuf};

use serde_json::{json, Map, Value};

/// The rotation's file, shared with Configuración: `shown` is one key of it.
pub const WALLPAPERS: &str = "wallpapers.json";

/// The library's folders: only pictures inside them go on the desktop (SEC §8).
pub fn roots(data: &Path) -> Vec<PathBuf> {
    let mut r = vec![bakin_core::index::library_root(data)];
    r.extend(bakin_core::index::user_folders(data));
    r
}

fn read(data: &Path) -> Map<String, Value> {
    std::fs::read_to_string(data.join(WALLPAPERS)).ok().and_then(|s| serde_json::from_str::<Value>(&s).ok()).and_then(|v| v.as_object().cloned()).unwrap_or_default()
}

fn shown(data: &Path) -> Map<String, Value> {
    read(data).get("shown").and_then(Value::as_object).cloned().unwrap_or_default()
}

/// `wallpaper_set` / `wallpaper_focus_set` / `lockscreen_set` / `wallpaper_shown`.
pub fn wallpaper_call(method: &str, p: &Value, data: &Path) -> Result<Value, String> {
    let path = p.get("path").and_then(Value::as_str).unwrap_or("").to_string();
    match method {
        "wallpaper_set" => {
            let number = p.get("number").and_then(Value::as_u64).map(|n| n as usize);
            let nums = bakin_core::wallpaper::set(data, &roots(data), &path, number)?;
            // only `shown` changes: the rest of the file (the rotation's settings) is kept as it is
            let mut all = read(data);
            let mut s = shown(data);
            for n in &nums {
                s.insert(n.to_string(), json!(path));
            }
            all.insert("shown".into(), Value::Object(s));
            let _ = bakin_core::write_json_atomic(&data.join(WALLPAPERS), &Value::Object(all), Some(2));
            Ok(json!({"ok": true, "monitors": nums}))
        }
        "wallpaper_focus_set" => {
            bakin_core::wallpaper::in_library(&path, &roots(data))?;
            let n = |k: &str| p.get(k).and_then(Value::as_f64).unwrap_or(0.0);
            bakin_core::wallpaper::set_focus(data, &path, n("w") as i32, n("h") as i32, n("x"), n("y"))?;
            Ok(json!({"ok": true}))
        }
        // where this photo was framed before, per monitor shape ("1080x1920": [x, y]), so
        // «Ajustar encuadre…» opens on it (the web's `wallpaper_focus_get`; B13)
        "wallpaper_focus_get" => {
            let suffix = format!("|{path}");
            let m: Map<String, Value> = bakin_core::wallpaper::focus_map(data)
                .into_iter()
                .filter(|(k, _)| k.ends_with(&suffix))
                .map(|(k, v)| (k[..k.len() - suffix.len()].to_string(), json!(v)))
                .collect();
            Ok(Value::Object(m))
        }
        "lockscreen_set" => bakin_core::wallpaper::lockscreen_set(&roots(data), &path),
        "wallpaper_shown" => {
            // what's gone from the disk doesn't show any more
            let s: Map<String, Value> = shown(data).into_iter().filter(|(_, v)| v.as_str().is_some_and(|p| Path::new(p).is_file())).collect();
            Ok(json!({"shown": s}))
        }
        _ => Err(format!("«{method}» no está en este binario todavía.")),
    }
}

/// The monitors, for «Poner de fondo en» (read each time: one may have been plugged in).
pub fn monitors() -> Result<Value, String> {
    let m = bakin_core::wallpaper::monitors()?;
    Ok(json!({"monitors": m.iter().map(|m| m.to_json()).collect::<Vec<_>>(), "dry": bakin_core::wallpaper::dry(), "lock": bakin_core::wallpaper::lockscreen_supported()}))
}

/// «Borrar» on many wallpapers: each to the Recycle Bin (only inside the library).
pub fn wh_delete(data: &Path, p: &Value) -> Value {
    let roots = roots(data);
    let fake = bakin_core::trash::fake_bin_from_env();
    let mut gone = Vec::new();
    for f in p.get("paths").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).map(PathBuf::from) {
        if f.is_file() && roots.iter().any(|r| f.starts_with(r)) && bakin_core::trash::send(&f, fake.as_deref()).is_ok() {
            gone.push(f.to_string_lossy().into_owned());
        }
    }
    json!({"ok": !gone.is_empty(), "deleted": gone})
}

/// The one «Deshacer»: each back from the Recycle Bin to where it was.
pub fn wh_undo_delete(p: &Value) -> Value {
    let fake = bakin_core::trash::fake_bin_from_env();
    let mut back = 0;
    for f in p.get("paths").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str) {
        let f = Path::new(f);
        if bakin_core::trash::restore(f, &bakin_core::trash::bin_root_of(f, fake.as_deref())).is_ok() {
            back += 1;
        }
    }
    json!({"ok": back > 0, "restored": back})
}

/// «Abrir con…» (Windows' «Abrir con» list) or the file with its own program. Never in a test
/// copy: another program would take the foreground.
pub fn open(path: &Path, with: bool) -> Value {
    if !path.is_file() {
        return json!({"ok": false, "error": "Ese archivo ya no está."});
    }
    if std::env::var_os("BAKIN_HOME").is_some() {
        return json!({"ok": true, "dry": true});
    }
    let r = if with {
        std::process::Command::new("rundll32.exe").arg("shell32.dll,OpenAs_RunDLL").arg(path).spawn()
    } else {
        std::process::Command::new("explorer.exe").arg(path).spawn()
    };
    json!({"ok": r.is_ok()})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_outside_the_library_never_goes_on_the_desktop_and_shown_forgets_gone_files() {
        let d = std::env::temp_dir().join(format!("bakin-photos-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let outside = std::env::temp_dir().join(format!("bakin-outside-{}.jpg", std::process::id()));
        std::fs::write(&outside, b"x").unwrap();
        assert!(wallpaper_call("wallpaper_set", &json!({"path": outside.to_string_lossy()}), &d).is_err());
        std::fs::write(d.join(WALLPAPERS), json!({"monitors": {}, "shown": {"1": outside.to_string_lossy(), "2": "C:\\no\\existe.jpg"}}).to_string()).unwrap();
        let s = wallpaper_call("wallpaper_shown", &json!({}), &d).unwrap();
        assert_eq!(s["shown"].as_object().unwrap().len(), 1, "{s}");
        let _ = std::fs::remove_file(&outside);
        let _ = std::fs::remove_dir_all(&d);
    }
}
