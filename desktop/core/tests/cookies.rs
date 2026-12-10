//! tests/test_cookies.py and the service half of tests/test_vault.py, ported (PLAN-1.0 D8):
//! cookies that stop logging in, noticed from the file and from downloads, reported without ever
//! reading the values into anything kept or shown; the vault's import, the extension's cookies,
//! «usar las guardadas», forgetting them. Fake cookies only, in a temp folder.

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use bakin_core::job::Cancel;
use bakin_core::mediadl::run::{download, Opts, RunError, Runner, Seen, Ytdlp};
use bakin_core::mediadl::{self as m, cookies, Preset};
use bakin_core::tools::Tools;
use bakin_core::vault;
use serde_json::{json, Value};

const SECRET: &str = "zzSECRETzz";

fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs() as i64
}

fn write_cookies(path: &Path, expires: i64, session: bool) -> PathBuf {
    let mut rows = vec!["# Netscape HTTP Cookie File".to_string(), String::new()];
    rows.push(format!(".youtube.com\tTRUE\t/\tTRUE\t{expires}\tPREF\t{SECRET}"));
    if session {
        rows.push(format!("#HttpOnly_.youtube.com\tTRUE\t/\tTRUE\t{expires}\t__Secure-3PSID\t{SECRET}"));
        rows.push(format!(".google.com\tTRUE\t/\tFALSE\t{}\tSAPISID\t{SECRET}", expires + 999));
    }
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, rows.join("\n") + "\n").unwrap();
    path.to_path_buf()
}

fn preset(kw: &[(&str, Value)]) -> Preset {
    m::clean_preset(&m::new_preset("P", kw))
}

#[test]
fn file_status_reads_names_and_expiry_never_values() {
    let t = tempfile::tempdir().unwrap();
    let soon = now() + 86400;
    let st = cookies::cookies_file_status(&write_cookies(&t.path().join("c.txt"), soon, true).display().to_string());
    assert!(st["exists"] == json!(true) && st["youtube_session"] == json!(true) && st["count"] == 3);
    assert_eq!(st["expires"], soon);
    assert_eq!(st["expired"], false);
    assert!(!st.to_string().contains(SECRET));
    assert_eq!(cookies::cookies_file_status(&write_cookies(&t.path().join("old.txt"), 1000, true).display().to_string())["expired"], true);
    assert_eq!(cookies::cookies_file_status(&write_cookies(&t.path().join("anon.txt"), soon, false).display().to_string())["youtube_session"], false);
    assert_eq!(cookies::cookies_file_status(&t.path().join("missing.txt").display().to_string())["exists"], false);
}

struct Fake(Box<dyn FnMut(&[String]) -> (i32, Seen)>);
impl Ytdlp for Fake {
    fn run(&mut self, args: &[String]) -> Result<(i32, Seen), RunError> {
        Ok((self.0)(args))
    }
}

fn age_gate_then(t: &Path, with_cookies: (i32, Seen)) -> m::MediaStats {
    let f = write_cookies(&t.join("c.txt"), now() + 86400, true);
    let mut fake = Fake(Box::new(move |a: &[String]| {
        if a.iter().any(|x| x == "--cookies") {
            with_cookies.clone()
        } else {
            (1, Seen { errors: vec!["[youtube] x: Sign in to confirm your age. This video may be inappropriate".into()], started: vec![json!("x")], ..Seen::default() })
        }
    }));
    let p = preset(&[("cookies_mode", json!("auto")), ("cookies_source", json!("file")), ("cookies_file", json!(f.display().to_string()))]);
    download(&["https://youtu.be/x".into()], &p, t, t, &Tools::default(), &|_| {}, &Cancel::new(), &mut fake, Opts::default()).unwrap()
}

#[test]
fn cookies_that_still_get_the_age_gate_are_bad() {
    let t = tempfile::tempdir().unwrap();
    let st = age_gate_then(t.path(), (1, Seen { errors: vec!["[youtube] x: Sign in to confirm your age".into()], started: vec![json!("x")], ..Seen::default() }));
    assert!(st.cookies_bad);
}

