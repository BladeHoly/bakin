//! The tools' installer and the thumbnails' disk cache (PLAN-1.0 α6 D2, D5; OPT I2), offline:
//! GitHub and the catalogue are folders of generated files ([`DirFetch`]); every install goes to a
//! temporary data folder, never the user's tools.

#![cfg(feature = "downloads")]

use std::io::Write;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use bakin_core::job::Cancel;
use bakin_core::net::{self, DirFetch, Fetch};
use bakin_core::tools;
use sha2::Digest;

/// A real (tiny) Windows program to stand in for a tool: the installer runs what it installs
/// (`--version`), and bytes that aren't a program made Windows show a modal «Unsupported 16-Bit
/// Application» box on the user's screen (2026-12-07). `tag` changes its bytes (a new release)
/// without breaking it: appended after the image, Windows ignores it.
fn stand_in(tag: &str) -> Vec<u8> {
    let mut b = std::fs::read(env!("CARGO_BIN_EXE_bakin-fake-ytdlp")).unwrap();
    b.extend_from_slice(tag.as_bytes());
    assert!(bakin_core::job::is_pe(&b));
    b
}

fn sha(b: &[u8]) -> String {
    sha2::Sha256::digest(b).iter().map(|x| format!("{x:02x}")).collect()
}

fn zip_of(members: &[(&str, &[u8])]) -> Vec<u8> {
    let mut w = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (name, data) in members {
        w.start_file(*name, zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated)).unwrap();
        w.write_all(data).unwrap();
    }
    w.finish().unwrap().into_inner()
}

/// A release folder: yt-dlp.exe + SHA2-256SUMS, the ffmpeg zip + checksums.sha256.
fn release(dir: &Path, ytdlp: &[u8], ffzip: &[u8]) {
    std::fs::write(dir.join("yt-dlp.exe"), ytdlp).unwrap();
    std::fs::write(dir.join("SHA2-256SUMS"), format!("{}  yt-dlp_linux\n{}  yt-dlp.exe\n", "a".repeat(64), sha(ytdlp))).unwrap();
    std::fs::write(dir.join("ffmpeg-master-latest-win64-gpl.zip"), ffzip).unwrap();
    std::fs::write(dir.join("checksums.sha256"), format!("{}  ffmpeg-master-latest-win64-gpl.zip\n", sha(ffzip))).unwrap();
}

/// Only what's expected is left in tools/: the tool folders and state.json, nothing temporary.
fn leftovers(app: &Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(tools::tools_dir(app)).map(|rd| rd.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect()).unwrap_or_default();
    v.retain(|n| !matches!(n.as_str(), "yt-dlp" | "ffmpeg" | "deno" | "state.json"));
    v
}

#[test]
fn installs_ytdlp_after_checking_its_sha256() {
    let (app, gh) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let fake = stand_in("fake yt-dlp");
    release(gh.path(), &fake, &zip_of(&[]));
    let f = DirFetch { root: gh.path().into() };
    let seen = std::sync::Mutex::new(Vec::new());
    let v = tools::install(app.path(), "yt-dlp", &f, &|d, t| seen.lock().unwrap().push((d, t)), None).unwrap();
    assert_eq!(v, "2099.01.01", "it ran what it installed");
    let exe = tools::managed_path(app.path(), "yt-dlp", None);
    assert_eq!(std::fs::read(&exe).unwrap(), fake);
    let st: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(tools::tools_dir(app.path()).join("state.json")).unwrap()).unwrap();
    assert_eq!(st["yt-dlp"]["sha256"], sha(&fake));
    assert!(st["yt-dlp"]["checked_at"].as_str().unwrap().ends_with('Z'));
    let n = fake.len() as u64;
    assert_eq!(seen.lock().unwrap().last().copied(), Some((n, Some(n))));
    assert!(leftovers(app.path()).is_empty());
    // the same release: no update; a new one: an update
    assert_eq!(tools::update_available(app.path(), "yt-dlp", &f).unwrap(), Some(false));
    release(gh.path(), &stand_in("newer"), &zip_of(&[]));
    assert_eq!(tools::update_available(app.path(), "yt-dlp", &f).unwrap(), Some(true));
    assert_eq!(tools::update_available(app.path(), "ffmpeg", &f).unwrap(), None);
}

