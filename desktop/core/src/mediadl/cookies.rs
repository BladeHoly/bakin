//! Cookies for yt-dlp (`mediadl.cookie_args`, the vault's plain copy, the files' status) and what
//! the service did with them (`service.cookies_*`, `cookies-health.json`): whether the presets'
//! cookies still log in, importing a cookies.txt into the vault, the extension's cookies.
//!
//! Values are never read into anything Bakin keeps, logs or shows: only names, counts and expiry.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde_json::{json, Map, Value};

use super::{load_settings, presets, save_settings, text, MediaError, Preset, LOCKED_BROWSERS, VAULT_COOKIES};
use crate::vault;

/// Cookies that carry a Google/YouTube login (names only).
pub const SESSION_COOKIES: [&str; 6] = ["SID", "__Secure-1PSID", "__Secure-3PSID", "SAPISID", "__Secure-3PAPISID", "LOGIN_INFO"];
/// What the browser extension leaves (src/nmhost.rs), taken once into the vault.
pub const INCOMING: &str = "cookies-incoming";

/// The vault's plain copy, shared by the runs that overlap (two lanes, an analysis).
struct Live {
    path: Option<PathBuf>,
    users: usize,
    original: Vec<u8>,
    app_dir: Option<PathBuf>,
}

static LIVE: Mutex<Live> = Mutex::new(Live { path: None, users: 0, original: Vec::new(), app_dir: None });

fn live() -> std::sync::MutexGuard<'static, Live> {
    LIVE.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn uses_vault(preset: &Preset) -> bool {
    text(preset, "cookies_mode") != "off" && text(preset, "cookies_source") == "vault"
}

/// A run with the vault's cookies starts: the plain copy is written (once for overlapping runs).
pub fn vault_enter(app_dir: &Path) -> Result<(), MediaError> {
    let mut l = live();
    if l.users == 0 {
        let data = vault::get(app_dir, VAULT_COOKIES).ok().flatten().ok_or_else(|| {
            MediaError("Las cookies guardadas en Bakin no están: impórtalas de nuevo en Configuración › Cuentas.".into())
        })?;
        let p = vault::scratch(app_dir, &data, ".txt").map_err(|e| MediaError(format!("No se pudieron preparar las cookies: {e}")))?;
        l.path = Some(p);
        l.original = data;
        l.app_dir = Some(app_dir.to_path_buf());
    }
    l.users += 1;
    Ok(())
}

/// A run ends: the last one keeps the cookies yt-dlp renewed (if they still log in) and wipes the
/// plain copy.
pub fn vault_leave() {
    let (path, original, app_dir) = {
        let mut l = live();
        l.users = l.users.saturating_sub(1);
        if l.users > 0 {
            return;
        }
        (l.path.take(), std::mem::take(&mut l.original), l.app_dir.take())
    };
    let Some(path) = path else { return };
    if let (Ok(renewed), Some(app)) = (std::fs::read(&path), app_dir) {
        if renewed != original && cookies_text_status(&String::from_utf8_lossy(&renewed))["youtube_session"] == json!(true) {
            let _ = vault::put(&app, VAULT_COOKIES, &renewed);
        }
    }
    vault::wipe(&path);
}

/// Runs `f` with the vault's cookies ready when the preset uses them (`_with_vault_cookies`).
pub fn with_vault<T>(app_dir: &Path, preset: &Preset, f: impl FnOnce() -> Result<T, MediaError>) -> Result<T, MediaError> {
    if !uses_vault(preset) {
        return f();
    }
    vault_enter(app_dir)?;
    // left even if `f` panics (B5, QA C592): the plain copy never outlives its run
    struct Leave;
    impl Drop for Leave {
        fn drop(&mut self) {
            vault_leave();
        }
    }
    let _leave = Leave;
    f()
}

/// (users, the plain copy) right now (tests).
pub fn vault_live() -> (usize, Option<PathBuf>) {
    let l = live();
    (l.users, l.path.clone())
}