#[test]
fn rotated_cookies_warning_is_bad() {
    let t = tempfile::tempdir().unwrap();
    let st = age_gate_then(t.path(), (1, Seen { cookies_expired: true, started: vec![json!("x")], ..Seen::default() }));
    assert!(st.cookies_bad);
}

#[test]
fn working_cookies_are_fine() {
    let t = tempfile::tempdir().unwrap();
    let st = age_gate_then(t.path(), (0, Seen { done: vec![json!({"id": "x", "filepath": ""})], started: vec![json!("x")], ..Seen::default() }));
    assert!(st.done == 1 && !st.cookies_bad);
}

#[test]
fn runner_notices_the_rotation_warning() {
    let mut seen = Seen::default();
    let emit = |_: Value| {};
    let mut r = Runner::new(&emit, Cancel::new(), false, None);
    r.line("WARNING: [youtube] The provided YouTube account cookies are no longer valid. They have likely been rotated in the browser as a security measure.", &mut seen);
    assert!(seen.cookies_expired);
}

fn set_age(p: &Path, secs_ago: u64) {
    let when = SystemTime::now() - std::time::Duration::from_secs(secs_ago);
    let f = std::fs::File::options().write(true).open(p).unwrap();
    f.set_modified(when).unwrap();
}

#[test]
fn reported_once_and_a_new_export_clears_it() {
    // test_cookies.py::test_service_reports_once_and_a_new_export_clears_it + test_new_cookies_that_fail_again_are_reported_again
    let t = tempfile::tempdir().unwrap();
    let app = t.path();
    let f = write_cookies(&app.join("c.txt"), now() + 86400, true);
    let mut s = m::load_settings(app);
    for p in s["presets"].as_array_mut().unwrap() {
        if p["cookies_mode"] != "off" {
            p["cookies_source"] = json!("file");
            p["cookies_file"] = json!(f.display().to_string());
        }
    }
    m::save_settings(app, &s).unwrap();
    set_age(&f, 3600);
    let p = m::preset_by_id(&m::load_settings(app), "bimusic").unwrap();
    assert!(cookies::mark_bad(app, &p));
    assert!(!cookies::mark_bad(app, &p)); // once
    let st = cookies::status(app);
    let list = st["cookies"].as_array().unwrap();
    assert_eq!(list.len(), 1);
    assert!(list[0]["bad"] == json!(true) && list[0]["youtube_session"] == json!(true));
    assert!(!st.to_string().contains(SECRET));
    assert!(!std::fs::read_to_string(app.join("cookies-health.json")).unwrap().contains(SECRET));
    write_cookies(&f, now() + 86400, true); // the user exports a new one
    assert_eq!(cookies::status(app)["cookies"][0]["bad"], false);
    assert!(cookies::mark_bad(app, &p)); // and those fail too: said again
}

const FAKE: &str = "# Netscape HTTP Cookie File\n";

fn fake_cookies() -> String {
    let e = now() + 86400 * 30;
    format!("{FAKE}.youtube.com\tTRUE\t/\tTRUE\t{e}\tSID\tfake-not-a-real-value\n.youtube.com\tTRUE\t/\tTRUE\t{e}\tPREF\tf1=1\n")
}

fn exported(app: &Path, text: &str) -> PathBuf {
    let p = app.join("exported").join("cookies.txt");
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(&p, text).unwrap();
    p
}

fn edit_presets(app: &Path, f: impl Fn(&mut serde_json::Map<String, Value>)) {
    let mut s = m::load_settings(app);
    for p in s["presets"].as_array_mut().unwrap() {
        f(p.as_object_mut().unwrap());
    }
    m::save_settings(app, &s).unwrap();
}

fn by_id(app: &Path, id: &str) -> Preset {
    m::preset_by_id(&m::load_settings(app), id).unwrap()
}

