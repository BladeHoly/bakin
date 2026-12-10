//! tests/test_mediadl.py, ported before the code (PLAN-1.0 D8): arguments, presets, archive,
//! the runner's lines, cookies when the site asks, YouTube stopping the run, «¿audio o video?»,
//! the friendly errors. No network: yt-dlp never runs here (a fake answers, `Fake` below).

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use bakin_core::job::Cancel;
use bakin_core::mediadl::run::{download, Opts, RunError, Runner, Seen, Ytdlp};
use bakin_core::mediadl::{self as m, archive, Preset};
use bakin_core::tools::Tools;
use serde_json::{json, Value};

fn preset(kw: &[(&str, Value)]) -> Preset {
    m::clean_preset(&m::new_preset("P", kw))
}

fn arg<'a>(a: &'a [String], flag: &str) -> &'a str {
    &a[a.iter().position(|x| x == flag).unwrap_or_else(|| panic!("{flag} in {a:?}")) + 1]
}

fn args(p: &Preset, url: &str, dir: &Path, cookies: bool) -> Vec<String> {
    m::build_args(p, url, dir, cookies, &Tools::default()).unwrap()
}

#[test]
fn audio_args_match_the_script() {
    let t = tempfile::tempdir().unwrap();
    let a = args(
        &preset(&[("audio_format", json!("flac")), ("sponsorblock", json!("sponsor, selfpromo")), ("rate_limit", json!("2M")), ("playlist_items", json!("1:10"))]),
        "https://youtu.be/x",
        t.path(),
        false,
    );
    let i = a.iter().position(|x| x == "--extract-audio").unwrap();
    assert_eq!(a[i..i + 5], ["--extract-audio", "--audio-format", "flac", "--audio-quality", "0"]);
    for f in ["--embed-thumbnail", "--embed-metadata", "--no-overwrites", "--no-abort-on-error", "--ignore-errors"] {
        assert!(a.iter().any(|x| x == f), "{f}");
    }
    assert_eq!(arg(&a, "--download-archive"), t.path().join("archive.txt").display().to_string());
    assert_eq!(arg(&a, "--sponsorblock-remove"), "sponsor,selfpromo");
    assert_eq!((arg(&a, "--limit-rate"), arg(&a, "--playlist-items")), ("2M", "1:10"));
    assert_eq!((arg(&a, "--sleep-interval"), arg(&a, "--max-sleep-interval")), ("4", "9"));
    assert_eq!(a[a.len() - 2..], ["--", "https://youtu.be/x"]); // a URL can never be read as an option
    // QA C1027: the artist written into the file without YouTube Music's repeats, one per pass
    let passes = a.windows(4).filter(|w| w[0] == "--replace-in-metadata" && w[1] == "artist,album_artist").count();
    assert_eq!(passes, bakin_core::mediadl::args::DEDUPE_PASSES);
    assert!(!a.iter().any(|x| x == "--cookies" || x == "--cookies-from-browser"));
}

#[test]
fn video_args_with_height_cap() {
    let t = tempfile::tempdir().unwrap();
    let a = args(&preset(&[("mode", json!("video")), ("video_max_height", json!(1080))]), "https://x.test/v", t.path(), false);
    assert!(arg(&a, "--format").contains("[height<=1080]") && arg(&a, "--merge-output-format") == "mp4");
    assert!(!a.iter().any(|x| x == "--extract-audio"));
}

#[test]
fn cookies_from_brave_profile_or_file() {
    let t = tempfile::tempdir().unwrap();
    let a = args(&preset(&[("cookies_browser", json!("brave")), ("cookies_profile", json!("Profile 1"))]), "https://x", t.path(), true);
    assert_eq!(arg(&a, "--cookies-from-browser"), "brave:Profile 1");
    let f = t.path().join("cookies.txt");
    std::fs::write(&f, "# Netscape HTTP Cookie File\n").unwrap();
    let a = args(&preset(&[("cookies_source", json!("file")), ("cookies_file", json!(f.display().to_string()))]), "https://x", t.path(), true);
    assert_eq!(arg(&a, "--cookies"), f.display().to_string());
    let missing = preset(&[("cookies_source", json!("file")), ("cookies_file", json!(t.path().join("nope.txt").display().to_string()))]);
    assert!(m::build_args(&missing, "https://x", t.path(), true, &Tools::default()).is_err());
}

