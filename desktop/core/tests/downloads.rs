//! A whole job with the real runner and Job object against `bakin-fake-ytdlp` (no network):
//! a song lands with its events and the daily count; ✕ ends yt-dlp *and what it started*;
//! «not a bot» comes back blocked (the queue then pauses 6 h and checks yt-dlp, QA C12/C261);
//! a private list expands; a conversion item and its job; analysis of a link.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use bakin_core::downloads::{self as d, Ctx, NoHooks};
use bakin_core::job::Cancel;
use bakin_core::mediadl as m;
use bakin_core::queue::{Outcome, Queue};
use bakin_core::tools::Tools;
use serde_json::{json, Map, Value};

fn fake() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_bakin-fake-ytdlp"))
}

/// A data folder whose download folder is `<tmp>/dl`.
fn app(t: &Path) -> PathBuf {
    let app = t.join("data");
    std::fs::create_dir_all(&app).unwrap();
    std::fs::write(app.join("ui-settings.json"), json!({"out_dir": t.join("dl").display().to_string()}).to_string()).unwrap();
    app
}

fn tools() -> Tools {
    Tools { ytdlp: Some(fake()), ..Tools::default() }
}

fn item(app: &Path, url: &str) -> Map<String, Value> {
    let ms = m::load_settings(app);
    let mut p = m::preset_by_id(&ms, "bimusic").unwrap();
    p.insert("playlist_delay".into(), json!(0));
    p.insert("sleep_max".into(), json!(0));
    p.insert("sleep_min".into(), json!(0));
    json!({"kind": "media", "title": "x", "mode": "download", "url": url, "preset": Value::Object(p),
        "root": d::library_root(app).display().to_string(), "retry_on_partial": false, "replaces": null, "counts": true})
    .as_object()
    .cloned()
    .unwrap()
}

fn run(app: &Path, it: &Map<String, Value>, cancel: Cancel) -> (Value, Vec<Value>) {
    let ev = Mutex::new(Vec::new());
    let emit = |e: Value| ev.lock().unwrap().push(e);
    let ctx = Ctx { app_dir: app, tools: tools(), emit: &emit, cancel, hooks: &NoHooks };
    let r = d::media_job(&ctx, it);
    (r, ev.into_inner().unwrap())
}

fn alive(pid: u32) -> bool {
    let out = std::process::Command::new("tasklist").args(["/FI", &format!("PID eq {pid}"), "/NH"]).output().unwrap();
    String::from_utf8_lossy(&out.stdout).contains(&pid.to_string())
}

#[test]
fn a_song_lands_with_its_events_and_the_daily_count() {
    let t = tempfile::tempdir().unwrap();
    let app = app(t.path());
    let (r, ev) = run(&app, &item(&app, "https://www.youtube.com/watch?v=abcdefghijk"), Cancel::new());
    assert_eq!(r["outcome"], "ok", "{r} {ev:?}");
    assert_eq!(r["count"], 1);
    let kinds: Vec<&str> = ev.iter().map(|e| e["kind"].as_str().unwrap()).collect();
    for k in ["start", "media_url", "media_item", "media_progress", "media_file", "finished"] {
        assert!(kinds.contains(&k), "{k} in {kinds:?}");
    }
    let file = ev.iter().find(|e| e["kind"] == "media_file").unwrap()["path"].as_str().unwrap().to_string();
    assert!(Path::new(&file).is_file() && file.contains("Música"));
    assert!(t.path().join("dl").join("Música").join(m::MARKER).is_file());
    assert_eq!(d::budget(&app).1, 1);
    assert_eq!(r["history"]["new"], 1);
    // the archive knows it now: the same link again is «ya estaba»
    assert!(std::fs::read_to_string(t.path().join("dl").join("Música").join("archive.txt")).unwrap().contains("abcdefghijk"));
}

#[test]
fn cancel_ends_ytdlp_and_what_it_started() {
    let t = tempfile::tempdir().unwrap();
    let app = app(t.path());
    let cancel = Cancel::new();
    let c2 = cancel.clone();
    let pid_file = t.path().join("dl").join("Música").join("fake-child.pid");
    let pf = pid_file.clone();
    let stopper = std::thread::spawn(move || {
        let until = Instant::now() + Duration::from_secs(20);
        while !pf.is_file() && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(50));
        }
        std::thread::sleep(Duration::from_millis(500));
        c2.set();
    });
    let t0 = Instant::now();
    let (r, _) = run(&app, &item(&app, "https://www.youtube.com/watch?v=slowslowslo"), cancel);
    stopper.join().unwrap();
    assert_eq!(r["outcome"], "cancelled");
    assert!(t0.elapsed() < Duration::from_secs(20), "the ✕ took {:?}", t0.elapsed());
    let pid: u32 = std::fs::read_to_string(&pid_file).unwrap().trim().parse().unwrap();
    let until = Instant::now() + Duration::from_secs(5);
    while alive(pid) && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(100));
    }
    assert!(!alive(pid), "yt-dlp's own child survived the ✕");
}

#[test]
fn youtube_says_not_a_bot_the_lane_waits_six_hours() {
    let t = tempfile::tempdir().unwrap();
    let app = app(t.path());
    let it = item(&app, "https://www.youtube.com/watch?v=botbotbotbo");
    let (r, ev) = run(&app, &it, Cancel::new());
    assert_eq!((r["outcome"].as_str(), r["blocked"].as_bool()), (Some("paused"), Some(true)));
    assert!(ev.iter().any(|e| e["kind"] == "error" && e["message"].as_str().unwrap().starts_with("YouTube está frenando")));
    // what the queue does with it: the lane held 6 h, the link first, and yt-dlp checked now
    let mut q = Queue::new();
    q.add(it.clone()).unwrap();
    let job = q.start_next().unwrap();
    let after = q.finish(&job, &Outcome::from_value(&r), 1000.0);
    assert!(after.check_ytdlp);
    let held = &q.holds["media"];
    assert_eq!(held["until"].as_f64(), Some(1000.0 + 6.0 * 3600.0));
    assert_eq!(q.items[0].data["url"], it["url"]);
}

