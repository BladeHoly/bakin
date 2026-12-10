//! Wallhaven's search, collections and account state in Rust (PLAN-1.0 α7 P1; `bakin_core::wallhaven`):
//! what the engine answered before, with the same answers. The API key is read from Windows'
//! Credential Manager for each call (a test copy has its own entry) and only `bakin_core` touches
//! it: nothing here keeps, logs or returns it (the account answers `key: true|false`).
//!
//! A test copy (BAKIN_HOME) with `BAKIN_FAKE_WALLHAVEN` answers its searches from that saved page
//! (the smoke's results), like the engine did; with `BAKIN_NET_FIXTURES` the API's own answers
//! come from that folder; otherwise a test copy never goes online.

use std::path::Path;

use bakin_core::wallhaven as wh;
use serde_json::{json, Value};

/// A saved page of results in a test copy (the engine's `BAKIN_FAKE_WALLHAVEN`).
fn fake_page() -> Option<Result<Value, String>> {
    std::env::var_os("BAKIN_HOME")?;
    let f = std::env::var_os("BAKIN_FAKE_WALLHAVEN")?;
    Some(std::fs::read_to_string(f).map_err(|e| format!("búsqueda de prueba: {e}")).and_then(|s| serde_json::from_str(&s).map_err(|e| format!("búsqueda de prueba: {e}"))))
}

fn answer(r: Result<Value, String>) -> Value {
    match r {
        Ok(mut v) => {
            v["ok"] = json!(true);
            v
        }
        Err(e) => json!({"ok": false, "error": e, "blocked": e.starts_with("429")}),
    }
}

/// The user name that goes with the key (not secret: `ui-settings.json`).
pub fn user(data: &Path) -> String {
    bakin_core::settings::load(data).get("wallhaven_user").and_then(Value::as_str).unwrap_or("").to_string()
}

/// `wallhaven_search` / `wallhaven_collection` / `wallhaven_my_collections` / `wallhaven_account`.
pub fn call(method: &str, p: &Value, data: &Path) -> Value {
    let page = p.get("page").and_then(|v| v.as_u64().or_else(|| v.as_str().and_then(|s| s.parse().ok()))).unwrap_or(1);
    let fetch = bakin_core::net::for_copy();
    match method {
        "wallhaven_search" => {
            if let Some(r) = fake_page() {
                return answer(r);
            }
            let key = wh::api_key();
            answer(wh::search(fetch.as_ref(), p.get("filters").unwrap_or(&Value::Null), page, key.as_deref()))
        }
        "wallhaven_collection" => {
            if let Some(r) = fake_page() {
                return answer(r);
            }
            let s = |k: &str| p.get(k).map(|v| v.as_str().map(String::from).unwrap_or_else(|| if v.is_null() { String::new() } else { v.to_string() })).unwrap_or_default();
            let key = wh::api_key();
            let sketchy = p.get("sketchy").is_some_and(bakin_core::meta::truthy);
            answer(wh::collection(fetch.as_ref(), &s("user"), &s("collection_id"), page, sketchy, key.as_deref()))
        }
        "wallhaven_my_collections" => {
            let key = wh::api_key();
            match wh::my_collections(fetch.as_ref(), key.as_deref()) {
                Ok(c) => json!({"ok": true, "user": user(data), "collections": c}),
                Err(e) => json!({"ok": false, "error": e}),
            }
        }
        // whether there is a key, never the key
        "wallhaven_account" => json!({"key": wh::api_key().is_some(), "user": user(data)}),
        _ => json!({"ok": false, "error": "método desconocido"}),
    }
}