#[test]
fn clean_preset_rejects_junk() {
    let raw = json!({"name": "x", "audio_format": "exe", "audio_quality": "999", "mode": "rm -rf", "cookies_browser": "netscape",
        "cookies_profile": "a:b\nc", "rate_limit": "fast; del", "playlist_items": "1;calc", "sleep_min": 50, "sleep_max": 3,
        "template": "%(title)s", "sponsorblock": "sponsor;rm"});
    let p = m::clean_preset(raw.as_object().unwrap());
    assert_eq!((m::text(&p, "audio_format"), m::text(&p, "audio_quality"), m::text(&p, "mode"), m::text(&p, "cookies_browser")), ("mp3", "0", "audio", "brave"));
    assert_eq!((m::text(&p, "cookies_profile"), m::text(&p, "rate_limit"), m::text(&p, "playlist_items")), ("abc", "", ""));
    assert_eq!(m::int(&p, "sleep_max"), 50);
    assert!(m::text(&p, "template").ends_with(".%(ext)s") && m::text(&p, "sponsorblock").is_empty());
}

#[test]
fn templates_never_climb_out_or_name_a_drive() {
    // SEC §5 / §12.5: subfolders yes, «..» or a drive no
    for bad in ["..\\x [%(id)s].%(ext)s", "a/../../b.%(ext)s", "C:\\x.%(ext)s", "\\\\srv\\s.%(ext)s", "/etc/x"] {
        let p = preset(&[("template", json!(bad))]);
        assert_eq!(m::text(&p, "template"), m::template("artist"), "{bad}");
    }
    assert_eq!(m::text(&preset(&[("template", json!("%(uploader)s/%(title)s.%(ext)s"))]), "template"), "%(uploader)s/%(title)s.%(ext)s");
}

#[test]
fn templates_and_folders_never_climb_out_through_yt_dlps_syntax() {
    // QA C588: a replacement, a default or a date format that writes `..`, and an extension that
    // isn't last
    for bad in ["%(id&..|)s\\%(id&..|)s\\x.%(ext)s", "%(nonexistent|..)s/a.%(ext)s", "%(upload_date>..)s/x.%(ext)s", "a.%(ext)s.bat", "%(title)s.%(ext)s.lnk"] {
        assert_eq!(m::text(&preset(&[("template", json!(bad))]), "template"), m::template("artist"), "{bad}");
    }
    // Bakin's own templates and the usual forms stay
    for (_, good) in m::TEMPLATES {
        assert_eq!(m::text(&preset(&[("template", json!(good))]), "template"), good);
    }
    for good in ["%(playlist_title)s\\%(playlist_index)03d - %(title)s [%(id)s].%(ext)s", "%(artist,uploader)s - %(title).100s.%(ext)s", "%(title)s"] {
        assert!(m::text(&preset(&[("template", json!(good))]), "template").starts_with(&good.replace(".%(ext)s", "")), "{good}");
    }
    for bad in ["..\\..\\AppData\\Roaming\\Microsoft\\Windows\\Start Menu\\Programs\\Startup", "Música/../../x", ".."] {
        assert_eq!(m::text(&preset(&[("folder", json!(bad))]), "folder"), "Música", "{bad}");
    }
    assert_eq!(m::text(&preset(&[("folder", json!("Música\\Rock"))]), "folder"), "Música\\Rock");
    assert_eq!(m::text(&preset(&[("folder", json!("D:\\Mi música"))]), "folder"), "D:\\Mi música", "a folder the user picked stays");
}

#[test]
fn template_caps_keep_id_and_ext() {
    let short = m::cap_template(m::template("artist"), Path::new("C:/Music"));
    assert!(short.contains("%(title).140s") && short.contains("%(uploader).50s") && short.contains("[%(id)s].%(ext)s"));
    let deep = m::cap_template(m::template("artist"), &PathBuf::from(format!("C:/{}", "x".repeat(150))));
    assert!(deep.contains("%(title).40s"));
    assert_eq!(m::cap_template("%(title).20s.%(ext)s", Path::new("C:/M")), "%(title).20s.%(ext)s");
}

#[test]
fn import_presets_from_the_script() {
    let t = tempfile::tempdir().unwrap();
    let f = t.path().join("yt-dlp-presets.json");
    let data = json!({
        "Rap": {"Description": "temas", "Config": {"OutputDir": "Hip-Hop", "Format": "m4a", "Quality": "320", "Cookies": "brave",
            "SponsorBlock": true, "OutputTemplate": "%(title)s [%(id)s].%(ext)s", "Delays": {"Min": 2, "Max": 5, "Playlist": 30},
            "ExtraOpts": {"DownloadVideo": false, "RateLimit": "1M", "PlaylistItems": ""}}},
        "VODs": {"Description": "", "Config": {"OutputDir": "Vods", "Format": "mp3", "Cookies": "file:C:\\c.txt", "ExtraOpts": {"DownloadVideo": true}}},
    });
    std::fs::write(&f, format!("\u{feff}{data}")).unwrap();
    let got = m::import_script_presets(&f).unwrap();
    let (rap, vods) = (&got[0], &got[1]);
    assert_eq!((m::text(rap, "name"), m::text(rap, "folder"), m::text(rap, "audio_format"), m::text(rap, "audio_quality")), ("Rap", "Hip-Hop", "m4a", "320"));
    assert_eq!((m::text(rap, "cookies_mode"), m::text(rap, "cookies_browser")), ("always", "brave"));
    assert_eq!(m::text(rap, "sponsorblock"), "sponsor,selfpromo,intro,outro");
    assert_eq!(m::int(rap, "playlist_delay"), 30);
    assert_eq!((m::text(vods, "mode"), m::text(vods, "cookies_source"), m::text(vods, "cookies_file")), ("video", "file", "C:\\c.txt"));
}