#[test]
fn import_switches_the_presets_and_never_returns_values() {
    let t = tempfile::tempdir().unwrap();
    let app = t.path();
    let src = exported(app, &fake_cookies());
    let path = src.display().to_string();
    edit_presets(app, |p| {
        if p["id"] == "biliked" {
            p.insert("cookies_source".into(), json!("file"));
            p.insert("cookies_file".into(), json!(path));
        }
    });
    let res = cookies::import(app, ""); // no path: the one file the presets use
    assert_eq!(res["ok"], true, "{res}");
    assert!(!res.to_string().contains("fake-not-a-real-value"));
    assert!(res["status"]["youtube_session"] == json!(true) && res["status"]["vault"] == json!(true));
    let liked = by_id(app, "biliked");
    assert_eq!((m::text(&liked, "cookies_source"), m::text(&liked, "cookies_file")), ("vault", ""));
    assert!(src.exists()); // the plain file stays until the user deletes it
    let st = cookies::status(app);
    assert!(st["cookies"].as_array().unwrap().iter().any(|c| c["vault"] == json!(true) && c["youtube_session"] == json!(true)));
    assert!(!cookies::vault_and_files(app).to_string().contains("fake-not-a-real-value"));
    // then the plain one goes: overwritten and deleted, not to the Recycle Bin
    assert_eq!(cookies::delete_original(app)["ok"], true);
    assert!(!src.exists());
    assert_eq!(m::load_settings(app)["cookies_imported_from"], "");
}

#[test]
fn a_file_without_a_youtube_session_is_refused() {
    let t = tempfile::tempdir().unwrap();
    let src = exported(t.path(), "# Netscape HTTP Cookie File\n.example.com\tTRUE\t/\tTRUE\t0\tx\ty\n");
    let res = cookies::import(t.path(), &src.display().to_string());
    assert_eq!(res["ok"], false);
    assert!(!vault::has(t.path(), m::VAULT_COOKIES));
    // and not a binary file named instead (SEC §1, QA C138)
    let bin = t.path().join("x.bin");
    std::fs::write(&bin, [0u8, 1, 2, 3]).unwrap();
    assert_eq!(cookies::import(t.path(), &bin.display().to_string())["error"], "Ese archivo no es un cookies.txt.");
}

#[test]
fn downloads_use_a_plain_copy_only_while_running_and_keep_renewed_cookies() {
    let t = tempfile::tempdir().unwrap();
    let app = t.path().to_path_buf();
    vault::put(&app, m::VAULT_COOKIES, fake_cookies().as_bytes()).unwrap();
    let mut p = m::builtin_presets("Música").into_iter().find(|p| m::text(p, "id") == "biliked").unwrap();
    p.insert("cookies_source".into(), json!("vault"));
    p.insert("cookies_mode".into(), json!("always"));
    let p = m::clean_preset(&p);
    let seen_path = std::sync::Arc::new(std::sync::Mutex::new((PathBuf::new(), false)));
    let sp = seen_path.clone();
    let expected = fake_cookies();
    let mut fake = Fake(Box::new(move |a: &[String]| {
        let i = a.iter().position(|x| x == "--cookies").unwrap();
        let path = PathBuf::from(&a[i + 1]);
        let plain = std::fs::read_to_string(&path).unwrap() == expected;
        // yt-dlp writes renewed cookies back
        let mut text = std::fs::read_to_string(&path).unwrap();
        text.push_str(&format!(".youtube.com\tTRUE\t/\tTRUE\t{}\tSAPISID\trenewed\n", now() + 99999));
        std::fs::write(&path, text).unwrap();
        *sp.lock().unwrap() = (path, plain);
        (0, Seen::default())
    }));
    download(&["https://music.youtube.com/playlist?list=LM".into()], &p, &app.join("dl"), &app, &Tools::default(), &|_| {}, &Cancel::new(), &mut fake, Opts::default()).unwrap();
    let (path, plain) = seen_path.lock().unwrap().clone();
    assert!(plain);
    assert!(!path.exists()); // wiped when the run ended
    assert!(String::from_utf8(vault::get(&app, m::VAULT_COOKIES).unwrap().unwrap()).unwrap().contains("renewed"));
    assert_eq!(cookies::vault_live(), (0, None));
    // QA C592: a run that panics still wipes the plain copy (here, in the same test: the vault's
    // users are one count for the whole process)
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _ = cookies::with_vault(&app, &p, || -> Result<(), m::MediaError> { panic!("yt-dlp went wrong") });
    }));
    assert!(r.is_err());
    assert_eq!(cookies::vault_live(), (0, None));
    let left: Vec<_> = std::fs::read_dir(app.join("vault")).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| n.starts_with("run-")).collect();
    assert!(left.is_empty(), "{left:?}");
}

