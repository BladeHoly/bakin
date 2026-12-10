//! tests/test_background.py ported to bakin-core::queue and ::scheduler (PLAN-1.0 α5, Q1/Q2/Q6):
//! the queue saved to disk, the running job kept first, timed pauses that lift themselves, the
//! daily limit «until tomorrow 00:05», YouTube's pushback (6 h) and Wallhaven's (1 h) retrying
//! that link first, the private list expanded into its songs, the follow history of 30,
//! «cancel this one» keeping the rest. Then what the Rust side adds: the lanes and their order,
//! the limits and duplicates, the download hours across midnight, the yt-dlp check rules, and
//! `queue.json` byte for byte with what Python writes (tests/fixtures/core/queue).
#![cfg(feature = "queue")]

use std::path::{Path, PathBuf};

use bakin_core::queue::{self, Outcome, Queue};
use bakin_core::scheduler::{self, Gate, Hours, MediaSettings};
use chrono::{NaiveDate, NaiveDateTime};
use serde_json::{json, Map, Value};

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..").join("tests").join("fixtures").join("core").join("queue")
}

fn obj(v: Value) -> Map<String, Value> {
    v.as_object().cloned().unwrap()
}

fn preset(id: &str) -> Value {
    json!({"id": id, "name": "Música", "mode": "audio", "audio_format": "opus", "cookies_mode": "off"})
}

/// A music link as the engine hands it over (`queue_take`), in queue.json's shape.
fn media(v: &str) -> Map<String, Value> {
    obj(json!({"kind": "media", "title": format!("youtube.com/watch?v={v} · Música (OPUS)"), "mode": "download",
               "url": format!("https://www.youtube.com/watch?v={v}"), "preset": preset("bimusic"),
               "root": "C:\\dl", "retry_on_partial": false, "replaces": null, "counts": true}))
}

fn wallhaven(label: &str) -> Map<String, Value> {
    obj(json!({"kind": "wallhaven", "title": format!("Wallhaven: {label} (24 fondos)"), "mode": "download",
               "job": {"type": "search", "filters": {"q": label}, "limit": 24, "label": label}, "root": "C:\\dl"}))
}

fn convert(file: &str) -> Map<String, Value> {
    obj(json!({"kind": "convert", "title": "Convertir 1 archivo a MP3", "mode": "convert",
               "files": [file], "opts": {"target": "mp3", "max_posts": 0}}))
}

fn urls(q: &Queue) -> Vec<String> {
    q.items.iter().map(|i| i.data["url"].as_str().unwrap_or_default().chars().rev().take(11).collect::<String>().chars().rev().collect()).collect()
}

fn kinds(q: &Queue) -> Vec<&str> {
    q.items.iter().map(|i| i.kind()).collect()
}

const NOW: f64 = 1_800_000_000.0;

fn at(y: i32, m: u32, d: u32, h: u32, min: u32) -> NaiveDateTime {
    NaiveDate::from_ymd_opt(y, m, d).unwrap().and_hms_opt(h, min, 0).unwrap()
}

/// Local time as seconds, for the tests: as if the PC's clock were UTC.
fn utc(n: NaiveDateTime) -> f64 {
    n.and_utc().timestamp() as f64
}

// ------------------------------------------------------------- test_background.py

#[test]
fn queue_survives_a_restart() {
    let t = tempfile::tempdir().unwrap();
    let file = t.path().join("queue.json");
    let mut a = Queue::new();
    for v in ["aaaaaaaaaaa", "bbbbbbbbbbb"] {
        a.add(media(v)).unwrap();
    }
    a.pause("prueba", Some(NOW + 3600.0), "all");
    a.save(&file).unwrap();
    let b = Queue::load(&file);
    assert_eq!(urls(&b), ["aaaaaaaaaaa", "bbbbbbbbbbb"]);
    assert!(b.paused() && b.paused_until() == Some(NOW + 3600.0) && b.pause_reason() == "prueba");
    assert_eq!(b.items[0].data["preset"]["id"], "bimusic");
}