fn lines(p: &Path) -> Vec<String> {
    std::fs::read_to_string(p).unwrap().lines().map(str::to_string).collect()
}

#[test]
fn scan_existing_registers_ids_once() {
    let t = tempfile::tempdir().unwrap();
    let d = t.path();
    std::fs::write(d.join("Artist - Song [dQw4w9WgXcQ].mp3"), b"x").unwrap();
    std::fs::write(d.join("tagged.mp3"), b"x").unwrap();
    std::fs::write(d.join("no id.flac"), b"x").unwrap();
    std::fs::write(d.join("cover.jpg"), b"x").unwrap();
    std::fs::write(d.join("archive.txt"), "youtube AAAAAAAAAAA\n").unwrap();
    let tags = |p: &Path| (p.file_name().unwrap() == "tagged.mp3").then(|| "AAAAAAAAAAA".to_string());
    let r = archive::scan_existing(d, &tags, &|_, _| {});
    assert_eq!((r["files"].as_u64(), r["registered"].as_u64(), r["already"].as_u64(), r["no_id"].clone()), (Some(3), Some(1), Some(1), json!(["no id.flac"])));
    assert_eq!(lines(&d.join("archive.txt")), ["youtube AAAAAAAAAAA", "youtube dQw4w9WgXcQ"]);
    assert_eq!(archive::scan_existing(d, &tags, &|_, _| {})["registered"], 0);
}

#[test]
fn leftovers_and_forgetting_them() {
    let t = tempfile::tempdir().unwrap();
    let d = t.path();
    std::fs::write(d.join("Song [abcdefghijk].mp4"), b"x").unwrap();
    std::fs::write(d.join("Song [zzzzzzzzzzz].mp3"), b"x").unwrap();
    std::fs::write(d.join("archive.txt"), "youtube abcdefghijk\nyoutube zzzzzzzzzzz\n").unwrap();
    let left = archive::leftover_videos(d);
    assert_eq!(left.len(), 1);
    assert_eq!(left[0]["id"], "abcdefghijk");
    assert_eq!(archive::forget_in_archive(d, &["abcdefghijk".into()]), 1);
    assert_eq!(lines(&d.join("archive.txt")), ["youtube zzzzzzzzzzz"]);
}

#[test]
fn runner_turns_lines_into_events() {
    let events = Mutex::new(Vec::<Value>::new());
    let emit = |e: Value| events.lock().unwrap().push(e);
    let mut r = Runner::new(&emit, Cancel::new(), false, None);
    let mut seen = Seen::default();
    for line in [
        r#"[bakin-s]{"id": "a1", "title": "Tema", "n_entries": 3, "playlist_index": 1}"#,
        r#"[bakin-p]{"status": "downloading", "downloaded_bytes": 10, "total_bytes": 100, "speed": 5, "eta": 18}"#,
        r#"[bakin-pp]{"status": "started", "postprocessor": "ExtractAudio"}"#,
        r#"[bakin-d]{"id": "a1", "title": "Tema", "filepath": "C:\\M\\Tema [a1].mp3"}"#,
        "ERROR: [youtube] b2: Sign in to confirm your age. This video may be inappropriate for some users.",
        "ERROR: Could not copy Chrome cookie database. See https://github.com/yt-dlp/yt-dlp/issues/7271",
        "[youtube] a1: Downloading webpage",
    ] {
        r.line(line, &mut seen);
    }
    let ev = events.lock().unwrap();
    let kinds: Vec<&str> = ev.iter().map(|e| e["kind"].as_str().unwrap()).collect();
    assert_eq!(kinds, ["media_item", "media_progress", "media_post", "media_file", "error", "error"]);
    assert_eq!(ev[1]["total"], 100);
    assert!(ev[3]["path"].as_str().unwrap().ends_with("Tema [a1].mp3"));
    assert!(ev[4]["message"].as_str().unwrap().contains("iniciar sesión") && ev[5]["message"].as_str().unwrap().contains("ciérralo"));
    assert_eq!((seen.n_entries, seen.errors.len()), (Some(3), 2));
}