/// Cuentas › Wallhaven, «Guardar» / «Olvidar» (was the engine's `wallhaven_account_set/clear`; the
/// engine is only the catalogue now, B4): the user name in `ui-settings.json`; the key checked once
/// with Wallhaven, then into the Credential Manager (a test copy has its own entry). The answer
/// says whether there is a key, never the key.
pub fn account(method: &str, p: &Value, data: &Path) -> Value {
    let s = |k: &str| p.get(k).and_then(Value::as_str).unwrap_or("").trim().to_string();
    match method {
        "wallhaven_account_set" => {
            let (key, name) = (s("key"), s("user"));
            if !name.is_empty() && !wh::valid_user_name(&name) {
                return json!({"ok": false, "field": "user", "error": "Ese no es un usuario de Wallhaven."});
            }
            if !key.is_empty() {
                let fetch = bakin_core::net::for_copy();
                if let Err(e) = wh::check_key(fetch.as_ref(), &key) {
                    return json!({"ok": false, "field": "key", "error": e});
                }
                #[cfg(windows)]
                if let Err(e) = bakin_core::vault::cred_put(&wh::key_target(), &key, "Bakin") {
                    return json!({"ok": false, "field": "key", "error": e.to_string()});
                }
            }
            let mut set = bakin_core::settings::load(data);
            set.insert("wallhaven_user".into(), json!(name));
            if let Err(e) = bakin_core::settings::save(data, &set) {
                return json!({"ok": false, "field": "user", "error": e.to_string()});
            }
            json!({"ok": true, "key": wh::api_key().is_some(), "user": user(data)})
        }
        "wallhaven_account_clear" => {
            #[cfg(windows)]
            if let Err(e) = bakin_core::vault::cred_delete(&wh::key_target()) {
                return json!({"ok": false, "error": e.to_string()});
            }
            json!({"ok": true, "key": wh::api_key().is_some(), "user": user(data)})
        }
        _ => json!({"ok": false, "error": "método desconocido"}),
    }
}

/// The ids a follow's search or collection asks for, page by page up to `limit` (Rust, not the engine).
pub fn ids(job: &Value, limit: usize, cancel: &dyn Fn() -> bool, data: &Path) -> Vec<String> {
    let collection = job.get("type").and_then(Value::as_str) == Some("collection");
    let mut out = Vec::new();
    let mut page = 1;
    while out.len() < limit && !cancel() {
        let r = if collection {
            call("wallhaven_collection", &json!({"user": job.get("user"), "collection_id": job.get("id"), "page": page, "sketchy": job.get("sketchy")}), data)
        } else {
            call("wallhaven_search", &json!({"filters": job.get("filters").cloned().unwrap_or(json!({})), "page": page}), data)
        };
        if r.get("ok").and_then(Value::as_bool) != Some(true) {
            break;
        }
        let items = r.get("items").and_then(Value::as_array).cloned().unwrap_or_default();
        out.extend(items.iter().filter_map(|i| i.get("id").and_then(Value::as_str)).map(String::from).take(limit - out.len()));
        if items.is_empty() || page >= r.get("last_page").and_then(Value::as_u64).unwrap_or(1) {
            break;
        }
        page += 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    // (never reads the Credential Manager: a test must not touch the user's key, even to ask
    // whether there is one; the key's own rules are bakin_core's `search_tests`)
    #[test]
    fn answers_say_ok_or_the_error_and_a_429_is_blocked() {
        assert_eq!(answer(Ok(json!({"items": []})))["ok"], json!(true));
        let e = answer(Err("429: Wallhaven pidió ir más despacio".into()));
        assert_eq!((e["ok"].as_bool(), e["blocked"].as_bool()), (Some(false), Some(true)));
    }

    #[test]
    fn a_bad_user_or_key_is_said_before_anything_is_saved() {
        // (both fail before the Credential Manager or the network: C292's first half)
        let t = tempfile::tempdir().unwrap();
        let r = account("wallhaven_account_set", &json!({"user": "no válido!", "key": "zzWHkeySMOKEzz"}), t.path());
        assert_eq!((r["ok"].as_bool(), r["field"].as_str()), (Some(false), Some("user")));
        let r = account("wallhaven_account_set", &json!({"user": "ana", "key": "corta"}), t.path());
        assert_eq!((r["ok"].as_bool(), r["field"].as_str()), (Some(false), Some("key")));
        assert!(!r.to_string().contains("corta"), "the key is never in the answer");
        assert!(!t.path().join("ui-settings.json").exists(), "nothing saved");
    }
}
