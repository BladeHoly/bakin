//! tests/test_library.py ported to bakin-core::index (PLAN-1.0 α3, I1/I3/I4/I5): the same
//! fixtures (`dl`, `mine`, the fake Recycle Bin), the same calls, the same answers. Then what
//! is new in Rust: the persistent cache and the incremental scan, the engine's caches read
//! once, slow (network/USB) roots, the folder watcher, the start-up budget and the owners
//! of each file (R41). Synthetic files only; the Recycle Bin is always a fake one.
#![cfg(feature = "index")]

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant, UNIX_EPOCH};

use bakin_core::index::{self, Index, Item, Options};
use serde_json::{json, Value};

// ------------------------------------------------------------------ fixtures

fn jpeg_bytes(w: u32, h: u32, rgb: [u8; 3]) -> Vec<u8> {
    let img = image::RgbImage::from_pixel(w, h, image::Rgb(rgb));
    bakin_core::thumbs::encode_jpeg(&img, 80).unwrap()
}

fn png(path: &Path, w: u32, h: u32, rgb: [u8; 3]) {
    image::RgbImage::from_pixel(w, h, image::Rgb(rgb)).save_with_format(path, image::ImageFormat::Png).unwrap();
}

fn set_mtime(path: &Path, secs: u64) {
    std::fs::File::options().write(true).open(path).unwrap().set_modified(UNIX_EPOCH + Duration::from_secs(secs)).unwrap();
}

fn write(path: &Path, bytes: &[u8]) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, bytes).unwrap();
}

struct Env {
    _tmp: tempfile::TempDir,
    root: PathBuf,
    home: PathBuf,
    bin: PathBuf,
}

impl Env {
    fn new() -> Env {
        let tmp = tempfile::tempdir().unwrap();
        // a resolved path: Python's library compares resolved paths (8.3 names in TEMP)
        let root = bakin_core::paths::resolve(tmp.path());
        let home = root.join("apphome");
        std::fs::create_dir_all(&home).unwrap();
        let bin = root.join("$Recycle.Bin");
        Env { _tmp: tmp, root, home, bin }
    }

    fn opts(&self) -> Options {
        Options { fake_bin: Some(self.bin.clone()), ..Options::default() }
    }

    /// `service.Service()`: a fresh index over the same data folder.
    fn svc(&self) -> Index {
        Index::new(self.home.clone(), self.opts())
    }

    fn set_out_dir(&self, dl: &Path) {
        write(&self.home.join("ui-settings.json"), json!({"_v": 1, "out_dir": dl.to_string_lossy()}).to_string().as_bytes());
    }

    /// test_library.dl: a folder Bakin downloaded into (marked like Wallhaven's): four images,
    /// newest first NEW_01, NEW_02, MID_01, OLD_01.
    fn dl(&self) -> PathBuf {
        let root = self.root.join("dl");
        let wh = root.join("Wallhaven");
        write(&wh.join(".bakin-media.json"), br#"{"preset": "Wallhaven"}"#);
        let base = 1_767_225_600;
        for (n, (name, (w, h))) in [("OLD_01", (1084, 1355)), ("MID_01", (1080, 1350)), ("NEW_02", (1444, 1805)), ("NEW_01", (1440, 1800))]
            .into_iter()
            .enumerate()
        {
            let f = wh.join("Populares").join(format!("{name}.jpg"));
            write(&f, &jpeg_bytes(w, h, [120, 30, 200]));
            set_mtime(&f, base + n as u64 * 1000);
        }
        write(&wh.join(".wallhaven-archive.txt"), b"x\n");
        self.set_out_dir(&root);
        root
    }

    /// test_library.mine: one of the user's own folders: an image, a video, a song, a document.
    fn mine(&self) -> PathBuf {
        let d = self.root.join("Mis cosas");
        write(&d.join("viaje").join("playa.png"), &jpeg_bytes(300, 200, [120, 30, 200]));
        write(&d.join("clip.mp4"), &[0u8; 2000]);
        write(&d.join("tema.mp3"), &[0u8; 3000]);
        write(&d.join("notas.pdf"), b"%PDF");
        write(&d.join(".hidden"), b"x");
        d
    }
}

fn items(v: &Value) -> Vec<Value> {
    v["items"].as_array().cloned().unwrap_or_default()
}

fn names(v: &Value) -> Vec<String> {
    let mut n: Vec<String> = items(v).iter().map(|i| i["name"].as_str().unwrap().to_string()).collect();
    n.sort();
    n
}

fn ids(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| s.to_string()).collect()
}

fn id_of(svc: &Index, name: &str) -> String {
    items(&svc.items(&json!({}), 0, 100)).into_iter().find(|i| i["name"] == name).unwrap()["id"].as_str().unwrap().to_string()
}

fn bin_files(bin: &Path, prefix: &str) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for sid in std::fs::read_dir(bin).into_iter().flatten().flatten() {
        for f in std::fs::read_dir(sid.path()).into_iter().flatten().flatten() {
            if f.file_name().to_string_lossy().starts_with(prefix) {
                out.push(f.path());
            }
        }
    }
    out
}

// ------------------------------------------------------- the general library

#[test]
fn items_newest_first_and_no_internal_files() {
    let env = Env::new();
    env.dl();
    let svc = env.svc();
    let res = svc.items(&json!({}), 0, 3);
    assert_eq!(res["total"], 4);
    let stems: Vec<String> =
        items(&res).iter().map(|i| i["rel"].as_str().unwrap().rsplit('/').next().unwrap().trim_end_matches(".jpg").to_string()).collect();
    assert_eq!(stems, ["NEW_01", "NEW_02", "MID_01"]);
    let first = &items(&res)[0];
    assert_eq!(first["kind"], "image");
    // the preview is a file of Bakin's preview cache (PLAN 0.17.1), loaded through asset:
    let thumb = PathBuf::from(first["thumb"].as_str().unwrap());
    assert!(thumb.is_file() && thumb.extension().unwrap() == "jpg");
    assert!(thumb.components().any(|c| c.as_os_str() == "thumbs") && first["col"] == "md:Wallhaven");
    let everything = items(&svc.items(&json!({}), 0, 100));
    assert!(!everything.iter().any(|i| { let n = i["name"].as_str().unwrap(); n.ends_with(".json") || n.ends_with(".txt") }));
}