/// yt-dlp's stand-in: answers each run from `answer(with_cookies, args)` and remembers the calls.
struct Fake<F: FnMut(&[String]) -> (i32, Seen)> {
    calls: Vec<Vec<String>>,
    answer: F,
}

impl<F: FnMut(&[String]) -> (i32, Seen)> Ytdlp for Fake<F> {
    fn run(&mut self, args: &[String]) -> Result<(i32, Seen), RunError> {
        self.calls.push(args.to_vec());
        Ok((self.answer)(args))
    }
}

fn has(a: &[String], f: &str) -> bool {
    a.iter().any(|x| x == f)
}

fn seen(done: &[&str], errors: &[&str], started: &[&str]) -> Seen {
    Seen {
        done: done.iter().map(|d| json!({"id": d, "filepath": ""})).collect(),
        errors: errors.iter().map(|s| s.to_string()).collect(),
        started: started.iter().map(|s| json!(s)).collect(),
        ..Seen::default()
    }
}

fn dl(urls: &[&str], p: &Preset, root: &Path, fake: &mut dyn Ytdlp, retry: bool) -> m::MediaStats {
    let urls: Vec<String> = urls.iter().map(|s| s.to_string()).collect();
    download(&urls, p, root, root, &Tools::default(), &|_| {}, &Cancel::new(), fake, Opts { retry_on_partial: retry, ..Opts::default() }).unwrap()
}

#[test]
fn auto_cookies_retry_only_when_the_site_asks() {
    let t = tempfile::tempdir().unwrap();
    let mut fake = Fake {
        calls: vec![],
        answer: |a: &[String]| {
            if has(a, "--cookies-from-browser") {
                (0, seen(&["v"], &[], &["v"]))
            } else {
                (1, seen(&[], &["[youtube] v: Sign in to confirm your age"], &["v"]))
            }
        },
    };
    let stats = dl(&["https://youtu.be/v"], &preset(&[("cookies_mode", json!("auto"))]), t.path(), &mut fake, false);
    let calls: Vec<bool> = fake.calls.iter().map(|a| has(a, "--cookies-from-browser")).collect();
    assert_eq!(calls, [false, true]);
    assert_eq!((stats.done, stats.failed), (1, 0));
    fake.calls.clear();
    dl(&["https://youtu.be/v"], &preset(&[("cookies_mode", json!("off"))]), t.path(), &mut fake, false);
    assert_eq!(fake.calls.len(), 1); // never uses cookies when off
}

#[test]
fn locked_browser_cookies_fall_back_to_no_cookies_without_retry_storm() {
    let t = tempfile::tempdir().unwrap();
    let mut fake = Fake {
        calls: vec![],
        answer: |a: &[String]| {
            if has(a, "--cookies-from-browser") {
                (1, seen(&[], &["Could not copy Chrome cookie database. See ..."], &[]))
            } else {
                (0, seen(&["v"], &[], &["v"]))
            }
        },
    };
    let events = Mutex::new(Vec::<Value>::new());
    let urls = vec!["https://youtu.be/v".to_string()];
    let stats = download(&urls, &preset(&[("cookies_mode", json!("always"))]), t.path(), t.path(), &Tools::default(), &|e| events.lock().unwrap().push(e), &Cancel::new(), &mut fake, Opts { retry_on_partial: true, ..Opts::default() }).unwrap();
    let calls: Vec<bool> = fake.calls.iter().map(|a| has(a, "--cookies-from-browser")).collect();
    assert_eq!(calls, [true, false]);
    assert_eq!(stats.done, 1);
    assert!(events.lock().unwrap().iter().any(|e| e["message"].as_str().unwrap_or("").contains("sin cookies")));
}

#[test]
fn builtin_presets_fresh_install() {
    let t = tempfile::tempdir().unwrap();
    let s = m::load_settings(t.path());
    let ps = m::presets(&s);
    let ids: Vec<&str> = ps.iter().map(|p| m::text(p, "id")).collect();
    assert_eq!(ids, ["bimusic", "biliked", "biplaylist", "bimp3", "bivideo", "bishare"]);
    assert_eq!(s["default_preset"], "bimusic");
    let (music, liked) = (&ps[0], &ps[1]);
    assert_eq!((m::text(liked, "cookies_mode"), m::text(music, "cookies_mode")), ("always", "auto"));
    assert!(m::text(liked, "folder") == m::text(music, "folder") && m::flag(liked, "archive") && m::text(liked, "audio_format") == "opus");
    assert!(ps.iter().all(|p| m::flag(p, "builtin")));
    assert_eq!(m::load_settings(t.path())["presets"], s["presets"]); // stable, saved once
    // stamped and written like the engine does (indent 1)
    let raw = std::fs::read_to_string(m::settings_path(t.path())).unwrap();
    assert!(raw.contains("\"_v\": 1") && raw.starts_with("{\r\n \"presets\": [") || raw.starts_with("{\n \"presets\": ["), "{}", &raw[..40]);
}