#[test]
fn shutdown_keeps_the_running_job_first() {
    let t = tempfile::tempdir().unwrap();
    let file = t.path().join("queue.json");
    let mut a = Queue::new();
    a.add(media("aaaaaaaaaaa")).unwrap();
    a.add(media("bbbbbbbbbbb")).unwrap();
    let running = a.start_next().unwrap(); // as if it were downloading
    assert_eq!(running.data["url"].as_str().unwrap().len(), 43);
    a.shutdown();
    a.save(&file).unwrap();
    // the job that comes back after the app closed changes nothing
    a.finish(&running, &Outcome::named("cancelled"), NOW);
    let b = Queue::load(&file);
    assert_eq!(urls(&b), ["aaaaaaaaaaa", "bbbbbbbbbbb"]);
    assert!(b.current.is_none());
}

#[test]
fn timed_pause_lifts_itself() {
    let mut a = Queue::new();
    a.pause("límite", Some(NOW + 60.0), "all");
    assert!(!a.lift_over(NOW));
    assert!(a.lift_over(NOW + 61.0));
    assert!(!a.paused() && a.paused_until().is_none());
}

#[test]
fn daily_limit_pauses_until_tomorrow() {
    let ms = MediaSettings { daily_limit: 2, downloads_today: ("2027-01-15".into(), 2), ..Default::default() };
    let now = at(2027, 1, 15, 21, 30);
    let mut a = Queue::new();
    a.add(media("aaaaaaaaaaa")).unwrap();
    let gate = scheduler::gate(a.peek_next().unwrap(), &ms, now, utc).expect("held");
    let Gate { reason, until, scope } = gate;
    assert_eq!(scope, "media");
    assert_eq!(until, utc(at(2027, 1, 16, 0, 5))); // «mañana 00:05»
    assert!(reason.contains("límite diario de 2"), "{reason}");
    a.pause(&reason, Some(until), scope);
    assert!(a.start_next().is_none(), "nothing ran");
    assert!(a.paused() && a.paused_until() > Some(utc(now) + 60.0));
    assert!(a.pause_reason().contains("límite diario") && a.items.len() == 1);
    // a new day: the counter starts again
    let tomorrow = at(2027, 1, 16, 0, 6);
    assert_eq!(scheduler::budget(&ms, &tomorrow), (2, 0));
    assert!(scheduler::gate(&a.items[0], &ms, tomorrow, utc).is_none());
    // a song that doesn't count (better copies) isn't held by the limit
    let mut free = media("ccccccccccc");
    free.insert("counts".into(), json!(false));
    let free = Queue::item(9, free);
    assert!(scheduler::gate(&free, &ms, now, utc).is_none());
}

#[test]
fn media_job_gets_the_remaining_budget_and_requeues_at_the_limit() {
    let ms = MediaSettings { daily_limit: 10, downloads_today: ("2027-01-15".into(), 7), ..Default::default() };
    let now = at(2027, 1, 15, 12, 0);
    assert_eq!(scheduler::budget(&ms, &now), (10, 7));
    assert_eq!(scheduler::remaining(&ms, &now, true), Some(3));
    assert_eq!(scheduler::remaining(&ms, &now, false), None);
    assert_eq!(scheduler::remaining(&MediaSettings::default(), &now, true), None);
    // the list ran out of today's budget: back first, it goes on tomorrow from where it was
    let mut a = Queue::new();
    a.add(media("aaaaaaaaaaa")).unwrap();
    a.add(media("bbbbbbbbbbb")).unwrap();
    let item = a.start_next().unwrap();
    a.finish(&item, &Outcome::named("requeue"), NOW);
    assert_eq!(urls(&a), ["aaaaaaaaaaa", "bbbbbbbbbbb"]);
}