/// yt-dlp's cookie arguments for a preset.
pub fn cookie_args(preset: &Preset) -> Result<Vec<String>, MediaError> {
    match text(preset, "cookies_source") {
        "vault" => {
            let p = live().path.clone().ok_or_else(|| MediaError("Las cookies guardadas en Bakin no están listas.".into()))?;
            Ok(vec!["--cookies".into(), p.display().to_string()])
        }
        "file" => {
            let f = PathBuf::from(text(preset, "cookies_file"));
            if !f.is_file() {
                return Err(MediaError("No se encontró el archivo de cookies del preset.".into()));
            }
            Ok(vec!["--cookies".into(), f.display().to_string()])
        }
        _ => {
            let profile = text(preset, "cookies_profile");
            let spec = if profile.is_empty() { text(preset, "cookies_browser").to_string() } else { format!("{}:{profile}", text(preset, "cookies_browser")) };
            Ok(vec!["--cookies-from-browser".into(), spec])
        }
    }
}

fn now() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0)
}

/// What cookies already read hold, without their values.
pub fn cookies_text_status(text: &str) -> Value {
    let mut count = 0;
    let mut session = false;
    let mut expiries: Vec<i64> = Vec::new();
    for raw in text.lines() {
        let line = if let Some(l) = raw.strip_prefix("#HttpOnly_") {
            l
        } else if raw.trim().is_empty() || raw.starts_with('#') {
            continue;
        } else {
            raw
        };
        let parts: Vec<&str> = line.split('\t').collect();
        if parts.len() < 7 {
            continue;
        }
        count += 1;
        let (domain, name) = (parts[0].to_lowercase(), parts[5]);
        if SESSION_COOKIES.contains(&name) && (domain.ends_with("youtube.com") || domain.ends_with("google.com")) {
            session = true;
            let exp = parts[4].trim().parse::<f64>().map(|f| f as i64).unwrap_or(0);
            if exp > 0 {
                expiries.push(exp);
            }
        }
    }
    let expires = expiries.iter().min().copied();
    json!({"count": count, "youtube_session": session, "expires": expires, "expired": expires.is_some_and(|e| (e as f64) < now())})
}

/// The same for a cookies.txt: whether it exists, has a YouTube login, when that expires.
pub fn cookies_file_status(path: &str) -> Value {
    let mut out = json!({"file": path, "exists": false, "count": 0, "youtube_session": false, "expires": null, "expired": false, "mtime": null});
    let p = Path::new(path);
    let Ok(meta) = std::fs::metadata(p) else { return out };
    if !meta.is_file() {
        return out;
    }
    let Ok(bytes) = std::fs::read(p) else { return out };
    let st = cookies_text_status(&String::from_utf8_lossy(&bytes));
    let mtime = meta.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs());
    let o = out.as_object_mut().unwrap();
    for (k, v) in st.as_object().unwrap() {
        o.insert(k.clone(), v.clone());
    }
    o.insert("exists".into(), json!(true));
    o.insert("mtime".into(), json!(mtime));
    out
}

// ------------------------------------------------------------------ what the service does

fn health_file(app_dir: &Path) -> PathBuf {
    app_dir.join("cookies-health.json")
}

fn health(app_dir: &Path) -> Map<String, Value> {
    std::fs::read_to_string(health_file(app_dir)).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()).and_then(|v| v.as_object().cloned()).unwrap_or_default()
}

fn key(preset: &Preset) -> String {
    match text(preset, "cookies_source") {
        "vault" => "vault:youtube".into(),
        "file" => text(preset, "cookies_file").to_string(),
        _ => format!("browser:{}", text(preset, "cookies_browser")),
    }
}