#[test]
fn builtins_join_existing_installs_once_with_the_users_music_folder() {
    let t = tempfile::tempdir().unwrap();
    let mine = m::clean_preset(&m::new_preset("Música MP3", &[("id", json!("abc123")), ("audio_format", json!("opus")), ("folder", json!(r"R:\Cosas\Music")), ("cookies_mode", json!("always"))]));
    let start = json!({"presets": [mine], "default_preset": "abc123"});
    m::save_settings(t.path(), start.as_object().unwrap()).unwrap();
    let s = m::load_settings(t.path());
    let ps = m::presets(&s);
    assert_eq!(m::text(&ps[0], "id"), "abc123");
    assert_eq!(s["default_preset"], "abc123"); // theirs untouched
    let by = |id: &str, ps: &[Preset]| ps.iter().find(|p| m::text(p, "id") == id).cloned();
    assert_eq!(m::text(&by("bimusic", &ps).unwrap(), "folder"), r"R:\Cosas\Music");
    assert_eq!(m::text(&by("biliked", &ps).unwrap(), "folder"), r"R:\Cosas\Music");
    assert_eq!(m::text(&by("bivideo", &ps).unwrap(), "folder"), "Videos");
    // deleting a built-in sticks; edits stick; restore brings back only what is missing
    let mut s2 = s.clone();
    s2.insert("presets".into(), Value::Array(ps.iter().filter(|p| m::text(p, "id") != "bimp3").cloned().map(Value::Object).collect()));
    m::save_settings(t.path(), &s2).unwrap();
    let mut edited = m::load_settings(t.path());
    edited["presets"][1]["name"] = json!("Mi música");
    m::save_settings(t.path(), &edited).unwrap();
    let again = m::presets(&m::load_settings(t.path()));
    assert!(by("bimp3", &again).is_none());
    assert_eq!(m::restore_builtins(t.path()), 1);
    let fin = m::presets(&m::load_settings(t.path()));
    assert!(by("bimp3", &fin).is_some());
    assert_eq!(m::text(&by("bimusic", &fin).unwrap(), "name"), "Mi música");
}

#[test]
fn playlist_preset_numbers_and_groups_by_playlist() {
    let t = tempfile::tempdir().unwrap();
    let p = m::builtin_presets("Música").into_iter().find(|p| m::text(p, "id") == "biplaylist").unwrap();
    let a = args(&m::clean_preset(&p), "https://youtube.com/playlist?list=X", t.path(), false);
    let out = arg(&a, "--output");
    assert!(out.contains("%(playlist_title)s") && out.contains("%(playlist_index)03d") && out.contains("[%(id)s].%(ext)s"));
}

#[test]
fn youtube_blocking_stops_the_run() {
    let t = tempfile::tempdir().unwrap();
    let mut fake = Fake { calls: vec![], answer: |_: &[String]| (1, seen(&[], &["[youtube] x: Sign in to confirm you're not a bot"], &[])) };
    let stats = dl(&["https://youtu.be/a", "https://youtu.be/b"], &preset(&[("cookies_mode", json!("off")), ("playlist_delay", json!(0))]), t.path(), &mut fake, false);
    assert!(stats.blocked);
    assert_eq!(fake.calls.iter().map(|a| a.last().unwrap().as_str()).collect::<Vec<_>>(), ["https://youtu.be/a"]);
}

#[test]
fn app_bound_cookie_error_explains_cookies_txt() {
    let msg = m::friendly_error("Failed to decrypt with DPAPI. See https://github.com/yt-dlp/yt-dlp/issues/10927");
    assert!(msg.contains("cookies.txt") && msg.contains("Firefox"));
}

#[test]
fn bot_check_neither_retries_nor_spends_the_account() {
    let t = tempfile::tempdir().unwrap();
    let f = t.path().join("cookies.txt");
    std::fs::write(&f, "# Netscape HTTP Cookie File\n").unwrap();
    let mut fake = Fake { calls: vec![], answer: |_: &[String]| (1, seen(&[], &["[youtube] x: Sign in to confirm you're not a bot. Use --cookies"], &["x"])) };
    let p = preset(&[("cookies_mode", json!("auto")), ("cookies_source", json!("file")), ("cookies_file", json!(f.display().to_string()))]);
    let stats = dl(&["https://youtu.be/x", "https://youtu.be/y"], &p, t.path(), &mut fake, true);
    let calls: Vec<bool> = fake.calls.iter().map(|a| has(a, "--cookies") || has(a, "--cookies-from-browser")).collect();
    assert_eq!(calls, [false]); // one try, no cookies, stop
    assert!(stats.blocked);
}