#[test]
fn youtube_pushback_pauses_for_hours_and_retries_that_link_first() {
    let mut a = Queue::new();
    a.add(media("aaaaaaaaaaa")).unwrap();
    a.add(media("bbbbbbbbbbb")).unwrap();
    let item = a.start_next().unwrap();
    let after = a.finish(&item, &Outcome { blocked: true, ..Outcome::named("paused") }, NOW);
    assert!(a.paused() && a.paused_until().unwrap() > NOW + 5.0 * 3600.0);
    assert_eq!(a.paused_until(), Some(NOW + 6.0 * 3600.0));
    assert_eq!(a.pause_scope(), "media");
    assert!(a.pause_reason().contains("YouTube frenó"));
    assert_eq!(urls(&a), ["aaaaaaaaaaa", "bbbbbbbbbbb"]);
    assert!(after.check_ytdlp, "what fixed it every time: a newer yt-dlp");
}

#[test]
fn wallhaven_pushback_holds_only_wallpapers_for_an_hour() {
    let mut a = Queue::new();
    a.add(media("aaaaaaaaaaa")).unwrap();
    a.add(wallhaven("gatos")).unwrap();
    let item = a.start_next().unwrap();
    assert_eq!(item.kind(), "wallhaven"); // its lane goes ahead of the music
    let after = a.finish(&item, &Outcome { blocked: true, ..Outcome::named("paused") }, NOW);
    assert!(!after.check_ytdlp);
    assert_eq!(a.holds.keys().collect::<Vec<_>>(), ["wallhaven"]);
    assert_eq!(a.holds["wallhaven"]["until"], json!(NOW + 3600.0));
    assert_eq!(kinds(&a), ["wallhaven", "media"]);
    // music goes on meanwhile
    assert_eq!(a.start_next().unwrap().kind(), "media");
}

#[test]
fn liked_music_is_listed_once_then_downloaded_without_the_account() {
    let mut a = Queue::new();
    let mut exp = media("x");
    exp = obj(json!({"kind": "expand", "title": "Me gusta de YouTube Music", "mode": "download",
                     "url": "https://music.youtube.com/playlist?list=LM", "list_preset": "biliked",
                     "child_preset": "bimusic", "root": exp["root"].clone()}));
    a.add(exp).unwrap();
    let item = a.start_next().unwrap();
    // the engine read the list with the cookies and left out what the archive has
    let out = Outcome { children: vec!["aaaaaaaaaaa".into(), "ccccccccccc".into()], child_preset: Some(preset("bimusic")),
                        ..Outcome::named("ok") };
    a.finish(&item, &out, NOW);
    assert_eq!(urls(&a), ["aaaaaaaaaaa", "ccccccccccc"]);
    assert!(a.items.iter().all(|k| k.kind() == "media" && k.data["preset"]["id"] == "bimusic"));
    assert_eq!(a.items[0].data["title"], "Me gusta de YouTube Music: aaaaaaaaaaa");
    assert_eq!(a.items[0].data["retry_on_partial"], false);
}

#[test]
fn queueing_a_link_tells_the_window() {
    let mut a = Queue::new();
    let waiting = a.add(media("aaaaaaaaaaa")).unwrap();
    assert_eq!(waiting, 0); // nothing ahead: it starts now
    let st = a.state(0, 0);
    assert_eq!(st["total"], 1);
    assert_eq!(st["items"][0]["status"], "pending");
    assert_eq!(a.add(media("bbbbbbbbbbb")).unwrap(), 1);
}

#[test]
fn follow_history_keeps_the_last_30() {
    let t = tempfile::tempdir().unwrap();
    let file = t.path().join("follows.json");
    let url = "https://www.youtube.com/playlist?list=PLabc";
    scheduler::save_follows(&file, &[json!({"id": "f1", "kind": "media", "url": url, "every_hours": 24, "last_check": 0, "enabled": true})]).unwrap();
    for n in 0..32 {
        let entry = json!({"at": NOW + n as f64, "outcome": "ok", "new": 2, "skipped": 1, "failed": ["El video es privado."]});
        let mut f = scheduler::load_follows(&file);
        // the same list, written differently, is the same follow
        assert!(scheduler::record_history(&mut f, &format!("{}/", url.to_uppercase()), entry));
        scheduler::save_follows(&file, &f).unwrap();
    }
    let h = scheduler::load_follows(&file)[0]["history"].as_array().unwrap().clone();
    assert_eq!(h.len(), 30);
    assert_eq!((h[29]["new"].clone(), h[29]["skipped"].clone()), (json!(2), json!(1)));
    assert_eq!(h[29]["at"], json!(NOW + 31.0));
    assert!(h[29]["failed"][0].as_str().unwrap().contains("privado"));
    // another link isn't a follow
    let mut f = scheduler::load_follows(&file);
    assert!(!scheduler::record_history(&mut f, "https://youtu.be/zzz", json!({})));
}