#[test]
fn own_folder_any_file_type() {
    let env = Env::new();
    env.dl();
    let mine = env.mine();
    let svc = env.svc();
    assert_eq!(svc.add_folder(&mine.to_string_lossy(), None)["ok"], true);
    let ov = svc.overview(false);
    assert_eq!(ov["total"], 8);
    assert_eq!(ov["kinds"], json!({"image": 5, "video": 1, "audio": 1, "other": 1}));
    let mut cols: Vec<&str> = ov["collections"].as_array().unwrap().iter().map(|c| c["name"].as_str().unwrap()).collect();
    cols.sort();
    assert_eq!(cols, ["Mis cosas", "Wallhaven"]);
    let vids = svc.items(&json!({"kinds": ["video", "audio"]}), 0, 48);
    assert_eq!(names(&vids), ["clip.mp4", "tema.mp3"]);
    assert_eq!(items(&vids)[0]["thumb"], "");
    assert!(svc.roots().contains(&bakin_core::paths::resolve(&mine).to_string_lossy().into_owned()));
    // Bakin never writes into the user's folder.
    let mut inside: Vec<String> = walk_names(&mine);
    inside.sort();
    assert_eq!(inside, [".hidden", "clip.mp4", "notas.pdf", "playa.png", "tema.mp3", "viaje"]);
}

fn walk_names(d: &Path) -> Vec<String> {
    let mut out = Vec::new();
    for e in std::fs::read_dir(d).unwrap().flatten() {
        out.push(e.file_name().to_string_lossy().into_owned());
        if e.path().is_dir() {
            out.extend(walk_names(&e.path()));
        }
    }
    out
}

#[test]
fn overlapping_or_missing_folders_refused() {
    let env = Env::new();
    let dl = env.dl();
    let mine = env.mine();
    let svc = env.svc();
    let ok = |p: &Path| svc.add_folder(&p.to_string_lossy(), None)["ok"] == true;
    assert!(!ok(&dl));
    assert!(!ok(&dl.join("Wallhaven")));
    assert!(!ok(&env.root)); // contains the downloads
    assert!(!ok(&env.root.join("nope")));
    assert_eq!(svc.add_folder("relativa", None)["ok"], false);
    assert_eq!(svc.add_folder("relativa", None)["error"], "Usa una ruta completa.");
    assert!(ok(&mine));
    assert!(!ok(&mine.join("viaje"))); // inside an added one
}

#[test]
fn favorites_tags_and_filters() {
    let env = Env::new();
    let dl = env.dl();
    let mine = env.mine();
    let svc = env.svc();
    svc.add_folder(&mine.to_string_lossy(), None);
    let new1 = id_of(&svc, "NEW_01.jpg");
    let playa = id_of(&svc, "playa.png");
    let clip = id_of(&svc, "clip.mp4");
    svc.set_favorite(&[new1.clone(), playa], true);
    svc.tag(&[new1.clone(), clip.clone()], &ids(&["Cosplay ", "rosa"]), &[]);
    svc.tag(&[clip.clone()], &ids(&["cosplay"]), &[]); // same tag, any case: once
    svc.tag(&[new1.clone()], &[], &ids(&["ROSA"]));

    let favs = svc.items(&json!({"favorites": true}), 0, 48);
    assert_eq!(names(&favs), ["NEW_01.jpg", "playa.png"]);
    let tagged = svc.items(&json!({"tags": ["cosplay"]}), 0, 48);
    assert_eq!(names(&tagged), ["NEW_01.jpg", "clip.mp4"]);
    assert_eq!(items(&tagged).iter().find(|i| i["name"] == "clip.mp4").unwrap()["tags"], json!(["Cosplay", "rosa"]));
    assert_eq!(svc.items(&json!({"q": "rosa"}), 0, 48)["total"], 1);
    assert_eq!(svc.items(&json!({"collections": ["md:Wallhaven"], "favorites": true}), 0, 48)["total"], 1);
    assert_eq!(svc.overview(false)["tags"], json!([{"name": "Cosplay", "count": 2}, {"name": "rosa", "count": 1}]));
    // Survives a restart (written to disk); a Bakin folder's tags travel inside it.
    assert_eq!(env.svc().items(&json!({"favorites": true}), 0, 48)["total"], 2);
    assert!(dl.join("Wallhaven").join(".bakin-meta.json").is_file());
}

#[test]
fn ids_cannot_escape_their_collection() {
    let env = Env::new();
    let dl = env.dl();
    let svc = env.svc();
    let good = items(&svc.items(&json!({}), 0, 48))[0]["id"].as_str().unwrap().to_string();
    write(&dl.join("outside.txt"), b"x");
    for bad in ["md:Wallhaven|../outside.txt", "md:Wallhaven|C:/Windows/win.ini", "md:nope|x.jpg", "md:Wallhaven|", "dir:zzz|a.jpg", "md:Wallhaven|/etc/passwd"] {
        assert!(svc.path_of(bad).is_none(), "{bad}");
    }
    assert!(svc.path_of(&good).is_some());
    assert_eq!(svc.set_favorite(&ids(&["md:Wallhaven|../outside.txt"]), true)["changed"], 0);
}

// ---------------------------------------------------------------- deletion