#[test]
fn age_gate_still_uses_cookies_in_auto_mode() {
    let t = tempfile::tempdir().unwrap();
    let f = t.path().join("cookies.txt");
    std::fs::write(&f, "# Netscape HTTP Cookie File\n").unwrap();
    let mut fake = Fake {
        calls: vec![],
        answer: |a: &[String]| {
            if has(a, "--cookies") {
                (0, seen(&["x"], &[], &["x"]))
            } else {
                (1, seen(&[], &["[youtube] x: Sign in to confirm your age. This video may be inappropriate"], &["x"]))
            }
        },
    };
    let p = preset(&[("cookies_mode", json!("auto")), ("cookies_source", json!("file")), ("cookies_file", json!(f.display().to_string()))]);
    let stats = dl(&["https://youtu.be/x"], &p, t.path(), &mut fake, false);
    assert!(has(fake.calls.last().unwrap(), "--cookies"));
    assert!(stats.done == 1 && !stats.blocked);
}

fn classify(info: Value, url: &str) -> String {
    m::classify_media(&info, url)["kind"].as_str().unwrap().to_string()
}

#[test]
fn classify_music_or_video() {
    let v = json!([{"vcodec": "avc1", "acodec": "none", "height": 1080}, {"vcodec": "none", "acodec": "opus", "abr": 130}]);
    let a = json!([{"vcodec": "none", "acodec": "opus", "abr": 160}]);
    let cases = [
        (json!({"extractor_key": "Soundcloud", "formats": a}), "https://soundcloud.com/a/b", "audio"),
        (json!({"extractor_key": "Bandcamp", "formats": a}), "https://artist.bandcamp.com/track/x", "audio"),
        (json!({"extractor_key": "Youtube", "formats": v}), "https://music.youtube.com/watch?v=abcdefghijk", "audio"),
        (json!({"extractor_key": "Youtube", "formats": v, "webpage_url": "https://www.youtube.com/watch?v=abcdefghijk"}), "https://music.youtube.com/watch?v=abcdefghijk", "audio"),
        (json!({"extractor_key": "Youtube", "formats": v, "track": "Song", "artist": "Band"}), "https://www.youtube.com/watch?v=abcdefghijk", "audio"),
        (json!({"extractor_key": "Youtube", "formats": v, "categories": ["Music"]}), "https://youtu.be/abcdefghijk", "audio"),
        (json!({"extractor_key": "Generic", "formats": a}), "https://example.com/podcast.mp3", "audio"),
        (json!({"extractor_key": "Youtube", "formats": v, "categories": ["Gaming"]}), "https://www.youtube.com/watch?v=abcdefghijk", "video"),
        (json!({"extractor_key": "Twitch", "formats": v}), "https://www.twitch.tv/videos/1", "video"),
        (json!({"extractor_key": "YoutubeTab", "entries": [{"ie_key": "Youtube"}]}), "https://www.youtube.com/playlist?list=PLx", "unknown"),
        (json!({"extractor_key": "SoundcloudSet", "entries": [{"ie_key": "Soundcloud"}]}), "https://soundcloud.com/a/sets/b", "audio"),
    ];
    for (info, url, kind) in cases {
        assert_eq!(classify(info.clone(), url), kind, "{info} {url}");
    }
}

#[test]
fn site_of() {
    assert_eq!(m::site_of("https://www.youtube.com/watch?v=x"), "youtube.com");
    assert_eq!(m::site_of("https://m.youtube.com/watch?v=x"), "youtube.com");
    assert_eq!(m::site_of("https://music.youtube.com/watch?v=x"), "music.youtube.com");
    assert_eq!(m::site_of("nope"), "");
}