#[test]
fn cancel_current_keeps_the_queue() {
    let mut a = Queue::new();
    a.add(media("aaaaaaaaaaa")).unwrap();
    a.add(media("bbbbbbbbbbb")).unwrap();
    assert!(a.current.is_none()); // nothing running yet: nothing to cancel
    let item = a.start_next().unwrap();
    assert!(a.current.is_some());
    a.finish(&item, &Outcome::named("cancelled"), NOW);
    assert_eq!(urls(&a), ["bbbbbbbbbbb"]); // the next one still waits
}

// ------------------------------------------------------------- what Rust adds

#[test]
fn wallpapers_and_conversions_go_ahead_of_the_music() {
    let t = tempfile::tempdir().unwrap();
    let f = t.path().join("a.wav");
    std::fs::write(&f, b"x").unwrap();
    let mut a = Queue::new();
    a.add(media("aaaaaaaaaaa")).unwrap();
    a.add(media("bbbbbbbbbbb")).unwrap();
    assert_eq!(a.add(wallhaven("gatos")).unwrap(), 0);
    assert_eq!(a.add(convert(f.to_str().unwrap())).unwrap(), 1);
    assert_eq!(a.add(wallhaven("perros")).unwrap(), 2);
    assert_eq!(kinds(&a), ["wallhaven", "convert", "wallhaven", "media", "media"]);
    // with something running, it counts too; held, the item itself waits
    a.start_next().unwrap();
    a.lane_pause("wallhaven");
    assert_eq!(a.add(wallhaven("aves")).unwrap(), 4);
}

#[test]
fn a_held_lane_never_holds_the_others() {
    let mut a = Queue::new();
    a.add(media("aaaaaaaaaaa")).unwrap();
    a.add(wallhaven("gatos")).unwrap();
    a.pause("Se llegó al límite diario (prueba).", Some(NOW + 3600.0), "media");
    let st = a.state(10, 10);
    assert_eq!((st["paused"].clone(), st["scope"].clone()), (json!(true), json!("media")));
    // rows by lane: music first (held), then the wallpapers (they go first all the same)
    assert_eq!((st["items"][0]["lane"].clone(), st["items"][0]["status"].clone()), (json!("media"), json!("paused")));
    assert_eq!((st["items"][1]["lane"].clone(), st["items"][1]["status"].clone()), (json!("wallhaven"), json!("pending")));
    assert_eq!((st["daily_limit"].clone(), st["downloads_today"].clone()), (json!(10), json!(10)));
    assert_eq!(a.start_next().unwrap().kind(), "wallhaven");
    assert!(a.start_next().is_none());
    // «Pausar» on everything, then «Reanudar» on one lane
    a.lane_pause("");
    assert_eq!(a.pause_scope(), "all");
    a.lane_resume("media");
    assert_eq!(a.holds.keys().collect::<Vec<_>>(), ["wallhaven", "convert"]);
    a.resume_all();
    assert!(!a.paused());
}

