//! `tests/test_backup.py`, ported (QA C114, C420–C425), and what the native preview and «Deshacer»
//! add: versions, partial copies, importing twice, undoing.

use super::*;
use crate::ids;
use crate::music::playlists::Playlists;

const V: &str = "1.0.0";

struct World {
    _t: tempfile::TempDir,
    tmp: PathBuf,
    data: PathBuf,
    root: PathBuf,
    musica: PathBuf,
    mcol: String,
    fcol: String,
    a: String,
    b: String,
    pl: String,
}

fn write(p: &Path, text: &str) {
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, text).unwrap();
}

fn obj(v: Value) -> Map<String, Value> {
    v.as_object().unwrap().clone()
}

/// A small, realistic Bakin: a music folder (Bakin's) and a photo folder (the user's).
fn world() -> World {
    let t = tempfile::tempdir().unwrap();
    let tmp = t.path().to_path_buf();
    let data = tmp.join("BakinData");
    std::fs::create_dir_all(&data).unwrap();
    let root = tmp.join("Descargas");
    let musica = root.join("Música");
    write(&musica.join(index::MEDIA_MARKER), r#"{"preset": "Música"}"#);
    for n in ["a.mp3", "b.mp3", "c.mp3"] {
        write(&musica.join(n), "x");
    }
    let fotos = tmp.join("Fotos");
    write(&fotos.join("p.jpg"), "x");
    index::save_user_folders(&data, std::slice::from_ref(&fotos)).unwrap();
    let mcol = ids::media_collection_id("Música");
    let fcol = ids::folder_id(&fotos);
    let cols = index::collections(&root, &data);
    let mpath = cols.iter().find(|c| c.id == mcol).unwrap().meta_path.clone();
    let fpath = cols.iter().find(|c| c.id == fcol).unwrap().meta_path.clone();
    let mut m = Meta::load(&mpath);
    m.update("a.mp3", obj(json!({"fav": true, "tags": ["rock"]})));
    m.update("b.mp3", obj(json!({"tags": ["chill"]})));
    m.save().unwrap();
    let mut f = Meta::load(&fpath);
    f.update("p.jpg", obj(json!({"fav": true})));
    f.save().unwrap();

    let (a, b) = (format!("{mcol}|a.mp3"), format!("{mcol}|b.mp3"));
    let mut store = Store::open(&data);
    store.record_play(&a, 1000.0);
    store.record_play(&a, 1001.0);
    store.record_play(&b, 1002.0);
    let lists = Playlists::open(&data);
    let pl = lists.save(None, "Favoritas", "list", None, Some(&[a.clone(), b.clone()]), 1000.0).unwrap().id;
    lists.save(None, "Rock", "smart", Some(&json!({"rules": [{"field": "title", "op": "contains", "value": "x"}]})), None, 1000.0).unwrap();
    write(&data.join("music/skips.json"), &json!({b.clone(): {"n": 2, "last": 100.0}}).to_string());
    write(&data.join("music/loudness.json"), &json!({a.clone(): {"lufs": -14.0, "peak_db": -1.0, "size": 1, "mtime": 1}}).to_string());
    write(&data.join("music/lyrics").join(format!("{}.lrc", "0".repeat(40))), "[00:01.00]hola");

    let mut ms = mediadl::load_settings(&data);
    let mine = mediadl::new_preset(
        "Con cookies",
        &[("id", json!("mycookies")), ("cookies_mode", json!("always")), ("cookies_source", json!("file")), ("cookies_file", json!(r"C:\secreto\cookies.txt"))],
    );
    ms.get_mut("presets").unwrap().as_array_mut().unwrap().push(Value::Object(mine));
    ms.insert("cookies_imported_from".into(), json!(r"C:\secreto\cookies.txt"));
    mediadl::save_settings(&data, &ms).unwrap();

    write(&data.join("ui-settings.json"), &json!({"out_dir": root.to_string_lossy(), "musicbrainz": true, "api_token": "NO", "lan_enabled": true}).to_string());
    write(&data.join("follows.json"), &json!({"follows": [{"id": "f1", "url": "https://www.youtube.com/@canal", "kind": "media", "preset": "mycookies"}]}).to_string());
    write(&data.join("queue.json"), r#"{"items": [], "holds": {}}"#);
    // what must never travel
    for (d, f) in [("vault", "yt.bin"), ("tools", "yt-dlp.exe"), ("logs", "bakin.log"), ("thumbs", "ab/x.jpg"), ("cache", "c.json")] {
        write(&data.join(d).join(f), "SECRET");
    }
    write(&data.join("cookies.txt"), "SECRET");
    write(&data.join("cookies-health.json"), "{}");
    World { _t: t, tmp, data, root, musica, mcol, fcol, a, b, pl }
}

impl World {
    fn export(&self, name: &str) -> PathBuf {
        export_from(&self.data, &self.root, &self.tmp.join(name), V).unwrap().path
    }
    fn import(&self, zip: &Path) -> Result<Value, BackupError> {
        import_from(zip, &self.data, &self.root, V)
    }
    fn col(&self, id: &str) -> Collection {
        index::collections(&self.root, &self.data).into_iter().find(|c| c.id == id).unwrap()
    }
    fn items(&self, id: &str) -> Map<String, Value> {
        Meta::load(&self.col(id).meta_path).items
    }
    fn plays(&self) -> Map<String, Value> {
        Store::open(&self.data).plays().clone()
    }
    fn wipe(&self) {
        std::fs::remove_dir_all(&self.data).unwrap();
        std::fs::create_dir_all(&self.data).unwrap();
    }
}

fn zip_names(p: &Path) -> Vec<String> {
    let z = zip::ZipArchive::new(std::fs::File::open(p).unwrap()).unwrap();
    z.file_names().map(|n| n.unwrap().into_owned()).collect()
}

fn zip_read(p: &Path, name: &str) -> Vec<u8> {
    let mut z = zip::ZipArchive::new(std::fs::File::open(p).unwrap()).unwrap();
    let mut out = Vec::new();
    z.by_name(name).unwrap().read_to_end(&mut out).unwrap();
    out
}

fn make_zip(p: &Path, entries: &[(&str, &str)]) -> PathBuf {
    let f = std::fs::File::create(p).unwrap();
    let mut z = zip::ZipWriter::new(f);
    for (n, d) in entries {
        z.start_file(*n, zip::write::SimpleFileOptions::default()).unwrap();
        z.write_all(d.as_bytes()).unwrap();
    }
    z.finish().unwrap();
    p.to_path_buf()
}

#[test]
fn export_writes_dated_zip_with_manifest() {
    let w = world();
    let out = w.tmp.join("out");
    std::fs::create_dir_all(&out).unwrap();
    let res = export_from(&w.data, &w.root, &out, V).unwrap();
    let name = res.path.file_name().unwrap().to_string_lossy().into_owned();
    assert!(res.path.parent() == Some(out.as_path()) && name.starts_with("Bakin-respaldo-") && name.ends_with(".zip"));
    assert!(res.size == std::fs::metadata(&res.path).unwrap().len() && res.files > 5);
    let names: HashSet<String> = zip_names(&res.path).into_iter().collect();
    let man: Value = serde_json::from_slice(&zip_read(&res.path, MANIFEST)).unwrap();
    assert_eq!(man["schema"], 1);
    assert_eq!(man["bakin_version"], V);
    assert!(man["created"].as_str().is_some_and(|c| c.len() > 10) && man["id"].as_str().unwrap().len() == 32);
    let files: HashSet<String> = man["files"].as_array().unwrap().iter().map(|v| v.as_str().unwrap().to_string()).collect();
    assert_eq!(files, names.iter().filter(|n| *n != MANIFEST).cloned().collect());
    assert_eq!(man["collections"].as_object().unwrap().len(), 2);
    assert_eq!(man["collections"][&w.mcol], json!(w.col(&w.mcol).root.to_string_lossy()));
    for n in ["music/plays.json", "music/plays-log.jsonl", "music/skips.json", "music/playlists.json", "music/loudness.json", "media.json", "ui-settings.json", "follows.json", "queue.json", "library-folders.json"] {
        assert!(names.contains(n), "{n}");
    }
    assert!(names.contains(&format!("music/lyrics/{}.lrc", "0".repeat(40))));
    let metas: HashSet<String> = names.iter().filter(|n| n.starts_with("meta/")).cloned().collect();
    let declared: HashSet<String> = man["meta"].as_object().unwrap().values().map(|v| v.as_str().unwrap().to_string()).collect();
    assert_eq!(metas, declared);
    // a second one the same day doesn't overwrite the first
    assert_ne!(export_from(&w.data, &w.root, &out, V).unwrap().path, res.path);
}

/// C114 / C420: never cookies, keys, the vault, tools, logs or caches.
#[test]
fn export_never_carries_secrets_or_private_folders() {
    let w = world();
    let p = w.export("x.zip");
    assert_eq!(p, w.tmp.join("x.zip"));
    let names = zip_names(&p);
    let blob: Vec<u8> = names.iter().flat_map(|n| zip_read(&p, n)).collect();
    for bad in ["vault", "tools", "logs", "thumbs", "cache", "cookies", "backups", "player.json"] {
        assert!(!names.iter().any(|n| n.contains(bad)), "{bad}");
    }
    let text = String::from_utf8_lossy(&blob);
    assert!(!text.contains("SECRET") && !text.contains("secreto"));
    let media: Value = serde_json::from_slice(&zip_read(&p, "media.json")).unwrap();
    assert!(media["presets"].as_array().unwrap().iter().all(|p| p["cookies_file"] == ""));
    assert_eq!(media["cookies_imported_from"], "");
    let ui: Value = serde_json::from_slice(&zip_read(&p, "ui-settings.json")).unwrap();
    assert!(ui.get("api_token").is_none() && ui["musicbrainz"] == true);
    assert!(names.iter().all(|n| allowed(n)));
}

#[test]
fn round_trip() {
    let w = world();
    let plays_before: Vec<(String, i64)> = w.plays().iter().map(|(k, v)| (k.clone(), v["n"].as_i64().unwrap())).collect();
    let lists_before = std::fs::read_to_string(w.data.join("music/playlists.json")).unwrap();
    let log_before = Store::open(&w.data).play_log(f64::MIN);
    let (m_before, f_before) = (w.items(&w.mcol), w.items(&w.fcol));
    let loud_before = loudness::load(&w.data);
    let z = w.export("b.zip");
    w.wipe();
    std::fs::remove_file(w.musica.join(ids::META_FILE)).unwrap(); // Bakin's own folder keeps its meta inside
    let res = w.import(&z).unwrap();
    assert_eq!(res["folders"], 1);
    assert_eq!(res["collections_skipped"], json!([]));
    assert_eq!((res["plays"].as_i64(), res["playlists_added"].as_i64(), res["lyrics"].as_i64()), (Some(3), Some(2), Some(1)));
    let plays_after: Vec<(String, i64)> = w.plays().iter().map(|(k, v)| (k.clone(), v["n"].as_i64().unwrap())).collect();
    assert_eq!(plays_after, plays_before);
    let la: Value = serde_json::from_str(&std::fs::read_to_string(w.data.join("music/playlists.json")).unwrap()).unwrap();
    let lb: Value = serde_json::from_str(&lists_before).unwrap();
    assert_eq!(la, lb);
    let mut log_after = Store::open(&w.data).play_log(f64::MIN);
    let mut lb2 = log_before.clone();
    log_after.sort_by(|a, b| a.partial_cmp(b).unwrap());
    lb2.sort_by(|a, b| a.partial_cmp(b).unwrap());
    assert_eq!(log_after, lb2);
    assert_eq!(w.items(&w.mcol), m_before);
    assert_eq!(w.items(&w.fcol), f_before);
    assert_eq!(loudness::load(&w.data), loud_before);
    assert_eq!(Store::open(&w.data).skips()[&w.b]["n"], 2);
    let ms = mediadl::load_settings(&w.data);
    let mine = ms["presets"].as_array().unwrap().iter().find(|p| p["id"] == "mycookies").unwrap();
    assert_eq!((mine["cookies_file"].as_str(), mine["cookies_source"].as_str(), mine["cookies_mode"].as_str()), (Some(""), Some("browser"), Some("off")));
    let follows: Value = serde_json::from_str(&std::fs::read_to_string(w.data.join("follows.json")).unwrap()).unwrap();
    assert!(follows["follows"][0]["url"].as_str().unwrap().ends_with("@canal"));
    assert_eq!(std::fs::read_to_string(w.data.join("music/lyrics").join(format!("{}.lrc", "0".repeat(40)))).unwrap(), "[00:01.00]hola");
    let ui = read_obj(&w.data.join("ui-settings.json"));
    // what moves downloads, opens the home server or sends things out is turned on by hand
    for k in ["out_dir", "musicbrainz", "lan_enabled", "lyrics_online", "api_token"] {
        assert!(!ui.contains_key(k), "{k}");
    }
    assert!(!w.data.join("vault").exists() && !w.data.join("queue.json").exists());
}

#[test]
fn the_preview_names_what_acts_on_its_own() {
    let w = world();
    let z = w.export("b.zip");
    let info = inspect(&z, &w.data, V).unwrap();
    let r = &info["review"];
    assert!(!r["folders"].as_array().unwrap().is_empty());
    assert!(r["follows"].as_array().unwrap().iter().any(|f| f.as_str().unwrap().contains("@canal")));
    let presets = r["presets"].as_array().unwrap();
    assert!(!presets.is_empty() && presets.iter().all(|p| p.as_str().unwrap().contains(" → ")));
}

#[test]
fn merge_never_deletes_and_sums() {
    let w = world();
    let (a, b) = (w.a.clone(), w.b.clone());
    let z = w.export("b.zip");
    // meanwhile, here: other favourites/tags, a newer playlist, a new one, more plays
    let mut m = Meta::load(&w.col(&w.mcol).meta_path);
    m.update("a.mp3", obj(json!({"fav": false, "tags": ["pop"]})));
    m.update("c.mp3", obj(json!({"fav": true})));
    m.save().unwrap();
    Store::open(&w.data).record_play(&b, 2000.0);
    let lists = Playlists::open(&w.data);
    lists.save(Some(&w.pl), "Favoritas (aquí)", "list", None, Some(std::slice::from_ref(&b)), 3000.0).unwrap();
    let here_only = lists.save(None, "Solo aquí", "list", None, Some(std::slice::from_ref(&a)), 3000.0).unwrap();
    let res = w.import(&z).unwrap();
    let items = w.items(&w.mcol);
    assert_eq!(items["a.mp3"]["fav"], true);
    assert_eq!(items["a.mp3"]["tags"], json!(["pop", "rock"]));
    assert_eq!(items["c.mp3"]["fav"], true);
    assert_eq!(items["b.mp3"]["tags"], json!(["chill"]));
    let p = w.plays();
    assert_eq!((p[&a]["n"].as_i64(), p[&b]["n"].as_i64()), (Some(4), Some(3)));
    assert_eq!((res["plays"].as_i64(), res["favourites"].as_i64(), res["tags"].as_i64()), (Some(3), Some(1), Some(1)));
    let all = Playlists::open(&w.data).list();
    assert_eq!(all.iter().find(|x| x.id == w.pl).unwrap().name, "Favoritas (aquí)");
    assert!(all.iter().any(|x| x.id == here_only.id));
    assert_eq!((res["playlists_added"].as_i64(), res["playlists_updated"].as_i64()), (Some(0), Some(0)));
    assert_eq!(Store::open(&w.data).play_log(f64::MIN).len(), 4); // the log isn't duplicated
    assert_eq!(Store::open(&w.data).skips()[&b]["n"], 4);
}

/// C422: the same copy twice never counts its plays twice, and the preview says so first.
#[test]
fn newer_playlist_from_backup_wins_and_plays_not_counted_twice() {
    let w = world();
    let path = w.data.join("music/playlists.json");
    let mut data: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    data["playlists"][0]["updated"] = json!(data["playlists"][0]["created"].as_f64().unwrap() + 1000.0);
    data["playlists"][0]["name"] = json!("Nueva");
    std::fs::write(&path, data.to_string()).unwrap();
    let z = w.export("b.zip");
    data["playlists"][0]["name"] = json!("Vieja");
    data["playlists"][0]["updated"] = json!(0);
    std::fs::write(&path, data.to_string()).unwrap();
    assert_eq!(inspect(&z, &w.data, V).unwrap()["already_imported"], false);
    let res = w.import(&z).unwrap();
    assert_eq!(res["playlists_updated"], 1);
    assert_eq!(Playlists::open(&w.data).get(&w.pl).unwrap().name, "Nueva");
    let info = inspect(&z, &w.data, V).unwrap();
    assert_eq!(info["already_imported"], true);
    assert!(info["warnings"].as_array().unwrap().iter().any(|x| x.as_str().unwrap().contains("Ya importaste")));
    let again = w.import(&z).unwrap();
    assert_eq!(again["already_imported"], true);
    assert_eq!(again["plays"], 0);
    assert_eq!(w.plays()[&w.a]["n"], 4); // 2 + 2 once, not 2 + 2 + 2
}

#[test]
fn safety_copy_made_first() {
    let w = world();
    let z = w.export("b.zip");
    let res = w.import(&z).unwrap();
    let safety = PathBuf::from(res["safety"].as_str().unwrap());
    assert_eq!(safety.parent().unwrap(), w.data.join("backups"));
    assert!(safety.file_name().unwrap().to_string_lossy().starts_with("before-import-"));
    let plays: Value = serde_json::from_slice(&zip_read(&safety, "music/plays.json")).unwrap();
    assert_eq!(plays[&w.a]["n"], 2); // the state before
    // backups/ itself is never exported
    let again = w.export("c.zip");
    assert!(!zip_names(&again).iter().any(|n| n.contains("backups") || n.contains("before-import") || n.contains("undo")));
}

#[test]
fn inspect_counts_and_changes_nothing() {
    let w = world();
    let z = w.export("b.zip");
    let before = std::fs::read(w.data.join("music/plays.json")).unwrap();
    let info = inspect(&z, &w.data, V).unwrap();
    let c = &info["counts"];
    assert_eq!((c["playlists"].as_i64(), c["plays"].as_i64(), c["songs_played"].as_i64()), (Some(2), Some(3), Some(2)));
    assert_eq!((c["favourites"].as_i64(), c["tags"].as_i64(), c["tagged"].as_i64()), (Some(2), Some(2), Some(2)));
    assert_eq!((c["follows"].as_i64(), c["lyrics"].as_i64(), c["collections"].as_i64(), c["folders"].as_i64()), (Some(1), Some(1), Some(2), Some(1)));
    assert_eq!(c["presets"].as_u64().unwrap() as usize, mediadl::load_settings(&w.data)["presets"].as_array().unwrap().len());
    assert_eq!(info["manifest"]["schema"], 1);
    let lines: Vec<&str> = info["lines"].as_array().unwrap().iter().map(|l| l.as_str().unwrap()).collect();
    assert!(lines.contains(&"3 reproducciones de 2 temas") && lines.contains(&"1 letra"), "{lines:?}");
    assert_eq!(std::fs::read(w.data.join("music/plays.json")).unwrap(), before);
    assert!(!w.data.join("backups").exists());
    assert!(info["warnings"].as_array().unwrap().is_empty(), "{}", info["warnings"]);
}

const GOOD: &str = r#"{"schema": 1, "bakin_version": "0.18.1", "files": [], "collections": {}}"#;

#[test]
fn foreign_zip_rejected() {
    let t = tempfile::tempdir().unwrap();
    for entries in [vec![("music/plays.json", "{}")], vec![("manifest.json", r#"{"schema": 99}"#)], vec![("manifest.json", "not json")], vec![("manifest.json", r#"{"schema": 0}"#)]] {
        let z = make_zip(&t.path().join("x.zip"), &entries);
        let e = inspect(&z, t.path(), V).unwrap_err().0;
        if entries[0].1.contains("99") {
            // a newer layout says so (C421)
            assert!(e.contains("más nueva"), "{e}");
        } else {
            assert!(e.contains("no es una copia de Bakin"), "{e}");
        }
    }
}

#[test]
fn not_a_zip_rejected() {
    let t = tempfile::tempdir().unwrap();
    std::fs::write(t.path().join("x.zip"), "hola").unwrap();
    let e = import_from(&t.path().join("x.zip"), &t.path().join("data"), t.path(), V).unwrap_err().0;
    assert!(e.contains("no es una copia de Bakin"));
}

#[test]
fn a_header_that_lies_about_its_size_is_refused() {
    // QA C587: an entry whose header says 1 byte but inflates to 1 MB (a zip bomb's trick)
    let t = tempfile::tempdir().unwrap();
    let p = t.path().join("bomb.zip");
    let name = "music/lyrics/a.lrc";
    {
        let mut z = zip::ZipWriter::new(std::fs::File::create(&p).unwrap());
        z.start_file("manifest.json", zip::write::SimpleFileOptions::default()).unwrap();
        z.write_all(GOOD.as_bytes()).unwrap();
        z.start_file(name, zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated)).unwrap();
        z.write_all(&vec![0u8; 1 << 20]).unwrap();
        z.finish().unwrap();
    }
    assert!(Backup::open(&p).is_ok(), "the honest copy opens");
    let mut b = std::fs::read(&p).unwrap();
    let u16_at = |b: &[u8], i: usize| u16::from_le_bytes([b[i], b[i + 1]]) as usize;
    let mut patched = 0;
    for i in 0..b.len().saturating_sub(46) {
        // local header: size at 22, name at 30; central directory: size at 24, name at 46
        let (size_at, name_at, len_at) = match &b[i..i + 4] {
            [0x50, 0x4b, 0x03, 0x04] => (22, 30, 26),
            [0x50, 0x4b, 0x01, 0x02] => (24, 46, 28),
            _ => continue,
        };
        if b.get(i + name_at..i + name_at + u16_at(&b, i + len_at)) == Some(name.as_bytes()) {
            b[i + size_at..i + size_at + 4].copy_from_slice(&1u32.to_le_bytes());
            patched += 1;
        }
    }
    assert_eq!(patched, 2);
    std::fs::write(&p, &b).unwrap();
    let e = Backup::open(&p).err().expect("a lying header is refused").0;
    assert!(e.contains("dañada"), "{e}");
}

#[test]
fn zip_slip_and_unknown_entries_rejected() {
    for bad in ["../evil.json", "/abs.json", "C:/x.json", "music/../../x.json", "music\\..\\x.json", "vault/yt.bin", "tools/yt-dlp.exe", "logs/bakin.log", "meta/../../x.json", "music/lyrics/../x.lrc", "player.json", "cookies.txt"] {
        let t = tempfile::tempdir().unwrap();
        let data = t.path().join("data");
        let z = make_zip(&t.path().join("x.zip"), &[("manifest.json", GOOD), (bad, "{}")]);
        let e = inspect(&z, &data, V).unwrap_err().0;
        assert!(e.contains("no reconoce"), "{bad}: {e}");
        assert!(import_from(&z, &data, t.path(), V).is_err());
        // rejected before the safety copy or any change
        assert!(!data.join("backups").exists(), "{bad}");
        assert!(!t.path().join("evil.json").exists() && !t.path().join("x.json").exists());
    }
}

#[test]
fn unmatched_collection_is_skipped_not_created() {
    let w = world();
    let other = r#"{"schema": 1, "files": ["meta/dir_abc.json"], "collections": {"dir:abc": "Z:\\nope"}, "meta": {"dir:abc": "meta/dir_abc.json"}}"#;
    let z = make_zip(&w.tmp.join("o.zip"), &[("manifest.json", other), ("meta/dir_abc.json", r#"{"items": {"x.jpg": {"fav": true}}}"#)]);
    let res = w.import(&z).unwrap();
    assert_eq!(res["collections_skipped"], json!(["Z:\\nope"]));
    assert_eq!(res["favourites"], 0);
}

#[test]
fn shortcuts_and_mini_travel_but_never_overwrite() {
    let w = world();
    write(&w.data.join("hotkeys.json"), r#"{"play_pause": "Ctrl+Alt+P", "next": "Ctrl+Alt+N"}"#);
    write(&w.data.join("mini.json"), r#"{"layout": "card", "side": 240}"#);
    let z = w.export("b.zip");
    w.wipe();
    write(&w.data.join("hotkeys.json"), r#"{"next": "Ctrl+Shift+N"}"#);
    w.import(&z).unwrap();
    assert_eq!(Value::Object(read_obj(&w.data.join("hotkeys.json"))), json!({"next": "Ctrl+Shift+N", "play_pause": "Ctrl+Alt+P"}));
    assert_eq!(Value::Object(read_obj(&w.data.join("mini.json"))), json!({"layout": "card", "side": 240}));
}

/// C421: a copy from another version: older imports with a note, newer imports what's known
/// (unknown keys ride along only where nothing is set), never an error.
#[test]
fn copies_from_older_and_newer_versions() {
    let w = world();
    let old = make_zip(&w.tmp.join("old.zip"), &[("manifest.json", GOOD), ("music/plays.json", r#"{"md:Música|a.mp3": {"n": 5, "last": 1}}"#)]);
    let info = inspect(&old, &w.data, V).unwrap();
    assert!(info["warnings"][0].as_str().unwrap().contains("versión anterior"), "{}", info["warnings"]);
    let res = w.import(&old).unwrap();
    assert_eq!(res["plays"], 5);
    let newer = r#"{"schema": 1, "bakin_version": "7.0.0", "files": ["ui-settings.json"], "collections": {}}"#;
    let z = make_zip(&w.tmp.join("new.zip"), &[("manifest.json", newer), ("ui-settings.json", r#"{"future_switch": true, "lyrics_online": true}"#)]);
    let info = inspect(&z, &w.data, V).unwrap();
    assert!(info["warnings"][0].as_str().unwrap().contains("más nueva"));
    w.import(&z).unwrap();
    let ui = read_obj(&w.data.join("ui-settings.json"));
    assert_eq!(ui["future_switch"], true);
    assert!(!ui.contains_key("lyrics_online"));
}

/// C423: a copy cut short or with a damaged file: the preview names it, the rest imports.
#[test]
fn a_partial_copy_imports_the_rest() {
    let w = world();
    let man = r#"{"schema": 1, "bakin_version": "1.0.0", "id": "abc", "files": ["music/plays.json", "music/playlists.json", "follows.json"], "collections": {}}"#;
    let z = make_zip(&w.tmp.join("p.zip"), &[("manifest.json", man), ("music/plays.json", r#"{"x|y.mp3": {"n": 2, "last": 1}}"#), ("music/playlists.json", "{\"playlists\": [{\"id\": \"q\", ")]);
    let info = inspect(&z, &w.data, V).unwrap();
    assert_eq!(info["unreadable"], json!(["music/playlists.json", "follows.json"]));
    assert!(info["warnings"].as_array().unwrap().iter().any(|x| x.as_str().unwrap().contains("2 archivos")));
    let res = w.import(&z).unwrap();
    assert_eq!(res["plays"], 2);
    assert_eq!(w.plays()["x|y.mp3"]["n"], 2);
}

/// C424: «Deshacer» puts back every file the import touched, removes what it created, and the
/// next import of the same copy counts its plays again; what changed since is named first.
#[test]
fn undo_puts_everything_back() {
    let w = world();
    let z = w.export("b.zip");
    let files = ["music/plays.json", "music/plays-log.jsonl", "music/playlists.json", "ui-settings.json", "follows.json", "media.json", "library-folders.json"];
    let before: Vec<Option<Vec<u8>>> = files.iter().map(|f| std::fs::read(w.data.join(f)).ok()).collect();
    let mbefore = std::fs::read(w.musica.join(ids::META_FILE)).unwrap();
    // something to merge: a favourite there that isn't here, a new lyric
    let mut m = Meta::load(&w.col(&w.mcol).meta_path);
    m.update("a.mp3", obj(json!({"fav": false, "tags": []})));
    m.save().unwrap();
    let mbefore2 = std::fs::read(w.musica.join(ids::META_FILE)).unwrap();
    assert_ne!(mbefore, mbefore2);
    let lyric = w.data.join("music/lyrics").join(format!("{}.lrc", "0".repeat(40)));
    std::fs::remove_file(&lyric).unwrap();
    assert!(last_import(&w.data).is_none());
    let res = w.import(&z).unwrap();
    assert_eq!(res["undo"], true);
    assert!(lyric.exists() && w.plays()[&w.a]["n"] == 4);
    assert!(undo_check(&w.data).unwrap().is_empty());
    // a play after importing: undo names it before
    Store::open(&w.data).record_play(&w.b, 5000.0);
    let changed = undo_check(&w.data).unwrap();
    assert!(changed.contains(&"plays.json".to_string()), "{changed:?}");
    // put it back as it was right after the import, then undo
    let r = undo(&w.data).unwrap();
    assert!(r["restored"].as_i64().unwrap() >= 5);
    for (f, b) in files.iter().zip(&before) {
        if *f == "music/plays.json" || *f == "music/plays-log.jsonl" {
            continue; // the play after the import went too (the user was asked)
        }
        assert_eq!(&std::fs::read(w.data.join(f)).ok(), b, "{f}");
    }
    assert_eq!(std::fs::read(w.musica.join(ids::META_FILE)).unwrap(), mbefore2);
    assert!(!lyric.exists());
    assert_eq!(w.plays()[&w.a]["n"], 2);
    assert!(last_import(&w.data).is_none() && undo(&w.data).is_err());
    // imported.json went back too: importing again counts the plays
    assert_eq!(w.import(&z).unwrap()["already_imported"], false);
}

#[test]
fn the_journal_never_writes_outside_the_data_folder_or_a_meta_file() {
    let d = Path::new(r"C:\BakinData");
    assert!(restorable(&d.join("music").join("plays.json"), d));
    assert!(restorable(Path::new(r"D:\Música\.bakin-meta.json"), d));
    assert!(!restorable(Path::new(r"C:\Windows\win.ini"), d));
    assert!(!restorable(Path::new(r"D:\Música\tema.mp3"), d));
}

#[test]
fn names_allowed() {
    for ok in ["manifest.json", "media.json", "music/plays.json", "music/lyrics/abc_-1.lrc", "meta/md_M_sica.json", "meta/dir_abc.2.json"] {
        assert!(allowed(ok), "{ok}");
    }
    for bad in ["", "meta/.json", "meta/.x.json", "music/lyrics/a b.lrc", "music/lyrics/.lrc", "x/../media.json", "media.json/", "./media.json"] {
        assert!(!allowed(bad), "{bad}");
    }
}