#[test]
fn suggested_preset_follows_what_was_detected_then_the_users_choice() {
    let t = tempfile::tempdir().unwrap();
    let mut s = m::load_settings(t.path());
    let video = m::suggest_preset(&s, "https://www.youtube.com/watch?v=x", &json!({"kind": "video", "why": "tiene video"}));
    let music = m::suggest_preset(&s, "https://soundcloud.com/a/b", &json!({"kind": "audio", "why": "x"}));
    let mode = |id: &Value| m::preset_by_id(&s, id.as_str().unwrap()).map(|p| m::text(&p, "mode").to_string()).unwrap();
    assert_eq!(mode(&video["preset"]), "video");
    assert_eq!(mode(&music["preset"]), "audio");
    assert!(m::suggest_preset(&s, "https://www.youtube.com/playlist?list=PL", &json!({"kind": "unknown"}))["preset"].is_null());
    s.insert("site_prefs".into(), json!({"youtube.com": music["preset"]}));
    let again = m::suggest_preset(&s, "https://www.youtube.com/watch?v=y", &json!({"kind": "video"}));
    assert_eq!(again["preset"], music["preset"]);
    assert!(again["why"].as_str().unwrap().contains("youtube.com"));
}

#[test]
fn friendly_errors_for_disk_network_and_gone() {
    let full = m::friendly_error("ERROR: unable to write data: [Errno 28] No space left on device");
    assert!(full.starts_with("No queda espacio en el disco") && full.contains("Errno 28"));
    assert!(m::friendly_error("OSError: [WinError 112] There is not enough space on the disk").starts_with("No queda espacio"));
    assert!(m::friendly_error("ERROR: Unable to download webpage: <urlopen error [Errno 11001] getaddrinfo failed>").starts_with("No hay conexión a internet"));
    assert!(m::friendly_error("ERROR: [youtube] abc: Private video. Sign in if you've been granted access").starts_with("El video es privado"));
    assert!(m::friendly_error("ERROR: [youtube] abc: Video unavailable").starts_with("El video es privado"));
    assert_eq!(m::friendly_error("something else"), "something else");
}

#[test]
fn spotify_links_never_go_to_ytdlp_and_drm_is_explained() {
    for url in ["https://open.spotify.com/playlist/4QcQTjpSGkoznLFbreOfWI?si=x", "spotify:track:abc"] {
        assert!(m::is_spotify(url));
    }
    assert!(!m::is_spotify("https://www.youtube.com/watch?v=x"));
    let msg = m::friendly_error("ERROR: [DRM] The requested site is known to use DRM protection. It will NOT be supported.");
    assert!(msg.contains("DRM") && msg.contains("YouTube Music") && !msg.contains("NOT be supported"));
}

#[test]
fn hostile_name_guard_only_for_text_fields() {
    // test_hostile_names.py::test_bakin_asks_yt_dlp_for_windows_safe_names (the yt-dlp half runs
    // in pytest against these very arguments: tests/test_mediadl_rust.py)
    let t = tempfile::tempdir().unwrap();
    let a = args(&preset(&[("template", json!(m::template("artist")))]), "https://example.com/v", t.path(), false);
    assert!(has(&a, "--windows-filenames"));
    assert_eq!(arg(&a, "--replace-in-metadata"), "title,uploader");
    assert!(m::safe_name_args(&["%(playlist_index)03d [%(id)s].%(ext)s"]).is_empty());
}

#[test]
fn summarize_a_video_and_a_list() {
    let v = m::run::summarize(
        &json!({"id": "abcdefghijk", "title": "T", "channel": "C", "duration": 61, "formats": [
            {"vcodec": "avc1", "acodec": "none", "height": 1080}, {"vcodec": "none", "acodec": "opus.1", "abr": 130.5}],
            "chapters": [{"title": "a", "start_time": 0, "end_time": 30}], "subtitles": {"es": [], "en": []}}),
        "https://youtu.be/abcdefghijk",
    );
    assert_eq!((v["type"].as_str(), v["uploader"].as_str(), v["max_height"].as_i64(), v["audio"].as_str()), (Some("video"), Some("C"), Some(1080), Some("opus 130 kbps")));
    assert_eq!(v["subtitles"], json!(["en", "es"]));
    let l = m::run::summarize(&json!({"title": "L", "entries": [{"id": "abcdefghijk", "title": "a"}, {"id": "x2", "ie_key": "Soundcloud"}]}), "https://x");
    assert_eq!((l["type"].as_str(), l["count"].as_u64()), (Some("playlist"), Some(2)));
    assert_eq!(l["entries"][0]["thumb"], "https://i.ytimg.com/vi/abcdefghijk/mqdefault.jpg");
    assert_eq!(l["entries"][1]["thumb"], "");
}

#[test]
fn media_folder_is_a_library_collection() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path().join("dl");
    let p = preset(&[("folder", json!("Música"))]);
    m::mark_folder(&m::destination(&p, &root), &p).unwrap();
    let d = root.join("Música");
    std::fs::write(d.join("Tema [abcdefghijk].mp3"), b"x").unwrap();
    std::fs::write(d.join("Tema [abcdefghijk].webm.part"), b"x").unwrap();
    std::fs::write(d.join("archive.txt"), "youtube abcdefghijk\n").unwrap();
    let cols = bakin_core::index::collections(&root, &t.path().join("data"));
    assert_eq!(cols.len(), 1);
    assert_eq!((cols[0].id.as_str(), cols[0].kind), ("md:Música", bakin_core::index::ColKind::Media));
}