#[test]
fn state_like_the_engines() {
    let mut a = Queue::new();
    for n in 0..60 {
        a.add(media(&format!("v{n:010}"))).unwrap();
    }
    a.add(wallhaven("gatos")).unwrap();
    let running = a.start_next().unwrap();
    let st = a.state(0, 0);
    // the running one, then up to 50 per lane
    assert_eq!(st["items"].as_array().unwrap().len(), 1 + 50);
    assert_eq!(st["items"][0]["status"], "running");
    assert_eq!(st["items"][0]["lane"], "wallhaven");
    assert_eq!(st["total"], 61);
    let lanes = st["lanes"].as_array().unwrap();
    assert_eq!(lanes.iter().map(|l| l["id"].as_str().unwrap()).collect::<Vec<_>>(), ["media", "wallhaven", "convert"]);
    assert_eq!(lanes[0], json!({"id": "media", "name": "Música y video", "count": 60, "running": false, "held": null}));
    assert_eq!(lanes[1]["count"], 1);
    assert_eq!(lanes[1]["running"], true);
    assert_eq!(st["paused"], false);
    assert_eq!(st["scope"], Value::Null);
    let keys: Vec<&str> = st.as_object().unwrap().keys().map(String::as_str).collect();
    assert_eq!(keys, ["items", "lanes", "paused", "total", "paused_until", "reason", "scope", "daily_limit", "downloads_today"]);
    a.finish(&running, &Outcome::named("ok"), NOW);
    assert_eq!(a.state(0, 0)["total"], 60);
}

#[test]
fn limits_and_duplicates_like_the_engines() {
    let mut a = Queue::new();
    a.add(media("aaaaaaaaaaa")).unwrap();
    assert_eq!(a.add(media("aaaaaaaaaaa")).unwrap_err(), "Ese enlace ya está en la cola con ese preset.");
    // the same link with another format is another job
    let mut mp3 = media("aaaaaaaaaaa");
    mp3["preset"]["audio_format"] = json!("mp3");
    a.add(mp3).unwrap();
    // also while it runs
    let running = a.start_next().unwrap();
    assert!(a.add(media("aaaaaaaaaaa")).is_err());
    a.finish(&running, &Outcome::named("ok"), NOW);
    a.add(wallhaven("gatos")).unwrap();
    assert_eq!(a.add(wallhaven("gatos")).unwrap_err(), "Eso ya está en la cola.");
    for n in 0..(queue::WALLHAVEN_LIMIT - 1) {
        a.add(wallhaven(&format!("w{n}"))).unwrap();
    }
    assert_eq!(a.add(wallhaven("una más")).unwrap_err(), "Ya hay 200 pedidos de Wallhaven en la cola.");
    let mut b = Queue::new();
    for n in 0..queue::QUEUE_LIMIT {
        b.add(media(&format!("{n:011}"))).unwrap();
    }
    assert_eq!(b.add(media("zzzzzzzzzzz")).unwrap_err(), "La cola ya tiene 2000 trabajos.");
    assert_eq!(b.add(obj(json!({"kind": "nada", "title": "x", "mode": "download"}))).unwrap_err(), "Ese trabajo no es válido.");
}

#[test]
fn removing_and_cancelling() {
    let mut a = Queue::new();
    a.add(media("aaaaaaaaaaa")).unwrap();
    a.add(media("bbbbbbbbbbb")).unwrap();
    a.lane_pause("media");
    let id = a.items[0].id;
    assert!(a.remove(id));
    assert!(!a.remove(id));
    assert!(a.paused()); // something still waits: the pause stays
    let id = a.items[0].id;
    assert!(a.remove(id));
    assert!(!a.paused()); // nothing left: no pause either
    a.add(media("ccccccccccc")).unwrap();
    a.pause("x", None, "all");
    a.cancel_all();
    assert!(a.items.is_empty() && !a.paused());
}

#[test]
fn a_site_that_says_stop_holds_its_lane() {
    let mut a = Queue::new();
    a.add(media("aaaaaaaaaaa")).unwrap();
    a.add(media("bbbbbbbbbbb")).unwrap();
    let item = a.start_next().unwrap();
    a.finish(&item, &Outcome::named("stopped"), NOW);
    assert_eq!(a.holds["media"]["reason"], "El sitio pidió parar: Reanudar cuando quieras.");
    assert_eq!(a.holds["media"]["until"], Value::Null);
    // with nothing behind it, nothing to hold
    let mut b = Queue::new();
    b.add(media("aaaaaaaaaaa")).unwrap();
    let item = b.start_next().unwrap();
    b.finish(&item, &Outcome::named("stopped"), NOW);
    assert!(!b.paused());
}