#[test]
fn forget_turns_the_vault_presets_off() {
    let t = tempfile::tempdir().unwrap();
    let app = t.path();
    let src = exported(app, &fake_cookies());
    let path = src.display().to_string();
    edit_presets(app, |p| {
        if p["id"] == "biliked" {
            p.insert("cookies_source".into(), json!("file"));
            p.insert("cookies_file".into(), json!(path));
        }
    });
    assert_eq!(cookies::import(app, &src.display().to_string())["ok"], true);
    assert_eq!(cookies::forget(app)["ok"], true);
    assert!(!vault::has(app, m::VAULT_COOKIES));
    assert_eq!(m::text(&by_id(app, "biliked"), "cookies_mode"), "off");
}

#[test]
fn use_vault_moves_the_presets_stuck_on_a_locked_browser() {
    let t = tempfile::tempdir().unwrap();
    let app = t.path();
    assert_eq!(cookies::use_vault(app)["ok"], false); // nothing saved yet
    let src = exported(app, &fake_cookies());
    assert_eq!(cookies::import(app, &src.display().to_string())["ok"], true);
    edit_presets(app, |p| {
        p.insert("cookies_source".into(), json!("browser"));
        p.insert("cookies_browser".into(), json!(if p["id"] == "bimusic" { "firefox" } else { "brave" }));
        p.insert("cookies_mode".into(), json!("auto"));
    });
    assert_eq!(cookies::use_vault(app)["ok"], true);
    assert_eq!(m::text(&by_id(app, "biliked"), "cookies_source"), "vault");
    assert_eq!(m::text(&by_id(app, "bimusic"), "cookies_source"), "browser");
}

#[test]
fn import_also_serves_presets_stuck_on_a_locked_browser() {
    let t = tempfile::tempdir().unwrap();
    let app = t.path();
    let src = exported(app, &fake_cookies());
    edit_presets(app, |p| {
        p.insert("cookies_source".into(), json!("browser"));
        p.insert("cookies_browser".into(), json!(if p["id"] == "bimusic" { "firefox" } else { "brave" }));
    });
    assert_eq!(cookies::import(app, &src.display().to_string())["ok"], true);
    assert_eq!(m::text(&by_id(app, "biliked"), "cookies_source"), "vault");
    assert_eq!(m::text(&by_id(app, "bimusic"), "cookies_source"), "browser"); // Firefox works: left alone
}

#[test]
fn cookies_from_the_extension_become_the_vaults() {
    let t = tempfile::tempdir().unwrap();
    let app = t.path();
    assert_eq!(cookies::take_incoming(app)["none"], true);
    let text = fake_cookies();
    vault::put(app, cookies::INCOMING, text.as_bytes()).unwrap();
    edit_presets(app, |p| {
        p.insert("cookies_source".into(), json!("browser"));
        p.insert("cookies_browser".into(), json!("brave"));
        p.insert("cookies_mode".into(), json!("auto"));
    });
    let r = cookies::take_incoming(app);
    assert!(r["ok"] == json!(true) && !r["presets"].as_array().unwrap().is_empty());
    assert!(!vault::has(app, cookies::INCOMING));
    assert_eq!(vault::get(app, m::VAULT_COOKIES).unwrap().unwrap(), text.as_bytes());
    assert!(m::presets(&m::load_settings(app)).iter().all(|p| m::text(p, "cookies_source") == "vault"));
    vault::put(app, cookies::INCOMING, b"# Netscape HTTP Cookie File\n.youtube.com\tTRUE\t/\tFALSE\t0\tPREF\tx\n").unwrap();
    assert_eq!(cookies::take_incoming(app)["ok"], false);
    assert!(!vault::has(app, cookies::INCOMING)); // signed out: dropped
}
