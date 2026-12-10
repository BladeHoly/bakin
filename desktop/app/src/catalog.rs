//! The catalogue through bakin-catalog (PLAN-1.0 B4, RYP §6 and §9): the engine answers YouTube
//! Music and Spotify, and this side adds what only Bakin knows. Every call carries the hour's budget
//! from Configuración (`catalog_hourly`: the engine reads no settings file); the cards say what the
//! user already has (`have`: the default preset's folder archive, what `Service._have_ids` read);
//! the links it returns join this binary's queue, with one answer that says what happened to each
//! (queued, the same link twice, two versions of one song, already in the library, YouTube's «wait»
//! in the middle). Nothing is refused for being many or repeated: it's said.

use std::collections::HashSet;
use std::path::Path;

use bakin_core::downloads as dl;
use bakin_core::mediadl as m;
use serde_json::{json, Value};

/// Configuración › Rendimiento: catalogue requests an hour (0 = no limit).
pub fn hourly(data: &Path) -> i64 {
    bakin_core::settings::load(data).get("catalog_hourly").and_then(Value::as_i64).unwrap_or(100).clamp(0, 1000)
}

/// The call's parameters with the hour's budget.
pub fn with_hourly(mut p: Value, data: &Path) -> Value {
    if !p.is_object() {
        p = json!({});
    }
    p["hourly"] = json!(hourly(data));
    p
}

/// YouTube ids already in the music folder (the default preset's archive).
pub fn have_ids(data: &Path) -> HashSet<String> {
    let ms = m::load_settings(data);
    let id = ms.get("default_preset").and_then(Value::as_str).unwrap_or("").to_string();
    let preset = m::preset_by_id(&ms, &id).or_else(|| {
        let first = ms.get("presets").and_then(Value::as_array).and_then(|a| a.first()).and_then(|p| p.get("id")).and_then(Value::as_str)?.to_string();
        m::preset_by_id(&ms, &first)
    });
    match preset {
        Some(p) => m::archive::archived_ids(&m::destination(&p, &dl::library_root(data))),
        None => HashSet::new(),
    }
}

fn mark_cards(v: Option<&mut Value>, have: &HashSet<String>) {
    for c in v.and_then(Value::as_array_mut).into_iter().flatten() {
        if c.get("kind").and_then(Value::as_str) == Some("song") {
            let id = c.get("id").and_then(Value::as_str).unwrap_or("");
            c["have"] = json!(have.contains(id));
        }
    }
}

/// `have` on every song of an answer: search results, a page's songs or tracks, a Spotify match
/// and its alternatives.
pub fn mark(v: &mut Value, have: &HashSet<String>) {
    mark_cards(v.get_mut("items"), have);
    if let Some(p) = v.get_mut("page") {
        mark_cards(p.get_mut("songs"), have);
        mark_cards(p.get_mut("tracks"), have);
    }
    if let Some(card) = v.get_mut("match").filter(|c| c.is_object()) {
        let id = card.get("id").and_then(Value::as_str).unwrap_or("").to_string();
        card["have"] = json!(have.contains(&id));
    }
    mark_cards(v.get_mut("alternatives"), have);
}

fn plural(n: usize, one: &str, many: &str) -> String {
    if n == 1 { one.replace("{n}", "1") } else { many.replace("{n}", &n.to_string()) }
}