#[test]
fn the_engine_dying_mid_job_loses_nothing() {
    // PAR §28.29 / Q3: engine-exit no longer clears anything; the job comes back first, held
    let mut a = Queue::new();
    a.add(media("aaaaaaaaaaa")).unwrap();
    a.add(media("bbbbbbbbbbb")).unwrap();
    let item = a.start_next().unwrap();
    a.finish(&item, &Outcome::engine_gone(), NOW);
    assert_eq!(urls(&a), ["aaaaaaaaaaa", "bbbbbbbbbbb"]);
    assert!(a.pause_reason().contains("motor"));
}

#[test]
fn convert_jobs_whose_files_are_gone_are_dropped_on_load() {
    let t = tempfile::tempdir().unwrap();
    let keep = t.path().join("a.wav");
    std::fs::write(&keep, b"x").unwrap();
    let gone = t.path().join("b.wav");
    let file = t.path().join("queue.json");
    let text = json!({"items": [
        convert(keep.to_str().unwrap()), convert(gone.to_str().unwrap()),
        {"kind": "retired", "title": "@x", "mode": "download"},
        {"kind": "media", "title": "sin url", "mode": "download"},
        {"kind": "wallhaven", "title": "sin root", "mode": "download", "job": {}}],
        "holds": {"media": {"until": null, "reason": "x"}, "otra": {"until": null, "reason": "y"}}, "_v": 1});
    std::fs::write(&file, text.to_string()).unwrap();
    let q = Queue::load(&file);
    assert_eq!(kinds(&q), ["convert"]);
    assert_eq!(q.items[0].data["files"], json!([keep.to_str().unwrap()]));
    assert_eq!(q.holds.keys().collect::<Vec<_>>(), ["media"]);
    // the old single pause (0.13 and before) is per lane now
    let old = json!({"items": [], "paused": true, "scope": "media", "reason": "límite", "paused_until": 5e9});
    std::fs::write(&file, old.to_string()).unwrap();
    let q = Queue::load(&file);
    assert_eq!(q.holds, obj(json!({"media": {"until": 5e9, "reason": "límite"}})));
    // nothing there, or not JSON: an empty queue
    std::fs::write(&file, "{no").unwrap();
    assert!(Queue::load(&file).items.is_empty());
    assert!(Queue::load(&t.path().join("none.json")).items.is_empty());
}

// -------------------------------------------------- queue.json, byte for byte

#[test]
fn a_python_queue_comes_back_byte_for_byte() {
    // tests/fixtures/core/queue/queue-python.json: saved by bakin.service (test_queue_fixture
    // in tests/test_background.py keeps it current); loaded and saved by Rust, the same bytes
    let src = fixtures().join("queue-python.json");
    let want = std::fs::read_to_string(&src).unwrap();
    let t = tempfile::tempdir().unwrap();
    // its conversion's file must exist for the job to be kept, like on the engine's side
    let wav = t.path().join("tema.wav");
    std::fs::write(&wav, b"x").unwrap();
    let text = want.replace("@WAV@", &wav.to_string_lossy().replace('\\', "\\\\"));
    let file = t.path().join("queue.json");
    std::fs::write(&file, &text).unwrap();
    let q = Queue::load(&file);
    assert_eq!(kinds(&q), ["wallhaven", "convert", "media", "media", "expand"]);
    q.save(&file).unwrap();
    assert_eq!(std::fs::read_to_string(&file).unwrap(), text);
    // and its state, as the window sees it
    let st = q.state(40, 3);
    assert_eq!(st["lanes"][0]["held"], json!({"until": 1800003600.5, "reason": "Se llegó al límite diario (prueba)."}));
    assert_eq!(st["scope"], "media");
}