#[test]
fn a_wrong_checksum_installs_nothing_and_keeps_the_old_copy() {
    let (app, gh) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let good = stand_in("good");
    release(gh.path(), &good, &zip_of(&[]));
    let f = DirFetch { root: gh.path().into() };
    tools::install(app.path(), "yt-dlp", &f, &|_, _| {}, None).unwrap();
    std::fs::write(gh.path().join("yt-dlp.exe"), stand_in("tampered")).unwrap();
    let e = tools::install(app.path(), "yt-dlp", &f, &|_, _| {}, None).unwrap_err();
    assert!(e.contains("no coincide con su checksum oficial"), "{e}");
    assert_eq!(std::fs::read(tools::managed_path(app.path(), "yt-dlp", None)).unwrap(), good);
    assert!(leftovers(app.path()).is_empty(), "{:?}", leftovers(app.path()));
}

#[test]
fn ffmpeg_takes_only_its_two_exes_from_the_zip() {
    let (app, gh) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (ff, fp) = (stand_in("ffmpeg"), stand_in("ffprobe"));
    let z = zip_of(&[
        ("../evil.exe", b"no"),
        ("ffmpeg-master-latest-win64-gpl/bin/ffmpeg.exe", &ff),
        ("ffmpeg-master-latest-win64-gpl/bin/ffprobe.exe", &fp),
        ("ffmpeg-master-latest-win64-gpl/bin/ffplay.exe", b"MZ not wanted"),
        ("ffmpeg-master-latest-win64-gpl/doc/readme.txt", b"hi"),
    ]);
    release(gh.path(), b"x", &z);
    let v = tools::install(app.path(), "ffmpeg", &DirFetch { root: gh.path().into() }, &|_, _| {}, None).unwrap();
    assert_eq!(v, "N-fake");
    let mut got: Vec<String> = std::fs::read_dir(tools::tools_dir(app.path()).join("ffmpeg")).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    got.sort();
    assert_eq!(got, ["ffmpeg.exe", "ffprobe.exe"]);
    assert!(!app.path().join("evil.exe").exists() && !tools::tools_dir(app.path()).join("evil.exe").exists());
    assert!(leftovers(app.path()).is_empty());
}

#[test]
fn member_names_are_an_allowlist() {
    let names = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    assert_eq!(tools::member_for(&names(&["../ffmpeg.exe"]), "ffmpeg.exe"), None);
    assert_eq!(tools::member_for(&names(&["a/../../ffmpeg.exe"]), "ffmpeg.exe"), None);
    assert_eq!(tools::member_for(&names(&["/abs/ffmpeg.exe", "C:/x/ffmpeg.exe"]), "ffmpeg.exe"), None);
    assert_eq!(tools::member_for(&names(&["bin/ffmpeg.exe.txt", "bin/notffmpeg.exe"]), "ffmpeg.exe"), None);
    assert_eq!(tools::member_for(&names(&["x", "Bin\\FFMPEG.EXE"]), "ffmpeg.exe"), Some(1));
}

#[test]
fn a_hostile_zip_without_the_exe_is_refused() {
    let (app, gh) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    release(gh.path(), b"x", &zip_of(&[("../ffmpeg.exe", b"MZ"), ("../ffprobe.exe", b"MZ")]));
    let e = tools::install(app.path(), "ffmpeg", &DirFetch { root: gh.path().into() }, &|_, _| {}, None).unwrap_err();
    assert!(e.contains("no está en el paquete"), "{e}");
    assert!(!tools::tools_dir(app.path()).join("ffmpeg").exists());
    assert!(leftovers(app.path()).is_empty());
}