#[test]
fn a_private_list_expands_once() {
    let t = tempfile::tempdir().unwrap();
    let app = app(t.path());
    let it = match d::start(&app, m::LIKED_MUSIC_URL, &json!({"preset": "biliked"})) {
        d::Start::Queue(v) => v[0].clone(),
        _ => {
            // no tools on this PC: build it as the queue would get it
            json!({"kind": "expand", "title": "Me gusta de YouTube Music", "mode": "download", "url": m::LIKED_MUSIC_URL, "list_preset": "biliked",
                "child_preset": "bimusic", "root": d::library_root(&app).display().to_string()}).as_object().cloned().unwrap()
        }
    };
    assert_eq!(it["kind"], "expand");
    // liked music needs cookies: a browser that isn't there would fail, so a file
    let f = t.path().join("c.txt");
    std::fs::write(&f, "# Netscape HTTP Cookie File\n").unwrap();
    let mut ms = m::load_settings(&app);
    for p in ms["presets"].as_array_mut().unwrap() {
        if p["id"] == "biliked" {
            p["cookies_source"] = json!("file");
            p["cookies_file"] = json!(f.display().to_string());
        }
    }
    m::save_settings(&app, &ms).unwrap();
    let emit = |_: Value| {};
    let ctx = Ctx { app_dir: &app, tools: tools(), emit: &emit, cancel: Cancel::new(), hooks: &NoHooks };
    let r = d::expand_job(&ctx, &it);
    assert_eq!(r["outcome"], "ok", "{r}");
    assert_eq!(r["ids"], json!(["aaaaaaaaaaa", "bbbbbbbbbbb"]));
    assert_eq!(r["child_preset"]["id"], "bimusic");
}

#[test]
fn a_link_is_analyzed_and_a_preset_suggested() {
    let t = tempfile::tempdir().unwrap();
    let app = app(t.path());
    let r = d::analyze(&app, "https://music.youtube.com/watch?v=abcdefghijk", "", false, &tools());
    assert_eq!(r["ok"], true, "{r}");
    assert_eq!((r["type"].as_str(), r["detected"]["kind"].as_str()), (Some("video"), Some("audio")));
    assert_eq!(r["suggested"]["preset"], "bimusic");
    let l = d::analyze(&app, "https://www.youtube.com/playlist?list=PLx", "", false, &tools());
    assert_eq!((l["type"].as_str(), l["count"].as_u64()), (Some("playlist"), Some(2)));
    assert_eq!(l["entries"][0]["have"], false);
    // C950/C951: a radio is analysed as its song; a song in a playlist too, unless the whole list
    let radio = d::analyze(&app, "https://www.youtube.com/watch?v=abcdefghijk&list=RDabcdefghijk", "", true, &tools());
    assert_eq!((radio["type"].as_str(), radio["list_kind"].as_str()), (Some("video"), Some("radio")), "{radio}");
    let mixed = "https://www.youtube.com/watch?v=abcdefghijk&list=PLabcdefghijk";
    let song = d::analyze(&app, mixed, "", false, &tools());
    assert_eq!((song["type"].as_str(), song["list_kind"].as_str(), song["cap"].as_u64()), (Some("video"), Some("mixed"), Some(500)));
    assert_eq!(d::analyze(&app, mixed, "", true, &tools())["type"], "playlist");
}

#[test]
fn a_conversion_item_and_its_job() {
    let t = tempfile::tempdir().unwrap();
    let app = app(t.path());
    let src = t.path().join("foto.png");
    image::RgbImage::from_pixel(64, 48, image::Rgb([1, 2, 3])).save(&src).unwrap();
    let song = t.path().join("tema.mp3");
    std::fs::write(&song, b"x").unwrap();
    let (it, skipped) = d::convert_item(&app, &[src.display().to_string(), song.display().to_string(), "relativo.png".into()], &json!({"target": "jpg"}), &Tools::default()).unwrap();
    assert_eq!(skipped, 1);
    assert_eq!(it["files"].as_array().unwrap().len(), 1);
    assert_eq!(it["title"], "Convertir 1 archivo a JPG");
    // the queue takes it as Python's would (lanes: conversions ahead of the music)
    let mut q = Queue::new();
    q.add(item(&app, "https://youtu.be/abcdefghijk")).unwrap();
    q.add(it.clone()).unwrap();
    assert_eq!(q.items[0].kind(), "convert");
    let ev = Mutex::new(Vec::new());
    let emit = |e: Value| ev.lock().unwrap().push(e);
    let ctx = Ctx { app_dir: &app, tools: Tools::default(), emit: &emit, cancel: Cancel::new(), hooks: &NoHooks };
    let r = d::convert_job(&ctx, &it);
    assert_eq!(r["outcome"], "ok");
    assert!(t.path().join("foto.jpg").is_file());
    assert!(d::convert_item(&app, &[song.display().to_string()], &json!({"target": "jpg"}), &Tools::default()).is_err());
    // never a file inside Bakin's private data
    let private = app.join("x.png");
    image::RgbImage::new(2, 2).save(&private).unwrap();
    assert!(d::convert_input(&app, &private.display().to_string()).is_none());
}