#[test]
fn delete_goes_to_recycle_bin() {
    let env = Env::new();
    env.dl();
    let svc = env.svc();
    let victim = items(&svc.items(&json!({}), 0, 48)).into_iter().find(|i| i["name"] == "MID_01.jpg").unwrap();
    let res = svc.delete(&[victim["id"].as_str().unwrap().to_string()]);
    assert_eq!((res["ok"].clone(), res["deleted"].clone()), (json!(true), json!(1)));
    assert_eq!(res["message"], "1 enviado a la Papelera de Windows.");
    assert!(!Path::new(victim["path"].as_str().unwrap()).exists());
    assert_eq!(bin_files(&env.bin, "$R").len(), 1);
    assert_eq!(svc.items(&json!({}), 0, 48)["total"], 3);
    let gone = items(&svc.deleted());
    assert_eq!(gone.len(), 1);
    assert_eq!(gone[0]["name"], victim["name"]);
    assert_eq!(gone[0]["in_recycle_bin"], true);
}

#[test]
fn hundreds_of_deleted_files_list_within_a_second() {
    // QA C26 (0.7 report): «Eliminadas» with hundreds of deleted files took 5 s (the Recycle Bin
    // read once per file); it reads each drive's bin once (0.03 s measured in the engine)
    let env = Env::new();
    let root = env.root.join("dl");
    let wh = root.join("Wallhaven");
    write(&wh.join(".bakin-media.json"), br#"{"preset": "Wallhaven"}"#);
    let small = jpeg_bytes(8, 8, [10, 20, 30]);
    for n in 0..400 {
        write(&wh.join(format!("borrada-{n:03}.jpg")), &small);
    }
    env.set_out_dir(&root);
    let svc = env.svc();
    // pages of 120 at most
    let all: Vec<String> = (0..4).flat_map(|p| items(&svc.items(&json!({}), p * 120, 120))).map(|i| i["id"].as_str().unwrap().to_string()).collect();
    assert_eq!(all.len(), 400);
    assert_eq!(svc.delete(&all)["deleted"], 400);
    let t = Instant::now();
    let gone = items(&svc.deleted());
    let took = t.elapsed();
    assert_eq!(gone.len(), 400);
    assert!(gone.iter().all(|g| g["in_recycle_bin"] == true));
    assert!(took < Duration::from_secs(1), "«Eliminadas» took {took:?} for 400 files");
}

#[test]
fn a_photo_that_comes_later_gets_its_colour_on_the_next_pass() {
    // QA C46 (B3 follow-up): the colour pass ran once at start; a photo copied in or downloaded
    // later never got its colour (the engine ran it again after each rescan)
    let env = Env::new();
    let root = env.dl();
    let svc = Arc::new(env.svc());
    let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let coloured = |svc: &Index| items(&svc.items(&json!({"kinds": ["image"]}), 0, 50)).iter().filter(|i| svc.snapshot().items.iter().any(|x| x.id == i["id"].as_str().unwrap() && x.color.is_some())).count();
    let wait = |svc: &Index, n: usize| {
        let t = Instant::now();
        while coloured(svc) < n && t.elapsed() < Duration::from_secs(10) {
            std::thread::sleep(Duration::from_millis(50));
        }
        coloured(svc)
    };
    svc.start_colors(stop.clone());
    assert_eq!(wait(&svc, 4), 4);
    png(&root.join("Wallhaven").join("Populares").join("NUEVA.png"), 300, 200, [10, 200, 30]);
    svc.refresh();
    // after the rescan (the watcher, ↻) another pass measures the new one; a call while a pass
    // runs is a no-op, so the caller just asks again next time
    let t = Instant::now();
    while coloured(&svc) < 5 && t.elapsed() < Duration::from_secs(10) {
        svc.start_colors(stop.clone());
        std::thread::sleep(Duration::from_millis(50));
    }
    assert_eq!(coloured(&svc), 5);
}

#[test]
fn restore_puts_it_back_with_its_favorite() {
    let env = Env::new();
    env.dl();
    let svc = env.svc();
    let victim = items(&svc.items(&json!({}), 0, 48))[0].clone();
    let id = victim["id"].as_str().unwrap().to_string();
    svc.set_favorite(&[id.clone()], true);
    svc.delete(&[id.clone()]);
    let res = svc.restore(&[id.clone()]);
    assert_eq!((res["ok"].clone(), res["restored"].clone()), (json!(true), json!(1)));
    assert!(Path::new(victim["path"].as_str().unwrap()).is_file());
    assert!(bin_files(&env.bin, "$").is_empty());
    assert_eq!(items(&svc.deleted()), Vec::<Value>::new());
    let back: Vec<Value> = items(&svc.items(&json!({"favorites": true}), 0, 48)).iter().map(|i| i["id"].clone()).collect();
    assert_eq!(back, [json!(id)]);
}

#[test]
fn restored_by_hand_from_windows_is_noticed() {
    let env = Env::new();
    env.dl();
    let svc = env.svc();
    let victim = items(&svc.items(&json!({}), 0, 48))[0].clone();
    svc.delete(&[victim["id"].as_str().unwrap().to_string()]);
    let r = bin_files(&env.bin, "$R");
    std::fs::rename(&r[0], victim["path"].as_str().unwrap()).unwrap(); // Explorer's "Restore"
    assert_eq!(env.svc().items(&json!({}), 0, 48)["total"], 4);
    svc.invalidate();
    assert_eq!(items(&svc.deleted()), Vec::<Value>::new());
}

#[test]
fn deleted_song_keeps_its_youtube_id() {
    // pulido P3 #26: «Volver a bajar» in Eliminadas needs the id, even with the bin emptied;
    // queueing it stays in the engine until α5 (the shell then drops the entry: forget)
    let env = Env::new();
    let dl = env.dl();
    let music = dl.join("Música");
    write(&music.join(".bakin-media.json"), "{\"preset\": \"Música\"}".as_bytes());
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/core/audio/Zeta - Viejo [aaaaaaaaaaa].mp3");
    std::fs::copy(fixture, music.join("Zeta - Viejo [aaaaaaaaaaa].mp3")).unwrap();
    let svc = env.svc();
    let song = items(&svc.items(&json!({"kinds": ["audio"]}), 0, 48))[0].clone();
    assert_eq!(song["yt_id"], "aaaaaaaaaaa");
    let id = song["id"].as_str().unwrap().to_string();
    svc.delete(&[id.clone()]);
    let gone = items(&svc.deleted());
    assert_eq!(gone[0]["yt_id"], "aaaaaaaaaaa");
    assert_eq!(gone[0]["kind"], "audio");
    assert_eq!(svc.forget(&[id])["changed"], 1);
    assert_eq!(items(&svc.deleted()), Vec::<Value>::new());
}

#[test]
fn emptied_bin_restore_fails_cleanly_and_can_be_forgotten() {
    let env = Env::new();
    env.dl();
    let svc = env.svc();
    let id = items(&svc.items(&json!({}), 0, 48))[0]["id"].as_str().unwrap().to_string();
    svc.delete(&[id.clone()]);
    for f in bin_files(&env.bin, "$") {
        std::fs::remove_file(f).unwrap(); // Recycle Bin emptied
    }
    let res = svc.restore(&[id.clone()]);
    assert_eq!(res["ok"], false);
    assert!(res["failed"][0]["reason"].as_str().unwrap().contains("Papelera"));
    // QA C1023: what left the bin outside Bakin leaves «Eliminadas» by itself
    assert_eq!(items(&svc.deleted()), Vec::<Value>::new());
    assert_eq!(svc.forget(&[id])["changed"], 0);
}

#[test]
fn eliminadas_follows_the_recycle_bin_and_can_be_emptied() {
    // QA C1023–C1024: songs emptied from Windows' bin, or put back from it, leave «Eliminadas»
    // by themselves (and the overview's number with them); «Vaciar» deletes the rest for good
    let env = Env::new();
    env.dl();
    let svc = env.svc();
    let all: Vec<Value> = items(&svc.items(&json!({}), 0, 48));
    assert_eq!(all.len(), 4);
    let ids_all: Vec<String> = all.iter().map(|i| i["id"].as_str().unwrap().to_string()).collect();
    assert_eq!(svc.delete(&ids_all)["deleted"], 4);
    assert_eq!(svc.overview(false)["deleted"], 4);
    // the bin read from somewhere that isn't there (a drive unplugged): nothing is dropped
    let lost = Index::new(env.home.clone(), Options { fake_bin: Some(env.root.join("no-such-bin")), ..Options::default() });
    assert_eq!(lost.prune_deleted(), 0);
    // one emptied from the bin by hand, one restored by hand: both go, the restored one is back
    let r = bin_files(&env.bin, "$R");
    assert_eq!(r.len(), 4);
    let info = |r: &Path| r.with_file_name(r.file_name().unwrap().to_string_lossy().replacen("$R", "$I", 1));
    let gone = bakin_core::trash::read_info(&info(&r[0])).unwrap().0;
    std::fs::remove_file(&r[0]).unwrap();
    std::fs::remove_file(info(&r[0])).unwrap();
    let back = bakin_core::trash::read_info(&info(&r[1])).unwrap().0;
    std::fs::rename(&r[1], &back).unwrap();
    std::fs::remove_file(info(&r[1])).unwrap();
    assert_eq!(svc.prune_deleted(), 2);
    let left = items(&svc.deleted());
    assert_eq!(left.len(), 2);
    assert!(left.iter().all(|x| x["in_recycle_bin"] == true));
    assert!(!left.iter().any(|x| gone.ends_with(x["name"].as_str().unwrap()) || back.ends_with(x["name"].as_str().unwrap())));
    assert_eq!(svc.overview(false)["deleted"], 2);
    assert_eq!(svc.items(&json!({}), 0, 48)["total"], 1);
    // «Vaciar»: the other two deleted for good, the bin's files with them
    let res = svc.purge(&left.iter().map(|x| x["id"].as_str().unwrap().to_string()).collect::<Vec<_>>());
    assert_eq!((res["ok"].clone(), res["purged"].clone()), (json!(true), json!(2)));
    assert!(res["freed"].as_u64().unwrap() > 0);
    assert!(bin_files(&env.bin, "$").is_empty());
    assert_eq!(items(&svc.deleted()), Vec::<Value>::new());
    assert_eq!(svc.overview(false)["deleted"], 0);
}

#[test]
fn no_recycle_bin_means_no_delete() {
    let err = bakin_core::trash::send(Path::new(r"\\server\share\x.jpg"), None).unwrap_err();
    assert_eq!(err, "esta unidad no tiene Papelera de reciclaje; no se borró");
}

#[test]
fn recycle_bin_info_parser_v1_and_v2() {
    let t = tempfile::tempdir().unwrap();
    let sid = t.path().join("bin").join("S-1");
    std::fs::create_dir_all(&sid).unwrap();
    let original = r"C:\Fotos\a.jpg";
    let utf16 = |s: &str| s.encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<u8>>();
    let mut v1 = [1i64, 10, 5].iter().flat_map(|n| n.to_le_bytes()).collect::<Vec<u8>>();
    let mut name = utf16(original);
    name.resize(520, 0);
    v1.extend(name);
    std::fs::write(sid.join("$IAAA.jpg"), v1).unwrap();
    std::fs::write(sid.join("$RAAA.jpg"), b"old").unwrap();
    let mut v2 = [2i64, 10, 9].iter().flat_map(|n| n.to_le_bytes()).collect::<Vec<u8>>();
    v2.extend((original.chars().count() as i32 + 1).to_le_bytes());
    v2.extend(utf16(&format!("{original}\0")));
    std::fs::write(sid.join("$IBBB.jpg"), v2).unwrap();
    std::fs::write(sid.join("$RBBB.jpg"), b"new").unwrap();
    let found = bakin_core::trash::find(Path::new(original), &t.path().join("bin")).unwrap();
    assert_eq!(found.file_name().unwrap(), "$RBBB.jpg"); // the most recent deletion wins
}

// ------------------------------------------------------------ «Fondos» filters

#[test]
fn query_orientation_resolution_and_color() {
    let env = Env::new();
    env.dl();
    let mine = env.mine();
    let svc = env.svc();
    svc.add_folder(&mine.to_string_lossy(), None);
    png(&mine.join("ancho.png"), 2560, 1440, [0, 102, 204]); // 0066cc, landscape, 1440p
    png(&mine.join("cuadrada.png"), 900, 900, [255, 255, 255]);
    svc.invalidate(); // scan again with the two new images
    let n = |f: Value| names(&svc.items(&f, 0, 100));
    // the size is read while scanning; the dl images are 4:5, portrait
    assert_eq!(n(json!({"orient": "landscape"})), ["ancho.png", "playa.png"]);
    assert_eq!(n(json!({"orient": "square"})), ["cuadrada.png"]);
    let portrait = n(json!({"orient": "portrait"}));
    assert!(portrait.contains(&"NEW_01.jpg".to_string()) && !portrait.contains(&"clip.mp4".to_string()));
    assert_eq!(n(json!({"min_px": 1440})), ["NEW_01.jpg", "NEW_02.jpg", "ancho.png"]);
    // the colour is worked out in the background (here: right away)
    svc.measure_colors(&|| false);
    assert_eq!(n(json!({"color": "0066cc"})), ["ancho.png"]);
    assert_eq!(n(json!({"color": "#FFFFFF", "orient": "square"})), ["cuadrada.png"]);
    // an item's size is shown on its tile
    let it = items(&svc.items(&json!({"orient": "landscape"}), 0, 10)).into_iter().find(|i| i["name"] == "ancho.png").unwrap();
    assert_eq!((it["width"].clone(), it["height"].clone()), (json!(2560), json!(1440)));
    assert_eq!(bakin_core::imageinfo::orientation(1000, 1030), "square");
}

#[test]
fn wallhaven_colours_are_remembered() {
    // imageinfo.remember (Python, the Wallhaven download) writes imageinfo.json: the index uses it
    let env = Env::new();
    let dl = env.dl();
    let f = dl.join("Wallhaven").join("w.jpg");
    write(&f, &jpeg_bytes(40, 30, [10, 10, 10]));
    let st = std::fs::metadata(&f).unwrap();
    let key = format!("{}|{}|{}", bakin_core::ids::path_str(&f), st.len(), bakin_core::ids::mtime_secs(&st));
    write(&env.home.join("imageinfo.json"), json!({"schema": 1, "items": {key: {"w": 3840, "h": 2160, "c": "663399"}}}).to_string().as_bytes());
    let svc = env.svc();
    let it = items(&svc.items(&json!({"color": "663399"}), 0, 10));
    assert_eq!(it.len(), 1);
    assert_eq!((it[0]["width"].clone(), it[0]["height"].clone()), (json!(3840), json!(2160)));
    assert_eq!(bakin_core::imageinfo::nearest([0x12, 0x34, 0x56]).len(), 6);
    assert!(bakin_core::imageinfo::PALETTE.contains(&bakin_core::imageinfo::nearest([0x12, 0x34, 0x56])));
}

#[test]
fn a_downloading_songs_cover_is_not_a_photo() {
    // 0.13 review: while yt-dlp downloads a song, its cover sits next to it as an image
    let env = Env::new();
    let root = env.root.join("dl");
    let music = root.join("Música");
    write(&music.join(".bakin-media.json"), "{\"preset\": \"Música\"}".as_bytes());
    write(&music.join("Tema.webp"), &jpeg_bytes(40, 40, [1, 2, 3])); // the cover, while it downloads
    write(&music.join("Tema.f251.webm.part"), &[0u8; 100]);
    write(&music.join("Otro.jpg"), &jpeg_bytes(40, 40, [1, 2, 3])); // a finished song's cover
    write(&music.join("Otro.opus"), &[0u8; 100]);
    write(&music.join("Tema renombrado [dQw4w9WgXcQ].webp"), &jpeg_bytes(40, 40, [1, 2, 3]));
    let walls = root.join("Wallhaven");
    write(&walls.join(".bakin-media.json"), br#"{"preset": "Wallhaven"}"#);
    write(&walls.join("wallhaven-abc123.jpg"), &jpeg_bytes(40, 40, [1, 2, 3]));
    env.set_out_dir(&root);
    assert_eq!(names(&env.svc().items(&json!({"kinds": ["image"]}), 0, 50)), ["wallhaven-abc123.jpg"]);
    // a folder of the user's that is mostly pictures shows them all, a song's cover too (C970
    // replaced C920's «named like a song»: a folder is Música's or Imágenes', not each file)
    let mine = env.root.join("Mis cosas");
    write(&mine.join("tapa.jpg"), &jpeg_bytes(40, 40, [1, 2, 3]));
    write(&mine.join("tapa.mp3"), &[0u8; 100]);
    write(&mine.join("playa.jpg"), &jpeg_bytes(40, 40, [1, 2, 3]));
    let svc = env.svc();
    svc.add_folder(&mine.to_string_lossy(), None);
    let got = names(&svc.items(&json!({"kinds": ["image"]}), 0, 50));
    assert!(got.contains(&"playa.jpg".to_string()) && got.contains(&"tapa.jpg".to_string()), "{got:?}");
}

/// Imágenes' «Todo» (what the window asks for) and its count.
fn photos_all(svc: &Index) -> (Vec<String>, u64) {
    let page = svc.items(&json!({"kinds": ["image", "video", "other"]}), 0, 120);
    let ov = svc.overview(false);
    assert_eq!(page["total"], ov["photos"], "Imágenes' «Todo» count is its list");
    (names(&page), ov["photos"].as_u64().unwrap())
}

fn col<'a>(ov: &'a Value, path: &Path) -> &'a Value {
    let want = path.to_string_lossy().to_lowercase();
    ov["collections"].as_array().unwrap().iter().find(|c| c["path"].as_str().unwrap().to_lowercase() == want).unwrap_or_else(|| panic!("no collection {want}: {ov}"))
}