#[test]
fn a_member_over_the_cap_is_refused_whatever_its_header_says() {
    let (app, gh) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let big = vec![0u8; 64 * 1024];
    release(gh.path(), b"x", &zip_of(&[("bin/ffmpeg.exe", &big), ("bin/ffprobe.exe", b"MZ")]));
    let e = tools::install_with(app.path(), "ffmpeg", &DirFetch { root: gh.path().into() }, &|_, _| {}, None, 1024).unwrap_err();
    assert!(e.contains("ffmpeg.exe es demasiado grande"), "{e}");
    assert!(!tools::tools_dir(app.path()).join("ffmpeg").exists());
    assert!(leftovers(app.path()).is_empty());
    assert!(tools::MAX_MEMBER == 500 * 1024 * 1024);
}

#[test]
fn a_download_over_its_cap_stops_and_leaves_nothing() {
    // QA C593: the cap is twice the member cap (1 GB in use), at least 1 MB
    let (app, gh) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    release(gh.path(), &vec![7u8; 2 << 20], &zip_of(&[]));
    let e = tools::install_with(app.path(), "yt-dlp", &DirFetch { root: gh.path().into() }, &|_, _| {}, None, 1024).unwrap_err();
    assert!(e.contains("demasiado grande"), "{e}");
    assert!(!tools::tools_dir(app.path()).join("yt-dlp").exists());
    assert!(leftovers(app.path()).is_empty());
}

#[test]
fn cancelling_leaves_nothing() {
    let (app, gh) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    release(gh.path(), &vec![7u8; 300 * 1024], &zip_of(&[]));
    let c = Cancel::new();
    let e = tools::install(app.path(), "yt-dlp", &DirFetch { root: gh.path().into() }, &|_, _| c.set(), Some(&c)).unwrap_err();
    assert_eq!(e, "cancelado");
    assert!(!tools::managed_path(app.path(), "yt-dlp", None).exists());
    assert!(leftovers(app.path()).is_empty());
}

#[test]
fn sweep_cleans_what_an_interrupted_install_left() {
    let app = tempfile::tempdir().unwrap();
    let d = tools::tools_dir(app.path());
    std::fs::create_dir_all(d.join("yt-dlp-abc123")).unwrap();
    std::fs::write(d.join("ffmpeg-x.download"), b"half").unwrap();
    // swapped out, never swapped in: the old copy comes back
    std::fs::create_dir_all(d.join("deno.old")).unwrap();
    std::fs::write(d.join("deno.old").join("deno.exe"), b"MZ").unwrap();
    tools::sweep(app.path());
    assert!(d.join("deno").join("deno.exe").is_file());
    assert!(leftovers(app.path()).is_empty(), "{:?}", leftovers(app.path()));
}

#[test]
fn only_https_to_known_hosts() {
    assert!(net::split_url("https://github.com/yt-dlp/yt-dlp/releases").is_some());
    assert!(net::split_url("http://github.com/x").is_none());
    assert!(net::split_url("https://evil.example/x").is_none());
    assert!(net::split_url("https://github.com@evil.example/x").is_none());
    assert!(net::split_url("https://github.com:8443/x").is_none());
    assert!(net::split_url("file:///C:/x").is_none());
    let f = DirFetch { root: "C:/nowhere".into() };
    assert!(f.file_for("https://github.com/a/..").is_none());
    assert_eq!(f.file_for("https://i.ytimg.com/vi/x/hq.jpg?x=1").unwrap(), Path::new("C:/nowhere").join("hq.jpg"));
}

/// Counts how many fetches run at once.
struct Counting {
    inner: DirFetch,
    now: AtomicUsize,
    peak: AtomicUsize,
    calls: AtomicUsize,
}

