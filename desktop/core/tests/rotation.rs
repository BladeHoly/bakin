//! The native wallpaper rotation in a test copy (QA C390–C393): two dry monitors, a folder of
//! generated photos, never the user's desktop. Its own process, because it sets BAKIN_HOME.

use std::path::Path;

use bakin_core::rotation::{Advance, Rotation};
use serde_json::{json, Map, Value};

fn png(path: &Path, w: u32, h: u32) {
    image::RgbImage::from_pixel(w, h, image::Rgb([40, 90, 160])).save(path).unwrap();
}

fn save(dir: &Path, cfg: &Map<String, Value>) {
    bakin_core::write_text_atomic(&dir.join("wallpapers.json"), &serde_json::to_string_pretty(cfg).unwrap()).unwrap();
}

/// A test copy with two dry monitors and a folder of photos (the tests share BAKIN_HOME's
/// presence, never its folder: each has its own data folder).
fn copy() -> (tempfile::TempDir, std::path::PathBuf, Rotation) {
    let t = tempfile::tempdir().unwrap();
    std::env::set_var("BAKIN_HOME", t.path());
    std::env::set_var("BAKIN_DRY_MONITORS", "1920x1080,1080x1920");
    let photos = t.path().join("photos");
    std::fs::create_dir_all(&photos).unwrap();
    for i in 0..4 {
        png(&photos.join(format!("w{i}.png")), 32, 18);
    }
    png(&photos.join("tall.png"), 18, 32);
    let r = Rotation::new(t.path());
    (t, photos, r)
}

fn turn_on(dir: &Path, r: &Rotation, key: &str, folder: &Path) {
    let mut cfg = r.load();
    cfg.insert("monitors".into(), json!({ key: { "on": true, "source": { "kind": "folder", "label": "x", "folders": [folder.to_string_lossy()], "metas": [] }, "every_min": 60, "order": "ordered", "fit": true, "last_at": 0.0, "history": [] } }));
    cfg.insert("other".into(), json!("kept"));
    save(dir, &cfg);
}

#[test]
fn c390_turned_on_it_shows_its_first_photo_then_waits_and_can_go_back() {
    let (t, photos, r) = copy();
    assert_eq!(r.sync(None).unwrap(), Advance::default(), "the first look only takes note");
    turn_on(t.path(), &r, "1920x1080", &photos);
    let a = r.sync(None).unwrap();
    assert_eq!(a.changed, vec!["1920x1080"]);
    let dry: Vec<Value> = serde_json::from_str(&std::fs::read_to_string(t.path().join("wallpaper-dry.json")).unwrap()).unwrap();
    assert!(dry[0]["path"].as_str().unwrap().ends_with("w0.png"), "{dry:?}");
    assert!(r.advance(None, false, None).unwrap().changed.is_empty(), "not its time yet");
    // «Siguiente», then «Volver al anterior»
    r.advance(Some("1920x1080"), true, None).unwrap();
    assert!(r.status()["monitors"][0]["current"].as_str().unwrap().ends_with("w1.png"));
    assert_eq!(r.status()["monitors"][0]["can_go_back"], true);
    assert!(r.back("1920x1080").unwrap().unwrap().ends_with("w0.png"));
    // the vertical photo never goes on the landscape monitor; keys Bakin doesn't know stay
    assert!(r.load()["monitors"]["1920x1080"]["history"].as_array().unwrap().iter().all(|h| !h.as_str().unwrap().ends_with("tall.png")));
    assert_eq!(r.load()["other"], "kept");
    // paused: the timer does nothing, «Siguiente» still does
    r.set_paused(true).unwrap();
    let mut cfg = r.load();
    cfg["monitors"]["1920x1080"]["last_at"] = json!(0.0);
    save(t.path(), &cfg);
    assert!(r.advance(None, false, None).unwrap().changed.is_empty());
    assert_eq!(r.advance(None, true, None).unwrap().changed.len(), 1);
    assert_eq!(r.summary(), (true, true));
}

#[test]
fn c391_outside_changes_win_and_missing_things_are_said() {
    let (t, photos, r) = copy();
    turn_on(t.path(), &r, "1920x1080", &photos);
    r.advance(None, true, None).unwrap();
    // a photo deleted from Explorer is skipped
    std::fs::remove_file(photos.join("w1.png")).unwrap();
    let mut cfg = r.load();
    cfg["monitors"]["1920x1080"]["last_at"] = json!(0.0);
    save(t.path(), &cfg);
    // the user put their own background from Windows: the rotation stops instead of fighting
    std::fs::write(t.path().join("wallpaper-dry-now.json"), r#"{"1": "D:\\Fotos\\mine.jpg"}"#).unwrap();
    let a = r.advance(None, false, None).unwrap();
    assert_eq!(a.stopped, vec![("1920x1080".to_string(), 1)]);
    assert_eq!(r.load()["monitors"]["1920x1080"]["on"], false);
    assert_eq!(r.status()["monitors"][0]["stopped"], "outside");
    // turned on again: it rotates (w2: w1 is gone) and forgets why it had stopped
    std::fs::remove_file(t.path().join("wallpaper-dry-now.json")).unwrap();
    let mut cfg = r.load();
    cfg["monitors"]["1920x1080"]["on"] = json!(true);
    save(t.path(), &cfg);
    assert_eq!(r.advance(None, true, None).unwrap().changed.len(), 1);
    assert!(r.status()["monitors"][0]["current"].as_str().unwrap().ends_with("w2.png"));
    assert!(r.status()["monitors"][0]["stopped"].is_null());
    // a folder that's gone says so instead of failing in silence
    std::fs::remove_dir_all(&photos).unwrap();
    r.advance(None, true, None).unwrap();
    assert!(r.status()["monitors"][0]["problem"].as_str().unwrap().contains("ya no está"));
}