/// The answer to «Bajar» on cards: `found` is the engine's `catalog_links`, `queued` how many of
/// its links joined the queue, `refused` the queue's errors.
pub fn queue_answer(found: &Value, queued: usize, refused: &[String]) -> Value {
    let links = found.get("links").and_then(Value::as_array).cloned().unwrap_or_default();
    let mut failed: Vec<String> = found.get("failed").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).map(String::from).collect();
    failed.extend(refused.iter().cloned());
    let n = |k: &str| found.get(k).and_then(Value::as_u64).unwrap_or(0) as usize;
    let have = links.iter().filter(|l| l.get("have").and_then(Value::as_bool) == Some(true)).count();
    let mut msg = if queued > 0 { format!("{queued} en cola.") } else { "No se pudo poner nada en la cola.".to_string() };
    if n("repeated") > 0 {
        msg += &plural(n("repeated"), " {n} estaba dos veces: va una.", " {n} estaban dos veces: van una vez.");
    }
    if n("versions") > 0 {
        msg += &plural(n("versions"), " {n} es otra versión de un tema que también elegiste: se bajan las dos.", " {n} son otras versiones de temas que también elegiste: se bajan todas.");
    }
    if have > 0 && queued > 0 {
        msg += &plural(have, " {n} ya lo tienes: se saltea.", " {n} ya los tienes: se saltean.");
    }
    let stopped = found.get("stopped").and_then(Value::as_str).unwrap_or("");
    if !stopped.is_empty() {
        let rest = failed.iter().filter(|f| f.as_str() == stopped).count();
        msg += &format!(" {stopped} {}", plural(rest, "Falta {n}: vuelve a elegirlo después.", "Faltan {n}: vuelve a elegirlos después."));
    } else if !failed.is_empty() {
        msg += &format!(" {} no: {}", failed.len(), failed[0]);
    }
    json!({"ok": queued > 0, "queued": queued, "message": msg, "until": found.get("until").cloned().unwrap_or(Value::Null)})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cards_say_what_you_have_everywhere_they_show() {
        // Service._mark_have: songs only, by YouTube id
        let have: HashSet<String> = ["aaaaaaaaaa1".to_string()].into();
        let mut r = json!({"ok": true, "items": [{"kind": "song", "id": "aaaaaaaaaa1"}, {"kind": "song", "id": "x"}, {"kind": "album", "id": "aaaaaaaaaa1"}]});
        mark(&mut r, &have);
        assert_eq!((r["items"][0]["have"].as_bool(), r["items"][1]["have"].as_bool(), r["items"][2].get("have")), (Some(true), Some(false), None));
        let mut p = json!({"page": {"songs": [{"kind": "song", "id": "aaaaaaaaaa1"}], "tracks": [{"kind": "song", "id": "y"}]}});
        mark(&mut p, &have);
        assert_eq!((p["page"]["songs"][0]["have"].as_bool(), p["page"]["tracks"][0]["have"].as_bool()), (Some(true), Some(false)));
        let mut ev = json!({"kind": "sp_track", "match": {"kind": "song", "id": "aaaaaaaaaa1"}, "alternatives": [{"kind": "song", "id": "z"}]});
        mark(&mut ev, &have);
        assert_eq!((ev["match"]["have"].as_bool(), ev["alternatives"][0]["have"].as_bool()), (Some(true), Some(false)));
        let mut none = json!({"kind": "sp_track", "match": null});
        mark(&mut none, &have);
        assert!(none["match"].is_null());
    }

    #[test]
    fn the_budget_rides_with_every_call() {
        let t = tempfile::tempdir().unwrap();
        assert_eq!(with_hourly(json!({"q": "x"}), t.path())["hourly"], 100);
        std::fs::write(t.path().join("ui-settings.json"), r#"{"catalog_hourly": 0}"#).unwrap();
        let p = with_hourly(json!({"q": "x", "hourly": 999}), t.path());
        assert_eq!((p["hourly"].as_i64(), p["q"].as_str()), (Some(0), Some("x")));
        assert_eq!(with_hourly(Value::Null, t.path())["hourly"], 0);
    }

    #[test]
    fn many_at_once_is_said_not_refused() {
        let found = json!({"links": [{"url": "a", "have": true}, {"url": "b"}, {"url": "c"}], "failed": [], "repeated": 2, "versions": 1, "stopped": ""});
        let r = queue_answer(&found, 3, &[]);
        let msg = r["message"].as_str().unwrap();
        assert!(r["ok"].as_bool().unwrap() && msg.starts_with("3 en cola."), "{msg}");
        assert!(msg.contains("2 estaban dos veces") && msg.contains("1 es otra versión") && msg.contains("1 ya lo tienes"), "{msg}");
        // YouTube said «wait» in the middle: what was found is queued, the rest is said
        let stop = "YouTube pidió esperar: el catálogo vuelve en una hora.";
        let r = queue_answer(&json!({"links": [{"url": "a"}], "failed": [stop, stop], "stopped": stop}), 1, &[]);
        let msg = r["message"].as_str().unwrap();
        assert!(msg.contains(stop) && msg.contains("Faltan 2"), "{msg}");
        let r = queue_answer(&json!({"links": [], "failed": ["Ese no existe."]}), 0, &[]);
        assert_eq!((r["ok"].as_bool(), r["message"].as_str()), (Some(false), Some("No se pudo poner nada en la cola. 1 no: Ese no existe.")));
        let r = queue_answer(&json!({"links": [{"url": "a"}]}), 0, &["La cola está llena.".into()]);
        assert!(r["message"].as_str().unwrap().ends_with("1 no: La cola está llena."));
    }
}
