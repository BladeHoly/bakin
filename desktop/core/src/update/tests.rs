//! The updater's core (QA C360–C365): the feed, the signature like Tauri's plugin, downloads cut
//! or tampered, the swap and its way back, Bakin moved from outside, and that a test copy never
//! reaches past 127.0.0.1. Fixtures: `tests/fixtures/core/update` (tools/updatetest; public parts
//! only), served by a little std server on a loopback port.

use super::*;
use std::io::Write as _;
use std::net::TcpListener;

fn fx(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/core/update").join(name)
}
fn fxs(name: &str) -> String {
    std::fs::read_to_string(fx(name)).unwrap().trim().to_string()
}

/// Serves `files` (path → bytes) on 127.0.0.1; `cut-…` sends half and hangs up. Counts requests.
fn serve(files: Vec<(String, Vec<u8>)>) -> (String, std::sync::Arc<std::sync::Mutex<Vec<String>>>) {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://127.0.0.1:{}", l.local_addr().unwrap().port());
    let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let log = seen.clone();
    std::thread::spawn(move || {
        for s in l.incoming().flatten() {
            let mut r = std::io::BufReader::new(&s);
            let mut line = String::new();
            let _ = std::io::BufRead::read_line(&mut r, &mut line);
            loop {
                let mut h = String::new();
                if std::io::BufRead::read_line(&mut r, &mut h).unwrap_or(0) == 0 || h.trim().is_empty() {
                    break;
                }
            }
            let path = line.split_whitespace().nth(1).unwrap_or("/").trim_start_matches('/').to_string();
            log.lock().unwrap().push(path.clone());
            let mut w = &s;
            match files.iter().find(|(n, _)| *n == path) {
                Some((n, b)) => {
                    let _ = write!(w, "HTTP/1.0 200 OK\r\nContent-Length: {}\r\n\r\n", b.len());
                    let body = if n.starts_with("cut-") { &b[..b.len() / 2] } else { &b[..] };
                    let _ = w.write_all(body);
                }
                None => {
                    let _ = write!(w, "HTTP/1.0 404 Not Found\r\nContent-Length: 0\r\n\r\n");
                }
            }
        }
    });
    (base, seen)
}

fn feed_json(version: &str, zip: Option<(&str, &str)>) -> String {
    let mut platforms = serde_json::Map::new();
    platforms.insert(TARGET_INSTALLER.into(), json!({ "url": "http://127.0.0.1:9/setup.exe", "signature": "x" }));
    if let Some((url, sig)) = zip {
        platforms.insert(TARGET_ZIP.into(), json!({ "url": url, "signature": sig }));
    }
    json!({ "version": version, "notes": "## n", "pub_date": "2026-11-11T12:00:00Z", "platforms": platforms }).to_string()
}

fn src(feed: String) -> Source {
    source_for(true, Some(feed), Some(fxs("pub.b64"))).unwrap()
}