/// A run with these cookies still wasn't logged in. True the first time (and after the user saved
/// new ones): then the window says so once (`cookies_bad`).
pub fn mark_bad(app_dir: &Path, preset: &Preset) -> bool {
    let k = key(preset);
    let mut h = health(app_dir);
    let prev = h.get(&k).and_then(|v| v.get("bad_since")).and_then(Value::as_f64);
    // a file exported after the last failure counts as new cookies (a second of slack: file
    // times use a coarser clock)
    let when = if k == "vault:youtube" {
        vault::mtime(app_dir, VAULT_COOKIES)
    } else {
        std::fs::metadata(&k).and_then(|m| m.modified()).ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs_f64())
    };
    let renewed = matches!((prev, when), (Some(p), Some(w)) if w + 1.0 >= p);
    let first = prev.is_none() || renewed;
    h.insert(k, json!({"bad_since": now()}));
    let _ = crate::write_text_atomic(&health_file(app_dir), &crate::pyjson::to_string(&Value::Object(h), None));
    first
}

/// The vault's cookies, never their values.
pub fn vault_status(app_dir: &Path) -> Value {
    let base = json!({"file": "vault:youtube", "vault": true, "exists": false, "count": 0, "youtube_session": false, "expires": null, "expired": false, "mtime": null});
    let data = match vault::get(app_dir, VAULT_COOKIES) {
        Err(_) => {
            let mut b = base;
            b["unreadable"] = json!(true);
            return b;
        }
        Ok(None) => return base,
        Ok(Some(d)) => d,
    };
    let mut out = base;
    for (k, v) in cookies_text_status(&String::from_utf8_lossy(&data)).as_object().unwrap() {
        out[k] = v.clone();
    }
    out["exists"] = json!(true);
    out["mtime"] = json!(vault::mtime(app_dir, VAULT_COOKIES).map(|m| m as i64));
    out
}

/// `cookies_status`: the cookies each preset uses, with whether they still log in.
pub fn status(app_dir: &Path) -> Value {
    let ms = load_settings(app_dir);
    let h = health(app_dir);
    let mut by_key: Vec<(String, Value)> = Vec::new();
    for p in presets(&ms) {
        if text(&p, "cookies_mode") == "off" {
            continue;
        }
        let k = key(&p);
        if !by_key.iter().any(|(x, _)| *x == k) {
            let mut entry = match text(&p, "cookies_source") {
                "vault" => vault_status(app_dir),
                "file" => cookies_file_status(&k),
                _ => json!({"file": k, "browser": text(&p, "cookies_browser"), "exists": true}),
            };
            entry["presets"] = json!([]);
            let bad = h.get(&k).and_then(|v| v.get("bad_since")).and_then(Value::as_f64);
            let mtime = entry.get("mtime").and_then(Value::as_f64);
            entry["bad"] = json!(bad.is_some() && !matches!((mtime, bad), (Some(m), Some(b)) if m != 0.0 && m + 1.0 >= b));
            by_key.push((k.clone(), entry));
        }
        if let Some((_, e)) = by_key.iter_mut().find(|(x, _)| *x == k) {
            e["presets"].as_array_mut().unwrap().push(json!(text(&p, "name")));
        }
    }
    json!({"cookies": by_key.into_iter().map(|x| x.1).collect::<Vec<_>>()})
}

/// Plain text (a cookies.txt), not a binary file named instead: no control bytes but tab and ends.
fn is_text(data: &[u8]) -> bool {
    data.iter().all(|&b| b == b'\t' || b == b'\r' || b == b'\n' || (32..=255).contains(&b) && b != 0x7f)
}

fn set_presets(ms: &mut Map<String, Value>, ps: Vec<Preset>) {
    ms.insert("presets".into(), Value::Array(ps.into_iter().map(Value::Object).collect()));
}

fn locked(p: &Preset) -> bool {
    text(p, "cookies_source") == "browser" && LOCKED_BROWSERS.contains(&text(p, "cookies_browser"))
}

fn to_vault(p: &mut Preset) {
    p.insert("cookies_source".into(), json!("vault"));
    p.insert("cookies_file".into(), json!(""));
}