/// QA C950–C952 (a friend's report): a song link that carries YouTube's auto radio started the
/// whole endless mix. Every RD variant and `start_radio=1` is only its song; a real playlist stays a
/// playlist; a video inside one is the song unless the whole list was chosen; nothing passes the cap.
#[test]
fn a_radio_link_is_only_its_song_and_nothing_runs_unbounded() {
    let radios = [
        "https://www.youtube.com/watch?v=dQw4w9WgXcQ&list=RDdQw4w9WgXcQ&start_radio=1",
        "https://www.youtube.com/watch?v=dQw4w9WgXcQ&list=RDMMdQw4w9WgXcQ&index=2",
        "https://music.youtube.com/watch?v=dQw4w9WgXcQ&list=RDAMVMdQw4w9WgXcQ",
        "https://www.youtube.com/watch?v=dQw4w9WgXcQ&list=RDCLAK5uy_kmPRjHDECIcuVwnKsx2Ng7fyNgFKWNJFs",
        "https://www.youtube.com/watch?v=dQw4w9WgXcQ&list=RDEMhe4ZqZ8wDnmRkdyiOJ6Z7w",
        "https://www.youtube.com/watch?v=dQw4w9WgXcQ&list=RDQMgEzdN5RuCXE",
        "https://m.youtube.com/watch?v=dQw4w9WgXcQ&start_radio=1",
        "https://youtu.be/dQw4w9WgXcQ?list=RDdQw4w9WgXcQ",
    ];
    let t = tempfile::tempdir().unwrap();
    let p = preset(&[]);
    for url in radios {
        assert_eq!(m::link_kind(url), "radio", "{url}");
        let song = m::link_for(url, true); // even «the whole list» never takes a radio
        assert!(!song.contains("list=") && !song.contains("start_radio") && !song.contains("index="), "{url} → {song}");
        assert!(song.contains("dQw4w9WgXcQ"), "{song}");
        let a = args(&p, url, t.path(), false);
        assert!(a.contains(&"--no-playlist".to_string()), "{url}: {a:?}");
        assert_eq!(a.last().unwrap(), &m::without_list(url), "{url}");
    }
    assert_eq!(m::without_list("https://www.youtube.com/watch?v=abcdefghijk&list=RDabcdefghijk&t=42#c"), "https://www.youtube.com/watch?v=abcdefghijk&t=42#c");
    assert_eq!(m::without_list("https://youtu.be/abcdefghijk?list=RDabcdefghijk"), "https://youtu.be/abcdefghijk");
    // a real playlist page stays a playlist, capped
    for url in ["https://www.youtube.com/playlist?list=PLx0sYbCqOb8TBPRdmBHs5Iftvv9TPboYG", "https://music.youtube.com/playlist?list=OLAK5uy_nMr9h2VlS-2PULNz3M3XVXQj_P3C2bqaY"] {
        assert_eq!(m::link_kind(url), "", "{url}");
        assert_eq!(m::link_for(url, false), url);
        let a = args(&p, url, t.path(), false);
        assert!(!a.contains(&"--no-playlist".to_string()));
        assert_eq!(arg(&a, "--playlist-end"), "500", "never more than the cap without asking");
    }
    // a video inside a real playlist: the song unless the whole list was chosen
    let mixed = "https://www.youtube.com/watch?v=dQw4w9WgXcQ&list=PLx0sYbCqOb8TBPRdmBHs5Iftvv9TPboYG&index=3";
    assert_eq!(m::link_kind(mixed), "mixed");
    assert_eq!(m::link_for(mixed, false), "https://www.youtube.com/watch?v=dQw4w9WgXcQ");
    assert_eq!(m::link_for(mixed, true), mixed);
    // asked for all of a big list, or some of it: no cap
    let all = args(&preset(&[]).into_iter().chain([("_all_items".to_string(), json!(true))]).collect(), mixed, t.path(), false);
    assert!(!all.contains(&"--playlist-end".to_string()));
    assert!(!args(&preset(&[("playlist_items", json!("1:10"))]), mixed, t.path(), false).contains(&"--playlist-end".to_string()));
    // other sites and a plain video are left alone
    for url in ["https://youtu.be/dQw4w9WgXcQ", "https://soundcloud.com/a/sets/b?list=RDx", "https://www.youtube.com/@canal"] {
        assert_eq!(m::link_kind(url), "", "{url}");
        assert_eq!(m::link_for(url, false), url);
    }
}