#[test]
fn the_feed_is_tauris_static_json() {
    let r = parse_feed(&feed_json("v1.2.0", Some(("http://127.0.0.1:1/b.zip", "sig")))).unwrap();
    assert_eq!((r.version.as_str(), r.swappable, r.url.as_str()), ("v1.2.0", true, "http://127.0.0.1:1/b.zip"));
    let r = parse_feed(&feed_json("1.2.0", None)).unwrap();
    assert!(!r.swappable, "only the installer: say so, don't install");
    assert!(parse_feed(r#"{"version":"1.0.0","platforms":{"windows-x86_64":{"url":"x"}}}"#).is_err(), "incomplete like the plugin says");
    assert!(parse_feed(r#"{"version":"uno","platforms":{}}"#).is_err());
    assert!(is_newer("1.0.0", "1.0.1") && is_newer("0.24.1", "v1.0.0"));
    assert!(!is_newer("1.0.1", "1.0.0"), "never a downgrade");
    assert!(!is_newer("1.0.0", "1.0.0"));
}

#[test]
fn the_signature_is_checked_like_the_plugin() {
    let pkg = std::fs::read(fx("bakin-9.9.9.zip")).unwrap();
    let key = fxs("pub.b64");
    assert_eq!(verify(&pkg, &fxs("good.sig.b64"), &key, "9.9.9"), Ok(()));
    assert_eq!(verify(&pkg, &fxs("good.sig.b64"), &key, "v9.9.9"), Ok(()), "v or not, same version");
    assert_eq!(verify(&pkg, &fxs("legacy.sig.b64"), &key, "9.9.9"), Ok(()), "legacy and without a signed version: allowed, like Tauri");
    // QA C586: without `version:` (what `tauri signer sign` writes) the signed file name must
    // carry the announced version: an old signed package can't come back as a new number
    assert!(verify(&pkg, &fxs("legacy.sig.b64"), &key, "9.9.10").is_err(), "a relabelled package");
    assert!(verify(&pkg, &fxs("legacy.sig.b64"), &key, "10.0.0").is_err());
    assert!(names_version("Bakin_1.0.1_x64-native.zip", "1.0.1") && names_version("bakin-9.9.9.zip", "v9.9.9"));
    assert!(!names_version("Bakin_1.0.10_x64-native.zip", "1.0.1") && !names_version("Bakin_11.0.1_x64-native.zip", "1.0.1"));
    assert!(!names_version("Bakin_1.0.1.2_x64.zip", "1.0.1") && !names_version("Bakin_x64.zip", "1.0.1") && !names_version("x", ""));
    assert!(verify(&pkg, &fxs("wrong-version.sig.b64"), &key, "9.9.9").unwrap_err().contains("1.2.3"), "a feed can't relabel an old package");
    assert!(verify(&pkg, &fxs("other-key.sig.b64"), &key, "9.9.9").is_err());
    let mut tampered = pkg.clone();
    *tampered.last_mut().unwrap() ^= 1;
    assert!(verify(&tampered, &fxs("good.sig.b64"), &key, "9.9.9").is_err());
    assert!(verify(&pkg, &fxs("good.sig.b64"), PUBKEY, "9.9.9").is_err(), "the release key didn't sign the test package");
    assert!(minisign_verify::PublicKey::decode(&b64_text(PUBKEY).unwrap()).is_ok(), "Bakin's real public key reads");
}

#[test]
fn a_test_copy_only_reaches_a_loopback_feed() {
    assert!(source_for(true, None, None).is_none(), "a copy without BAKIN_UPDATE_URL: no updates at all");
    assert!(source_for(true, Some(FEED_URL.into()), None).is_none(), "never the real feed from a copy");
    assert!(source_for(true, Some("http://192.168.1.5:80/latest.json".into()), None).is_none());
    assert!(source_for(true, Some("http://127.0.0.1.evil.com/latest.json".into()), None).is_none());
    assert!(source_for(true, Some("http://user@127.0.0.1:80/x".into()), None).is_none());
    let s = source_for(true, Some("http://127.0.0.1:5/latest.json".into()), None).unwrap();
    assert_eq!(s.pubkey, PUBKEY, "the release key unless the copy names a test one");
    assert_eq!(source_for(false, None, None).unwrap().feed, FEED_URL);
    // Loopback refuses anything else, even if asked directly
    assert!(Loopback.get_bytes("https://github.com/BladeHoly/bakin/releases/latest/download/latest.json", 10).is_err());
    assert!(Loopback.get_bytes("http://example.com/", 10).is_err());
}

#[test]
fn check_download_and_a_bad_package_leaves_nothing() {
    let pkg = std::fs::read(fx("bakin-9.9.9.zip")).unwrap();
    let mut tampered = pkg.clone();
    tampered[40] ^= 0xff;
    let (base, seen) = serve(vec![("bakin-9.9.9.zip".into(), pkg.clone()), ("cut-bakin-9.9.9.zip".into(), pkg.clone()), ("evil-bakin.zip".into(), tampered)]);
    let t = tempfile::tempdir().unwrap();
    let mk = |url: &str| {
        let f = feed_json("9.9.9", Some((&format!("{base}/{url}"), &fxs("good.sig.b64"))));
        std::fs::write(t.path().join(format!("feed-{url}.json")), &f).unwrap();
        f
    };
    // the feed itself served from the same server
    let feeds: Vec<(String, Vec<u8>)> = ["bakin-9.9.9.zip", "cut-bakin-9.9.9.zip", "evil-bakin.zip"].iter().map(|u| (format!("latest-{u}.json"), mk(u).into_bytes())).collect();
    let (fbase, _) = serve(feeds);
    let data = t.path().join("data");

    // up to date
    let s = src(format!("{fbase}/latest-bakin-9.9.9.zip.json"));
    assert_eq!(check(&s, "9.9.9").unwrap(), Found::UpToDate);
    assert_eq!(check(&s, "10.0.0").unwrap(), Found::UpToDate);

    // cut midway: nothing left, a message that says Bakin stays as it was
    let s = src(format!("{fbase}/latest-cut-bakin-9.9.9.zip.json"));
    let Found::New(r) = check(&s, "1.0.0").unwrap() else { panic!() };
    let e = download(&s, &r, &data, &mut |_, _| {}).unwrap_err();
    assert!(e.contains("se cortó") && e.contains("sigue igual"), "{e}");
    assert!(std::fs::read_dir(dir(&data)).unwrap().next().is_none(), "no .part left behind");

    // tampered: refused and deleted
    let s = src(format!("{fbase}/latest-evil-bakin.zip.json"));
    let Found::New(r) = check(&s, "1.0.0").unwrap() else { panic!() };
    let e = download(&s, &r, &data, &mut |_, _| {}).unwrap_err();
    assert!(e.contains("no es de Bakin"), "{e}");
    assert!(std::fs::read_dir(dir(&data)).unwrap().next().is_none());
    assert_eq!(Saved::load(&data).ready, None);

    // good: kept with its signature, ready
    let s = src(format!("{fbase}/latest-bakin-9.9.9.zip.json"));
    let Found::New(r) = check(&s, "1.0.0").unwrap() else { panic!() };
    let mut last = 0;
    let p = download(&s, &r, &data, &mut |n, _| last = n).unwrap();
    assert_eq!(last, pkg.len() as u64);
    assert_eq!(std::fs::read(&p).unwrap(), pkg);
    assert_eq!(Saved::load(&data).ready.unwrap().0, "9.9.9");
    assert!(seen.lock().unwrap().iter().all(|p| !p.contains("github")));
}

/// A fake Bakin folder: the exe and a file the package doesn't bring.
fn install(t: &Path) -> PathBuf {
    let app = t.join("Bakin");
    std::fs::create_dir_all(app.join("resources")).unwrap();
    std::fs::write(app.join("bakin.exe"), b"old bakin 1.0.0\n").unwrap();
    std::fs::write(app.join("resources").join("notes.txt"), b"viejo\n").unwrap();
    std::fs::write(app.join("unins000.exe"), b"uninstaller\n").unwrap();
    app.join("bakin.exe")
}

fn ready(data: &Path, zip: &str, sig: &str) {
    std::fs::create_dir_all(dir(data)).unwrap();
    std::fs::copy(fx(zip), dir(data).join(zip)).unwrap();
    std::fs::write(dir(data).join(format!("{zip}.sig")), fxs(sig)).unwrap();
    Saved { ready: Some(("9.9.9".into(), zip.into(), None)), ..Default::default() }.save(data).unwrap();
}

#[test]
fn the_swap_replaces_what_the_package_brings_and_can_go_back() {
    let t = tempfile::tempdir().unwrap();
    let exe = install(t.path());
    let data = t.path().join("data");
    ready(&data, "bakin-9.9.9.zip", "good.sig.b64");
    let key = fxs("pub.b64");
    let p = plan(&data, &exe, "1.0.0", &key, true, true).unwrap();
    assert_eq!((p.version.as_str(), p.exe_name.as_str(), p.relaunch, p.resume_music), ("9.9.9", "bakin.exe", true, true));
    assert_eq!(Plan::from_json(&p.to_json()).unwrap(), p, "the plan survives the trip to the helper");
    let app = exe.parent().unwrap();

    // the new Bakin didn't open: everything back as it was
    let mut sw = stage(&p.package, app, &p.exe_name).unwrap();
    assert_eq!(std::fs::read(&exe).unwrap(), b"old bakin 1.0.0\n", "staging touches nothing");
    sw.commit().unwrap();
    assert_eq!(std::fs::read(&exe).unwrap(), b"new bakin 9.9.9\n");
    assert_eq!(std::fs::read(app.join("resources/notes.txt")).unwrap(), b"nuevo\n");
    sw.rollback();
    assert_eq!(std::fs::read(&exe).unwrap(), b"old bakin 1.0.0\n");
    assert_eq!(std::fs::read(app.join("resources/notes.txt")).unwrap(), b"viejo\n");
    assert!(app.join("unins000.exe").exists() && !app.join(WORK).exists());
    write_result(&data, false, "1.0.0", "9.9.9", Some("no abrió"));
    assert_eq!(Saved::load(&data).failed, vec!["9.9.9".to_string()], "not downloaded again by itself");
    let note = result_note(&take_result(&data).unwrap()).unwrap();
    assert!(note.contains("9.9.9") && note.contains("1.0.0") && note.contains("no abrió"), "{note}");
    assert!(take_result(&data).is_none(), "told once");

    // it opened: the old files go, the uninstaller and the rest stay
    let mut sw = stage(&p.package, app, &p.exe_name).unwrap();
    sw.commit().unwrap();
    sw.finish();
    write_result(&data, true, "1.0.0", "9.9.9", None);
    assert_eq!(std::fs::read(&exe).unwrap(), b"new bakin 9.9.9\n");
    assert!(app.join("unins000.exe").exists() && !app.join(WORK).exists());
    let s = Saved::load(&data);
    assert!(s.ready.is_none() && s.failed.is_empty(), "{s:?}");
    assert!(!dir(&data).join("bakin-9.9.9.zip").exists(), "the package is cleaned up");
}

#[test]
fn a_swap_that_fails_halfway_undoes_itself() {
    let t = tempfile::tempdir().unwrap();
    let exe = install(t.path());
    let app = exe.parent().unwrap().to_path_buf();
    let mut sw = stage(&fx("bakin-9.9.9.zip"), &app, "bakin.exe").unwrap();
    // something holds resources/ as a file where the package wants a folder: the 2nd file fails
    std::fs::remove_dir_all(app.join(WORK).join("new").join("resources")).unwrap();
    let e = sw.commit().unwrap_err();
    assert!(e.contains("como estaba"), "{e}");
    assert_eq!(std::fs::read(&exe).unwrap(), b"old bakin 1.0.0\n", "the first file came back");
    assert_eq!(std::fs::read(app.join("resources/notes.txt")).unwrap(), b"viejo\n");
}

#[test]
fn hostile_or_incomplete_packages_are_refused_before_touching_bakin() {
    let t = tempfile::tempdir().unwrap();
    let exe = install(t.path());
    let app = exe.parent().unwrap();
    assert!(stage(&fx("evil.zip"), app, "bakin.exe").unwrap_err().contains("sale de la carpeta"));
    assert!(!t.path().join("evil.txt").exists());
    assert!(stage(&fx("noexe.zip"), app, "bakin.exe").unwrap_err().contains("bakin.exe"));
    assert!(stage(&fx("good.sig.b64"), app, "bakin.exe").is_err(), "not a zip");
    assert_eq!(std::fs::read(&exe).unwrap(), b"old bakin 1.0.0\n");
}

#[test]
fn the_helper_unpacks_the_bytes_it_verified_never_the_file_again() {
    // QA C589: the package is swapped on disk after its check; the verified bytes are what land
    let t = tempfile::tempdir().unwrap();
    let exe = install(t.path());
    let app = exe.parent().unwrap().to_path_buf();
    let good = std::fs::read(fx("bakin-9.9.9.zip")).unwrap();
    let on_disk = t.path().join("pkg.zip");
    std::fs::write(&on_disk, &good).unwrap();
    std::fs::copy(fx("evil.zip"), &on_disk).unwrap();
    let mut sw = stage_data(&good, &app, "bakin.exe").unwrap();
    sw.commit().unwrap();
    assert!(!t.path().join("evil.txt").exists());
    assert_ne!(std::fs::read(&exe).unwrap(), b"old bakin 1.0.0\n");
    sw.rollback();
    assert_eq!(std::fs::read(&exe).unwrap(), b"old bakin 1.0.0\n");
    // a reserved name in any case, or a stream name, is refused and leaves nothing behind
    for bad in [".BAKIN-UPDATE/old/bakin.exe", "bakin.exe:evil"] {
        let mut z = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        z.start_file("bakin.exe", zip::write::SimpleFileOptions::default()).unwrap();
        std::io::Write::write_all(&mut z, b"new").unwrap();
        z.start_file(bad, zip::write::SimpleFileOptions::default()).unwrap();
        std::io::Write::write_all(&mut z, b"x").unwrap();
        let bytes = z.finish().unwrap().into_inner();
        assert!(stage_data(&bytes, &app, "bakin.exe").is_err(), "{bad}");
        assert!(!app.join(WORK).exists(), "{bad}: the work folder is cleaned up");
    }
}

#[test]
fn a_rollback_that_cant_restore_a_file_keeps_it_aside() {
    // QA C589: the old exe stays in .bakin-update\old instead of being deleted with the folder
    let t = tempfile::tempdir().unwrap();
    let exe = install(t.path());
    let app = exe.parent().unwrap().to_path_buf();
    let mut sw = stage(&fx("bakin-9.9.9.zip"), &app, "bakin.exe").unwrap();
    sw.commit().unwrap();
    // something takes the old file's place while it's aside: a folder where bakin.exe goes back
    std::fs::remove_file(&exe).unwrap();
    std::fs::create_dir_all(exe.join("x")).unwrap();
    sw.rollback();
    assert!(app.join(WORK).join("old").join("bakin.exe").is_file(), "kept aside");
}

#[test]
fn bakin_moved_or_deleted_or_the_package_changed_on_disk() {
    let t = tempfile::tempdir().unwrap();
    let exe = install(t.path());
    let data = t.path().join("data");
    let key = fxs("pub.b64");
    assert!(plan(&data, &exe, "1.0.0", &key, true, false).unwrap_err().contains("No hay"));
    ready(&data, "bakin-9.9.9.zip", "good.sig.b64");
    // moved from outside
    let gone = t.path().join("Moved").join("bakin.exe");
    let e = plan(&data, &gone, "1.0.0", &key, true, false).unwrap_err();
    assert!(e.contains("ya no está") && e.contains("Moved"), "{e}");
    // the folder vanished between the plan and the swap
    assert!(stage(&fx("bakin-9.9.9.zip"), &t.path().join("Moved"), "bakin.exe").unwrap_err().contains("ya no existe"));
    // the package changed on disk after its download
    let p = dir(&data).join("bakin-9.9.9.zip");
    let mut b = std::fs::read(&p).unwrap();
    b[10] ^= 1;
    std::fs::write(&p, b).unwrap();
    assert!(plan(&data, &exe, "1.0.0", &key, true, false).unwrap_err().contains("cambió en el disco"));
    std::fs::remove_file(&p).unwrap();
    assert!(plan(&data, &exe, "1.0.0", &key, true, false).unwrap_err().contains("ya no está"));
}

#[test]
fn choices_are_remembered() {
    let t = tempfile::tempdir().unwrap();
    let s = Saved::load(t.path());
    assert!(s.auto && !s.at_quit, "looks by itself; installs at quit only if the user says so");
    Saved { at_quit: true, auto: false, ..s }.save(t.path()).unwrap();
    let s = Saved::load(t.path());
    assert!(!s.auto && s.at_quit);
    assert!(ok_marker(t.path(), "ab/../c1").ends_with("ok-abc1"));
}

/// HANDOFF › «Version naming» (QA C700): the user's daily build is shown as α1.0.0, the next
/// fixes as α1.0.0·N, a release plainly; the semver string still orders them for the updater.
#[test]
fn the_version_is_shown_as_the_user_names_it() {
    assert_eq!(display_version("1.0.0-alpha.1"), "α1.0.0");
    assert_eq!(display_version("1.0.0-alpha.2"), "α1.0.0·2");
    assert_eq!(display_version("v1.0.0-alpha.12"), "α1.0.0·12");
    assert_eq!(display_version("1.0.0"), "1.0.0");
    assert_eq!(display_version("0.24.1"), "0.24.1");
    assert_eq!(display_version("1.0.0-beta.1"), "1.0.0-beta.1", "anything else as it is");
    assert!(is_newer("1.0.0-alpha.1", "1.0.0-alpha.2") && is_newer("1.0.0-alpha.9", "1.0.0"));
}