/// `cookies_import`: a cookies.txt into the vault; the presets that used it (with no path: every
/// preset on a file) and those stuck on a browser yt-dlp can't read switch to the vault.
pub fn import(app_dir: &Path, path: &str) -> Value {
    let mut ms = load_settings(app_dir);
    let ps = presets(&ms);
    let users: Vec<&Preset> = ps.iter().filter(|p| text(p, "cookies_source") == "file" && !text(p, "cookies_file").is_empty()).collect();
    let src = if !path.is_empty() {
        PathBuf::from(path)
    } else {
        let mut found: Vec<&str> = users.iter().map(|p| text(p, "cookies_file")).collect();
        found.sort();
        found.dedup();
        if found.len() != 1 {
            return json!({"ok": false, "error": "Elige el archivo cookies.txt a importar."});
        }
        PathBuf::from(found[0])
    };
    // any file can be named here: only a small text file is even opened (SEC §1, QA C138)
    if let Ok(m) = std::fs::metadata(&src) {
        if m.is_file() && m.len() > 2_000_000 {
            return json!({"ok": false, "error": "Ese archivo es demasiado grande para ser un cookies.txt."});
        }
        if m.is_file() && std::fs::read(&src).is_ok_and(|d| !is_text(&d)) {
            return json!({"ok": false, "error": "Ese archivo no es un cookies.txt."});
        }
    }
    let st = cookies_file_status(&src.display().to_string());
    if st["exists"] != json!(true) {
        return json!({"ok": false, "error": "No se encontró ese archivo de cookies."});
    }
    if st["youtube_session"] != json!(true) {
        return json!({"ok": false, "error": "Ese archivo no tiene una sesión de YouTube: expórtalo de nuevo con la sesión iniciada."});
    }
    let data = match std::fs::read(&src) {
        Ok(d) => d,
        Err(e) => return json!({"ok": false, "error": format!("No se pudieron guardar las cookies: {e}")}),
    };
    if let Err(e) = vault::put(app_dir, VAULT_COOKIES, &data) {
        return json!({"ok": false, "error": format!("No se pudieron guardar las cookies: {e}")});
    }
    let user_ids: Vec<String> = users.iter().map(|p| text(p, "id").to_string()).collect();
    let mut switched = Vec::new();
    let mut out = Vec::new();
    for mut p in ps.clone() {
        let same_file = text(&p, "cookies_source") == "file" && ((path.is_empty() && user_ids.contains(&text(&p, "id").to_string())) || Path::new(text(&p, "cookies_file")) == src);
        if same_file || locked(&p) {
            to_vault(&mut p);
            switched.push(text(&p, "name").to_string());
        }
        out.push(p);
    }
    set_presets(&mut ms, out);
    ms.insert("cookies_imported_from".into(), json!(src.display().to_string()));
    let _ = save_settings(app_dir, &ms);
    json!({"ok": true, "presets": switched, "file": src.display().to_string(), "status": vault_status(app_dir)})
}

/// `cookies_take_incoming`: the extension's cookies become the vault's; presets on a locked
/// browser or a file use them. `{"ok": false, "none": true}` when there are none.
pub fn take_incoming(app_dir: &Path) -> Value {
    let data = match vault::get(app_dir, INCOMING) {
        Err(_) => {
            vault::delete(app_dir, INCOMING);
            return json!({"ok": false, "error": "No se pudieron leer las cookies que mandó la extensión."});
        }
        Ok(None) => return json!({"ok": false, "none": true}),
        Ok(Some(d)) if d.is_empty() => return json!({"ok": false, "none": true}),
        Ok(Some(d)) => d,
    };
    vault::delete(app_dir, INCOMING);
    let st = cookies_text_status(&String::from_utf8_lossy(&data));
    if st["youtube_session"] != json!(true) {
        return json!({"ok": false, "error": "Las cookies que mandó la extensión no tienen una sesión de YouTube."});
    }
    let _ = vault::put(app_dir, VAULT_COOKIES, &data);
    let mut ms = load_settings(app_dir);
    let mut switched = Vec::new();
    let ps: Vec<Preset> = presets(&ms)
        .into_iter()
        .map(|mut p| {
            if locked(&p) || text(&p, "cookies_source") == "file" {
                to_vault(&mut p);
                switched.push(text(&p, "name").to_string());
            }
            p
        })
        .collect();
    set_presets(&mut ms, ps);
    ms.insert("cookies_imported_from".into(), json!("extension"));
    let _ = save_settings(app_dir, &ms);
    json!({"ok": true, "presets": switched, "count": st["count"], "status": vault_status(app_dir)})
}