impl Fetch for Counting {
    fn get(&self, url: &str, sink: &mut dyn FnMut(&[u8], Option<u64>) -> Result<(), String>) -> Result<(), String> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        let n = self.now.fetch_add(1, Ordering::SeqCst) + 1;
        self.peak.fetch_max(n, Ordering::SeqCst);
        std::thread::sleep(Duration::from_millis(30));
        let r = self.inner.get(url, sink);
        self.now.fetch_sub(1, Ordering::SeqCst);
        r
    }
}

#[test]
fn thumbnails_are_cached_on_disk_four_at_a_time() {
    let (cache, cdn) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let mut urls = Vec::new();
    for i in 0..12 {
        std::fs::write(cdn.path().join(format!("t{i}.jpg")), [&[0xFF, 0xD8, 0xFF, 0xE0][..], &[i as u8; 40][..]].concat()).unwrap();
        urls.push(format!("https://i.ytimg.com/vi/v{i}/t{i}.jpg"));
    }
    std::fs::write(cdn.path().join("page.jpg"), b"<html>not a picture</html>").unwrap();
    urls.push("https://i.ytimg.com/vi/x/page.jpg".into());
    urls.push("https://evil.example/t1.jpg".into());
    urls.push(urls[0].clone());
    let f = Counting { inner: DirFetch { root: cdn.path().into() }, now: AtomicUsize::new(0), peak: AtomicUsize::new(0), calls: AtomicUsize::new(0) };
    let got = net::thumbs(cache.path(), &urls, &f);
    assert_eq!(got.len(), 12);
    assert!(f.peak.load(Ordering::SeqCst) <= net::PARALLEL && f.peak.load(Ordering::SeqCst) > 1);
    assert_eq!(f.calls.load(Ordering::SeqCst), 13, "each once; the other host never asked");
    assert!(got.iter().all(|(_, p)| p.starts_with(cache.path()) && p.extension().unwrap() == "jpg"));
    // the second time it's all on disk
    let again = net::thumbs(cache.path(), &urls, &f);
    assert_eq!(again.len(), 12);
    assert_eq!(f.calls.load(Ordering::SeqCst), 14, "only the one that wasn't a picture is asked again");
    net::prune(cache.path(), 44 * 6);
    assert_eq!(std::fs::read_dir(cache.path()).unwrap().count(), 6);
}

#[test]
fn a_test_copy_never_goes_online() {
    // no BAKIN_NET_FIXTURES without BAKIN_HOME: then Windows' client, which this test never calls
    if std::env::var_os("BAKIN_HOME").is_none() {
        assert!(net::fixtures().is_none());
    }
    assert!(net::Offline.get_bytes("https://github.com/x", 10).is_err());
}

/// The guard (2026-12-07, the user's screen got a modal «Unsupported 16-Bit Application» from a
/// test): an `.exe` that isn't a Windows program is never started, in a test or in the app, and
/// a test that tries fails (`job::guard` panics in a test build: this one checks the refusal).
#[test]
fn an_exe_that_isnt_a_program_is_never_run() {
    let t = tempfile::tempdir().unwrap();
    let fake = t.path().join("yt-dlp.exe");
    std::fs::write(&fake, b"MZ fake yt-dlp").unwrap();
    let cmd = tools::command(&fake);
    let e = bakin_core::job::check(&cmd).unwrap_err();
    assert!(e.to_string().contains("no es un programa de Windows"), "{e}");
    let caught = std::panic::catch_unwind(|| tools::run_quick(&fake, &["--version"], Duration::from_secs(5)));
    assert!(caught.is_err(), "a test build panics instead of running it");
    // a real one runs
    let real = t.path().join("real.exe");
    std::fs::write(&real, stand_in("")).unwrap();
    assert!(bakin_core::job::check(&tools::command(&real)).is_ok());
    assert_eq!(tools::run_quick(&real, &["--version"], Duration::from_secs(20)).unwrap().trim(), "2099.01.01");
    assert!(!bakin_core::job::is_pe(b"MZ") && !bakin_core::job::is_pe(&[0u8; 64]));
}