#[test]
fn imagenes_never_scans_the_music_folders() {
    // QA C970 (the user, α·6: «hay fotos de mi carpeta de Música… raro que no se guarden en otro
    // lugar»: a 3000×3000 picture in R:\Cosas\Music\<album>\Cover). The music preset saves outside
    // the download folder, so that folder joins the library; its Cover subfolder isn't Imágenes'
    let env = Env::new();
    let dl = env.root.join("dl");
    let walls = dl.join("Wallhaven");
    write(&walls.join(".bakin-media.json"), br#"{"preset": "Wallhaven"}"#);
    write(&walls.join("wallhaven-abc123.jpg"), &jpeg_bytes(40, 40, [1, 2, 3]));
    env.set_out_dir(&dl);
    let music = env.root.join("Cosas").join("Music");
    write(&music.join("Album").join("01 Tema.mp3"), &[0u8; 100]);
    write(&music.join("Album").join("Cover").join("Front 3000.jpg"), &jpeg_bytes(3000, 3000, [200, 10, 10]));
    write(&music.join("Album").join("clip.mp4"), &[0u8; 100]);
    write(&env.home.join("media.json"), json!({"presets": [{"name": "Música", "folder": music.to_string_lossy(), "mode": "audio"},
                                                            {"name": "Video", "folder": "Videos", "mode": "video"}]}).to_string().as_bytes());
    // an image folder the user added from Imágenes
    let pics = env.root.join("Fotos");
    write(&pics.join("playa.jpg"), &jpeg_bytes(40, 40, [1, 2, 3]));
    write(&pics.join("viaje").join("cerro.png"), &jpeg_bytes(40, 40, [1, 2, 3]));
    let svc = env.svc();
    assert_eq!(svc.add_folder(&pics.to_string_lossy(), Some("photos"))["ok"], true);
    let ov = svc.overview(false);
    let (got, n) = photos_all(&svc);
    assert_eq!((got.clone(), n), (vec!["cerro.png".to_string(), "playa.jpg".into(), "wallhaven-abc123.jpg".into()], 3), "{got:?}");
    assert!(!got.iter().any(|g| g.starts_with("Front") || g == "clip.mp4"), "{got:?}");
    let m = col(&ov, &bakin_core::paths::resolve(&music));
    assert_eq!((m["music"].clone(), m["photos"].clone(), m["count"].clone()), (json!(true), json!(false), json!(1)), "{m}");
    let p = col(&ov, &bakin_core::paths::resolve(&pics));
    assert_eq!((p["music"].clone(), p["photos"].clone()), (json!(false), json!(true)));
    // Música still has the song
    assert_eq!(names(&svc.items(&json!({"kinds": ["audio"]}), 0, 10)), ["01 Tema.mp3"]);

    // the user adds the music folder to Imágenes too, on purpose: then it shows there whole
    let again = svc.add_folder(&music.to_string_lossy(), Some("photos"));
    assert_eq!((again["ok"].clone(), again["already"].clone()), (json!(true), json!(true)), "{again}");
    let (got, n) = photos_all(&svc);
    assert!(got.contains(&"Front 3000.jpg".to_string()) && got.contains(&"clip.mp4".to_string()) && n == 5, "{got:?}");
    let ov = svc.overview(false);
    let m = col(&ov, &bakin_core::paths::resolve(&music));
    assert_eq!((m["music"].clone(), m["photos"].clone()), (json!(true), json!(true)), "in both spaces: {m}");
    // a fresh index (the cache, the next start) agrees
    let fresh = env.svc();
    assert!(fresh.open_cached());
    assert_eq!(photos_all(&fresh).1, 5);

    // removed from the library, it forgets where it was added
    let id = m["id"].as_str().unwrap().to_string();
    svc.remove_folder(&id);
    let folders: Value = serde_json::from_slice(&std::fs::read(env.home.join("library-folders.json")).unwrap()).unwrap();
    let key = bakin_core::ids::path_str(&bakin_core::paths::resolve(&music)).to_lowercase();
    assert!(!folders["photo_folders"].as_array().unwrap().iter().any(|p| p.as_str() == Some(key.as_str())), "{folders}");
    assert!(folders["photo_folders"].as_array().unwrap().len() == 1, "Fotos stays: {folders}");
}

#[test]
fn a_folder_added_from_musica_keeps_only_its_songs_and_a_music_subfolder_too() {
    let env = Env::new();
    let dl = env.root.join("dl");
    std::fs::create_dir_all(&dl).unwrap();
    env.set_out_dir(&dl);
    // added from Música: its pictures aren't Imágenes', however many
    let disco = env.root.join("Discos");
    write(&disco.join("a.mp3"), &[0u8; 100]);
    for i in 0..4 {
        write(&disco.join(format!("scan-{i}.jpg")), &jpeg_bytes(40, 40, [1, 2, 3]));
    }
    // a folder of the user's that holds the music preset's folder: only that subfolder is Música's
    let cosas = env.root.join("Cosas");
    let music = cosas.join("Music");
    write(&music.join("b.mp3"), &[0u8; 100]);
    write(&music.join("Cover").join("big.jpg"), &jpeg_bytes(40, 40, [1, 2, 3]));
    write(&cosas.join("Fotos").join("yo.jpg"), &jpeg_bytes(40, 40, [1, 2, 3]));
    write(&env.home.join("media.json"), json!({"presets": [{"folder": music.to_string_lossy(), "mode": "audio"}]}).to_string().as_bytes());
    let svc = env.svc();
    assert_eq!(svc.add_folder(&disco.to_string_lossy(), Some("music"))["ok"], true);
    assert_eq!(svc.add_folder(&cosas.to_string_lossy(), None)["ok"], true);
    let (got, n) = photos_all(&svc);
    assert_eq!((got, n), (vec!["yo.jpg".to_string()], 1));
    let mut songs = names(&svc.items(&json!({"kinds": ["audio"]}), 0, 10));
    songs.sort();
    assert_eq!(songs, ["a.mp3", "b.mp3"]);
    // a folder added before Bakin remembered where: what it holds decides (mostly songs: Música)
    let old = env.root.join("Viejo");
    write(&old.join("1.mp3"), &[0u8; 100]);
    write(&old.join("2.mp3"), &[0u8; 100]);
    write(&old.join("folder.jpg"), &jpeg_bytes(40, 40, [1, 2, 3]));
    svc.add_folder(&old.to_string_lossy(), None);
    assert_eq!(photos_all(&svc).1, 1);
}

#[test]
fn music_sorts_both_ways_with_empty_values_last() {
    // a friend (2026-11-07): sort by date added, and every column both ways, like Spotify
    let it = |n: &str, title: &str, artist: &str, dur: Option<f64>, date: i64| Item {
        id: n.into(),
        rel: n.into(),
        name: format!("{n}.opus"),
        kind: "audio",
        size: 1,
        mtime: date,
        audio: Some(index::Audio { title: title.into(), artist: artist.into(), duration: dur, ..Default::default() }),
        ..Default::default()
    };
    let all = vec![it("a", "Brisa", "Zeta", Some(200.0), 30), it("b", "Alba", "", Some(90.0), 10), it("c", "", "Mora", None, 20)];
    let order = |sort: &str| index::query(&all, &json!({"sort": sort})).iter().map(|&i| all[i].id.clone()).collect::<Vec<_>>();
    assert_eq!(order("new"), ["a", "c", "b"]);
    assert_eq!(order("old"), ["b", "c", "a"]);
    assert_eq!(order("title"), ["b", "a", "c"]);
    assert_eq!(order("title_desc"), ["a", "b", "c"]); // no title: last, both ways
    assert_eq!(order("artist"), ["c", "a", "b"]);
    assert_eq!(order("artist_desc"), ["a", "c", "b"]);
    assert_eq!(order("duration_asc"), ["b", "a", "c"]);
    assert_eq!(order("duration"), ["a", "b", "c"]); // no length: last
}

// ------------------------------------------------- new in Rust: cache and scan

#[test]
fn pages_of_60_and_the_page_shape() {
    let env = Env::new();
    let dl = env.dl();
    let many = dl.join("Wallhaven").join("Muchas");
    for i in 0..150 {
        let f = many.join(format!("m-{i:03}.png"));
        write(&f, &[0u8; 10]);
        set_mtime(&f, 1_700_000_000 + i);
    }
    let svc = env.svc();
    let all = svc.items(&json!({}), 0, 120)["total"].as_u64().unwrap();
    assert_eq!(all, 154);
    let p0 = svc.items(&json!({}), 0, index::LIB_PAGE as i64);
    let p1 = svc.items(&json!({}), 60, 60);
    let p2 = svc.items(&json!({}), 120, 60);
    assert_eq!((items(&p0).len(), items(&p1).len(), items(&p2).len()), (60, 60, 34));
    assert_eq!(p1["offset"], 60);
    // a page never has more than 120 and never less than 1; offset under 0 is 0
    assert_eq!(items(&svc.items(&json!({}), 0, 500)).len(), 120);
    assert_eq!(items(&svc.items(&json!({}), -5, 0)).len(), 1);
    // the keys and their order are Python's (an image: no audio fields; thumb last)
    let first = &items(&p0)[0];
    let keys: Vec<&str> = first.as_object().unwrap().keys().map(String::as_str).collect();
    assert_eq!(keys, ["id", "col", "rel", "name", "path", "kind", "ext", "size", "mtime", "date", "fav", "tags", "width", "height", "thumb"]);
}

#[test]
fn the_cache_makes_the_next_start_read_nothing_again() {
    let env = Env::new();
    let dl = env.dl();
    let music = dl.join("Música");
    write(&music.join(".bakin-media.json"), "{\"preset\": \"Música\"}".as_bytes());
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/core/audio");
    for f in ["Perfecto.flac", "notas.mp3", "Onda.wav"] {
        std::fs::copy(fixtures.join(f), music.join(f)).unwrap();
    }
    let svc = env.svc();
    let first = svc.items(&json!({}), 0, 100);
    assert_eq!(svc.stats().facts_read, 7); // 4 images + 3 songs
    svc.save_cache();
    // a second start: everything from the cache, nothing read
    let again = env.svc();
    assert!(again.open_cached());
    assert_eq!(again.stats().facts_read, 0);
    let strip = |v: &Value| items(v).into_iter().map(|mut i| { i.as_object_mut().unwrap().remove("thumb"); i }).collect::<Vec<_>>();
    assert_eq!(strip(&again.items(&json!({}), 0, 100)), strip(&first));
    assert_eq!(again.stats().facts_read, 0);
    // one file changes (size or mtime): only that one is read again
    let f = dl.join("Wallhaven").join("Populares").join("OLD_01.jpg");
    write(&f, &jpeg_bytes(500, 400, [9, 9, 9]));
    again.invalidate();
    let landscape = names(&again.items(&json!({"orient": "landscape"}), 0, 100));
    assert_eq!(landscape, ["OLD_01.jpg"]);
    assert_eq!(again.stats().facts_read, 1);
}

#[test]
fn the_engines_caches_are_read_once_and_never_written() {
    // audio-tags.json and imageinfo.json belong to the engine (RYP §7): the index reads them
    // instead of reading the files again, and never writes them (R41)
    let env = Env::new();
    let dl = env.dl();
    let music = dl.join("Música");
    write(&music.join(".bakin-media.json"), "{\"preset\": \"Música\"}".as_bytes());
    let song = music.join("tema.mp3");
    std::fs::copy(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/core/audio/notas.mp3"), &song).unwrap();
    let st = std::fs::metadata(&song).unwrap();
    let key = format!("{}|{}|{}", bakin_core::ids::path_str(&song), st.len(), bakin_core::ids::mtime_secs(&st));
    let tags = json!({"title": "Desde Python", "artist": "Motor", "album": "", "duration": 1.5, "bitrate": 128,
                      "codec": "mp3", "lossless": false, "yt_id": null});
    write(&env.home.join("library").join("audio-tags.json"), json!({"v": 1, "items": {key: tags}}).to_string().as_bytes());
    let before = std::fs::read(env.home.join("library").join("audio-tags.json")).unwrap();
    let svc = env.svc();
    let it = items(&svc.items(&json!({"kinds": ["audio"]}), 0, 10));
    assert_eq!((it[0]["title"].clone(), it[0]["artist"].clone(), it[0]["low_quality"].clone()), (json!("Desde Python"), json!("Motor"), json!(true)));
    assert_eq!(svc.stats().facts_read, 4); // the 4 images; the song came from the engine's cache
    svc.measure_colors(&|| false);
    svc.save_cache();
    assert_eq!(std::fs::read(env.home.join("library").join("audio-tags.json")).unwrap(), before);
    assert!(!env.home.join("imageinfo.json").exists());
    assert!(index::cache_file(&env.home).is_file());
}

#[test]
fn a_slow_root_is_not_waited_for() {
    // a network share or a USB disk that doesn't answer: its folder shows as not available
    // and the rest of the library doesn't wait (OPT E7)
    let env = Env::new();
    env.dl();
    let slow = env.root.join("Lenta");
    write(&slow.join("a.jpg"), &jpeg_bytes(10, 10, [1, 1, 1]));
    let slow_c = slow.clone();
    let opts = Options {
        slow_timeout: Duration::from_millis(300),
        hooks: index::Hooks {
            slow_root: Some(Arc::new(move |p: &Path| (p == slow_c).then_some(Duration::from_secs(3)))),
        },
        ..env.opts()
    };
    let svc = Index::new(env.home.clone(), opts);
    svc.add_folder(&slow.to_string_lossy(), None);
    let t0 = Instant::now();
    let ov = svc.overview(true);
    assert!(t0.elapsed() < Duration::from_secs(2), "{:?}", t0.elapsed());
    let col = ov["collections"].as_array().unwrap().iter().find(|c| c["name"] == "Lenta").unwrap().clone();
    assert_eq!((col["exists"].clone(), col["unavailable"].clone(), col["count"].clone()), (json!(false), json!(true), json!(0)));
    assert_eq!(svc.items(&json!({}), 0, 48)["total"], 4);
}

#[test]
fn the_watcher_waits_for_quiet_and_ignores_partial_downloads() {
    let env = Env::new();
    let dl = env.dl();
    let svc = Arc::new(env.svc());
    svc.items(&json!({}), 0, 1);
    let calls = Arc::new(AtomicUsize::new(0));
    let c = calls.clone();
    let _w = index::watch::start(svc.clone(), Duration::from_millis(400), move || {
        c.fetch_add(1, Ordering::SeqCst);
    });
    std::thread::sleep(Duration::from_millis(300));
    let pop = dl.join("Wallhaven").join("Populares");
    // a download in progress: nothing to show yet (in a music folder: next to the pictures of
    // Populares it would make them covers, as in Python)
    let music = dl.join("Música");
    std::fs::create_dir_all(&music).unwrap();
    std::thread::sleep(Duration::from_millis(600));
    write(&music.join("Tema.webm.part"), &[0u8; 10]);
    write(&music.join("Tema.f251.webm"), &[0u8; 10]);
    std::thread::sleep(Duration::from_millis(1200));
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    // three files in a row: one refresh after the quiet
    for i in 0..3 {
        write(&pop.join(format!("nuevo-{i}.jpg")), &jpeg_bytes(8, 8, [5, 5, 5]));
        std::thread::sleep(Duration::from_millis(100));
    }
    let t0 = Instant::now();
    while calls.load(Ordering::SeqCst) == 0 && t0.elapsed() < Duration::from_secs(5) {
        std::thread::sleep(Duration::from_millis(50));
    }
    std::thread::sleep(Duration::from_millis(600));
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert_eq!(svc.items(&json!({}), 0, 48)["total"], 7);
    assert!(index::watch::ignored(Path::new(r"C:\x\a.mp3.part")) && index::watch::ignored(Path::new("y.ytdl")));
    assert!(!index::watch::ignored(Path::new("z.opus")));
}

#[test]
fn start_with_3500_files_under_a_second() {
    // the α3 gate: with the cache, 3500 files are listed in well under a second
    let env = Env::new();
    let dl = env.dl();
    let many = dl.join("Wallhaven").join("Muchas");
    std::fs::create_dir_all(&many).unwrap();
    let tiny = {
        let mut out = std::io::Cursor::new(Vec::new());
        image::RgbImage::from_pixel(2, 2, image::Rgb([90, 60, 140])).write_to(&mut out, image::ImageFormat::Png).unwrap();
        out.into_inner()
    };
    for i in 0..3500 {
        std::fs::write(many.join(format!("m-{i:04}.png")), &tiny).unwrap();
    }
    let svc = env.svc();
    assert_eq!(svc.items(&json!({}), 0, 1)["total"], 3504);
    svc.save_cache();
    let t0 = Instant::now();
    let again = env.svc();
    again.open_cached();
    let cached = t0.elapsed().as_millis();
    let list = again.query(&json!({}));
    let scanned = t0.elapsed().as_millis();
    let page = again.items(&json!({}), 0, 60);
    let ms = t0.elapsed().as_millis();
    assert_eq!((page["total"].clone(), list.len()), (json!(3504), 3504));
    assert_eq!(again.stats().facts_read, 0);
    eprintln!("start with 3504 files: cache {cached} ms, + incremental scan {scanned} ms, + first page with 60 new thumbnails {ms} ms");
    assert!(ms < 1000, "{ms} ms");
}