/// `cookies_use_vault`: presets on a locked browser use the cookies saved in Bakin.
pub fn use_vault(app_dir: &Path) -> Value {
    if !vault::has(app_dir, VAULT_COOKIES) {
        return json!({"ok": false, "error": "No hay cookies guardadas en Bakin."});
    }
    let mut ms = load_settings(app_dir);
    let mut switched = Vec::new();
    let ps: Vec<Preset> = presets(&ms)
        .into_iter()
        .map(|mut p| {
            if locked(&p) {
                to_vault(&mut p);
                switched.push(text(&p, "name").to_string());
            }
            p
        })
        .collect();
    set_presets(&mut ms, ps);
    let _ = save_settings(app_dir, &ms);
    json!({"ok": true, "presets": switched})
}

/// `cookies_delete_original`: the imported plain cookies.txt, overwritten and deleted (not to the
/// Recycle Bin, where it would stay readable). Only that file, once it's in the vault.
pub fn delete_original(app_dir: &Path) -> Value {
    let mut ms = load_settings(app_dir);
    let src = ms.get("cookies_imported_from").and_then(Value::as_str).unwrap_or("").to_string();
    if src.is_empty() || !vault::has(app_dir, VAULT_COOKIES) {
        return json!({"ok": false, "error": "No hay un archivo importado para borrar."});
    }
    let p = PathBuf::from(&src);
    if presets(&ms).iter().any(|x| text(x, "cookies_source") == "file" && Path::new(text(x, "cookies_file")) == p) {
        return json!({"ok": false, "error": "Algún preset todavía usa ese archivo."});
    }
    if p.is_file() {
        if std::fs::metadata(&p).is_ok_and(|m| m.len() > 2_000_000) {
            return json!({"ok": false, "error": "Ese archivo ya no parece el cookies.txt importado."});
        }
        vault::wipe(&p);
    }
    ms.insert("cookies_imported_from".into(), json!(""));
    let _ = save_settings(app_dir, &ms);
    json!({"ok": true})
}

/// `cookies_forget`: out of the vault; its presets go without cookies.
pub fn forget(app_dir: &Path) -> Value {
    vault::delete(app_dir, VAULT_COOKIES);
    let mut ms = load_settings(app_dir);
    let ps: Vec<Preset> = presets(&ms)
        .into_iter()
        .map(|mut p| {
            if text(&p, "cookies_source") == "vault" {
                p.insert("cookies_source".into(), json!("browser"));
                p.insert("cookies_mode".into(), json!("off"));
            }
            p
        })
        .collect();
    set_presets(&mut ms, ps);
    let _ = save_settings(app_dir, &ms);
    json!({"ok": true})
}

/// `cookies_vault`: the vault's cookies (never their values) and the plain files presets still use.
pub fn vault_and_files(app_dir: &Path) -> Value {
    let ms = load_settings(app_dir);
    let mut files: Vec<String> = presets(&ms).iter().filter(|p| text(p, "cookies_source") == "file" && !text(p, "cookies_file").is_empty()).map(|p| text(p, "cookies_file").to_string()).collect();
    files.sort();
    files.dedup();
    json!({
        "vault": vault_status(app_dir),
        "files": files.iter().map(|f| cookies_file_status(f)).collect::<Vec<_>>(),
        "imported_from": ms.get("cookies_imported_from").cloned().unwrap_or(json!("")),
    })
}