#[test]
fn queue_json_is_written_like_python() {
    let mut a = Queue::new();
    let mut m = media("aaaaaaaaaaa");
    m.insert("title".into(), json!("Ñandú \"quoted\" · tab\t"));
    a.add(m).unwrap();
    a.pause("Pausada por ti.", Some(1_800_000_000.25), "media");
    // separators=(",", ":"), ensure_ascii=False, "_v" last
    let text = a.to_text();
    assert!(text.starts_with(r#"{"items":[{"kind":"media","title":"Ñandú \"quoted\" · tab\t","mode":"download","url":"#), "{text}");
    assert!(text.ends_with(r#""holds":{"media":{"until":1800000000.25,"reason":"Pausada por ti."}},"_v":1}"#), "{text}");
    assert!(!text.contains('\n'));
}

// --------------------------------------------------------------- the scheduler

#[test]
fn download_hours_across_midnight() {
    let night = Hours { enabled: true, from: 23, to: 7 };
    assert!(scheduler::outside_hours(&night, at(2027, 1, 15, 23, 30)).is_none());
    assert!(scheduler::outside_hours(&night, at(2027, 1, 16, 3, 0)).is_none());
    let (why, start) = scheduler::outside_hours(&night, at(2027, 1, 16, 7, 0)).unwrap();
    assert_eq!(why, "Fuera del horario de descargas (23:00–07:00). Empieza sola a las 23:00.");
    assert_eq!(start, at(2027, 1, 16, 23, 0)); // later today
    let day = Hours { enabled: true, from: 1, to: 8 };
    assert!(scheduler::outside_hours(&day, at(2027, 1, 15, 1, 0)).is_none());
    assert_eq!(scheduler::outside_hours(&day, at(2027, 1, 15, 8, 0)).unwrap().1, at(2027, 1, 16, 1, 0)); // tomorrow
    assert_eq!(scheduler::outside_hours(&day, at(2027, 1, 15, 0, 59)).unwrap().1, at(2027, 1, 15, 1, 0)); // in a minute
    // off, or the same hour twice: always
    assert!(scheduler::outside_hours(&Hours { enabled: false, from: 1, to: 8 }, at(2027, 1, 15, 12, 0)).is_none());
    assert!(scheduler::outside_hours(&Hours { enabled: true, from: 5, to: 5 }, at(2027, 1, 15, 12, 0)).is_none());
}

#[test]
fn the_hours_hold_downloads_but_not_conversions() {
    let ms = MediaSettings { hours: Hours { enabled: true, from: 1, to: 8 }, ..Default::default() };
    let noon = at(2027, 1, 15, 12, 0);
    let mut a = Queue::new();
    a.add(convert("C:\\x.wav")).unwrap();
    a.add(media("aaaaaaaaaaa")).unwrap();
    assert!(scheduler::gate(&a.items[0], &ms, noon, utc).is_none());
    let g = scheduler::gate(&a.items[1], &ms, noon, utc).unwrap();
    assert_eq!((g.scope, g.until), ("downloads", utc(at(2027, 1, 16, 1, 0))));
    a.pause(&g.reason, Some(g.until), g.scope);
    assert_eq!(a.holds.keys().collect::<Vec<_>>(), ["media", "wallhaven"]);
    // the user turns the hours off: that pause goes, others stay
    a.pause("YouTube frenó", Some(NOW), "convert");
    assert!(a.lift_reason_prefix("Fuera del horario"));
    assert_eq!(a.holds.keys().collect::<Vec<_>>(), ["convert"]);
}

#[test]
fn media_json_read_like_mediadl() {
    let t = tempfile::tempdir().unwrap();
    let f = t.path().join("media.json");
    std::fs::write(&f, r#"{"_v": 1, "presets": [], "daily_limit": "40", "hours": {"enabled": 1, "from": 30, "to": 0},
                          "downloads_today": {"date": "2027-01-15", "count": 3}, "auto_update": false}"#).unwrap();
    let ms = MediaSettings::load(&f);
    assert_eq!(ms.daily_limit, 40);
    assert_eq!(ms.hours, Hours { enabled: true, from: 23, to: 0 });
    assert_eq!(ms.downloads_today, ("2027-01-15".to_string(), 3));
    assert!(!ms.auto_update);
    let none = MediaSettings::load(&t.path().join("nope.json"));
    assert_eq!((none.daily_limit, none.hours, none.auto_update), (0, Hours { enabled: false, from: 1, to: 8 }, true));
}

#[test]
fn ytdlp_daily_check_rules() {
    let started = NOW;
    let day = 24.0 * 3600.0;
    let c = scheduler::YtdlpCheck::default();
    // never in the first five minutes after Bakin started (OPT F8, I4)
    assert!(!c.due(started + 299.0, started, false, false, 0.0));
    assert!(c.due(started + 300.0, started, false, false, 0.0));
    // not while a job runs, nor mid-game
    assert!(!c.due(started + 400.0, started, true, false, 0.0));
    assert!(!c.due(started + 400.0, started, false, true, 0.0));
    // once a day, counting the date on disk (tools/state.json)
    assert!(!c.due(started + day, started, false, false, started + 10.0));
    assert!(c.due(started + day + 10.0, started, false, false, started + 10.0));
    let checked = scheduler::YtdlpCheck { checked_at: started + day, force: false };
    assert!(!checked.due(started + day + 20.0, started, false, false, 0.0));
    // after YouTube's pushback: at once (still never right at start, nor mid-game)
    let forced = scheduler::YtdlpCheck { checked_at: started + day, force: true };
    assert!(forced.due(started + day + 20.0, started, false, false, 0.0));
    assert!(!forced.due(started + 20.0, started, false, false, 0.0));
    assert!(!forced.due(started + day + 20.0, started, false, true, 0.0));
}

#[test]
fn tools_state_dates_are_read() {
    let t = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(t.path().join("tools")).unwrap();
    std::fs::write(t.path().join("tools").join("state.json"), r#"{"yt-dlp": {"checked_at": "2027-01-15T10:00:00Z"}}"#).unwrap();
    assert_eq!(scheduler::tools_checked(t.path(), "yt-dlp"), utc(at(2027, 1, 15, 10, 0)));
    assert_eq!(scheduler::tools_checked(t.path(), "ffmpeg"), 0.0);
}

#[test]
fn follows_come_due() {
    let f = vec![
        json!({"id": "a", "kind": "media", "url": "u1", "every_hours": 24, "last_check": NOW - 25.0 * 3600.0, "enabled": true}),
        json!({"id": "b", "kind": "media", "url": "u2", "every_hours": 24, "last_check": NOW - 3600.0, "enabled": true}),
        json!({"id": "c", "kind": "wallhaven", "url": "wallhaven:x", "every_hours": 1, "last_check": 0}),
        json!({"id": "d", "kind": "media", "url": "u4", "last_check": 0, "enabled": false}),
        json!({"id": "e", "kind": "retired", "url": "u5", "last_check": 0}),
    ];
    let due: Vec<String> = scheduler::follows_due(&f, NOW).iter().map(|x| x["id"].as_str().unwrap().to_string()).collect();
    assert_eq!(due, ["a", "c"]);
    let mut f = f;
    scheduler::mark_checked(&mut f, "a", NOW);
    assert_eq!(f[0]["last_check"], json!(NOW));
    assert!(scheduler::follows_due(&f, NOW).iter().all(|x| x["id"] != "a"));
}

#[test]
fn follows_json_is_written_like_python() {
    // indent=1, ensure_ascii=False, text mode (CRLF on Windows), "_v" last; entries without a
    // url are dropped like _load_follows does
    let t = tempfile::tempdir().unwrap();
    let file = t.path().join("follows.json");
    std::fs::write(&file, r#"{"_v": 1, "follows": [{"id": "a", "url": "https://x/ñ", "every_hours": 24}, {"id": "b"}, 3]}"#).unwrap();
    let f = scheduler::load_follows(&file);
    assert_eq!(f.len(), 1);
    scheduler::save_follows(&file, &f).unwrap();
    let nl = if cfg!(windows) { "\r\n" } else { "\n" };
    let want = ["{", " \"follows\": [", "  {", "   \"id\": \"a\",", "   \"url\": \"https://x/ñ\",", "   \"every_hours\": 24", "  }", " ],", " \"_v\": 1", "}"].join(nl);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), want);
}
