//! tests/test_loudness.py, ported (PLAN-1.0 D8): ffmpeg's ebur128 summary, the gains, the scan
//! (unchanged files skipped, saves every ten, cancel), and a real measurement when ffmpeg is there.

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};

use bakin_core::music::loudness as l;
use serde_json::{json, Map, Value};

const SONG: &str = "Input #0, mp3, from 'song.mp3':
  Duration: 00:03:21.45, start: 0.025057, bitrate: 320 kb/s
  Stream #0:0: Audio: mp3 (mp3float), 44100 Hz, stereo, fltp, 320 kb/s
Stream mapping:
  Stream #0:0 -> #0:0 (mp3 (mp3float) -> pcm_s16le (native))
Output #0, null, to 'pipe:':
  Stream #0:0: Audio: pcm_s16le, 44100 Hz, stereo, s16, 1411 kb/s
[Parsed_ebur128_0 @ 000001ac9dc48300] Summary:

  Integrated loudness:
    I:         -14.2 LUFS
    Threshold: -24.4 LUFS

  Loudness range:
    LRA:         6.3 LU
    Threshold: -34.5 LUFS
    LRA low:   -18.9 LUFS
    LRA high:  -12.6 LUFS

  True peak:
    Peak:       -0.3 dBFS
[out#0/null @ 000001ac9db82b80] video:0KiB audio:34675KiB subtitle:0KiB other streams:0KiB global headers:0KiB muxing overhead: unknown
size=N/A time=00:03:21.42 bitrate=N/A speed= 412x elapsed=0:00:00.49
";

const LOUD: &str = "[mp3float @ 0000020a] Header missing
[Parsed_ebur128_0 @ 0000020b5c1a7e40] Summary:

  Integrated loudness:
    I:          -6.8 LUFS
    Threshold: -16.9 LUFS

  Loudness range:
    LRA:         2.1 LU
    Threshold: -26.9 LUFS
    LRA low:    -8.0 LUFS
    LRA high:   -5.9 LUFS

  True peak:
    Peak:        1.4 dBFS
";

const SILENT: &str = "[Parsed_ebur128_0 @ 00000281b0534f00] Summary:

  Integrated loudness:
    I:         -70.0 LUFS
    Threshold:   0.0 LUFS

  Loudness range:
    LRA:         0.0 LU
    Threshold:   0.0 LUFS
    LRA low:     0.0 LUFS
    LRA high:    0.0 LUFS

  True peak:
    Peak:       -inf dBFS
";

fn obj(v: Value) -> Map<String, Value> {
    v.as_object().unwrap().clone()
}

#[test]
fn parse_summary() {
    assert_eq!(l::parse(SONG), Some(obj(json!({"lufs": -14.2, "peak_db": -0.3, "lra": 6.3}))));
    assert_eq!(l::parse(LOUD), Some(obj(json!({"lufs": -6.8, "peak_db": 1.4, "lra": 2.1}))));
    assert_eq!(l::parse(SILENT), Some(obj(json!({"lufs": -70.0, "peak_db": l::MIN_PEAK, "lra": 0.0}))));
}

#[test]
fn parse_without_summary() {
    assert_eq!(l::parse(""), None);
    assert_eq!(l::parse("song.mp3: Invalid data found when processing input\n"), None);
    assert_eq!(l::parse(SONG.split("  True peak:").next().unwrap()), None);
}

fn gain(v: Value) -> f64 {
    l::gain_db(&v, "track", 0.0, None, l::TARGET)
}

#[test]
fn gain_target_preamp_and_peak_limit() {
    assert_eq!(gain(json!({"lufs": -14.2, "peak_db": -6.0})), -3.8);
    assert_eq!(l::gain_db(&json!({"lufs": -14.2, "peak_db": -6.0}), "track", 2.0, None, l::TARGET), -1.8);
    assert_eq!(l::gain_db(&json!({"lufs": -14.2, "peak_db": -6.0}), "track", 0.0, None, -14.0), 0.2);
    assert_eq!(gain(json!({"lufs": -26.0, "peak_db": -4.0})), 3.0); // the peak only leaves room for +3
    assert_eq!(gain(json!({"lufs": -6.8, "peak_db": 1.4})), -11.2);
    assert_eq!(gain(json!({"lufs": -17.0, "peak_db": 0.5})), -1.5);
    assert_eq!(gain(json!({})), 0.0);
    assert_eq!(gain(json!({"peak_db": -3})), 0.0);
}

#[test]
fn gain_album_mode() {
    let e = json!({"lufs": -10.0, "peak_db": -20.0});
    assert_eq!(l::gain_db(&e, "album", 0.0, Some(-12.0), l::TARGET), -6.0);
    assert_eq!(l::gain_db(&e, "album", 0.0, None, l::TARGET), -8.0); // no album loudness: track
    assert_eq!(l::gain_db(&e, "track", 0.0, Some(-12.0), l::TARGET), -8.0);
}

#[test]
fn album_loudness_energy_average_ignores_silence() {
    let (a, b) = (json!({"lufs": -10.0}), json!({"lufs": -10.0}));
    assert!((l::album_loudness(&[&a, &b]).unwrap() + 10.0).abs() < 1e-9);
    let expected = 10.0 * ((10f64.powf(-1.0) + 10f64.powf(-2.0)) / 2.0).log10();
    let (x, y, z, w) = (json!({"lufs": -10.0}), json!({"lufs": -20.0}), json!({"lufs": -70.0}), json!({}));
    let got = l::album_loudness(&[&x, &y, &z, &w]).unwrap();
    assert!((got - expected).abs() < 1e-9 && got > -15.0);
    assert_eq!(l::album_loudness(&[&z]), None);
    assert_eq!(l::album_loudness(&[]), None);
}

#[test]
fn gains_for_track_and_album() {
    let data = obj(json!({"a": {"lufs": -10.0, "peak_db": -20.0}, "b": {"lufs": -20.0, "peak_db": -20.0},
        "c": {"lufs": -14.0, "peak_db": -20.0}, "d": {"lufs": -12.0, "peak_db": -20.0}}));
    let items: Vec<Value> = vec![
        json!({"id": "a", "album": "Disco", "artist": "Ana feat. Beto"}),
        json!({"id": "b", "album": "DISCO", "artist": "ana"}),
        json!({"id": "c", "album": "", "artist": "Ana"}),
        json!({"id": "d", "album": "Disco", "artist": "Otro"}),
        json!({"id": "e", "album": "Disco", "artist": "Ana"}),
    ];
    assert_eq!(l::gains_for(&items, "track", 0.0, &data), obj(json!({"a": -8.0, "b": 2.0, "c": -4.0, "d": -6.0})));
    let album = l::gains_for(&items, "album", 1.0, &data);
    let alb = l::album_loudness(&[&data["a"], &data["b"]]).unwrap();
    let want = ((-18.0 - alb + 1.0) * 100.0).round() / 100.0;
    assert_eq!((album["a"].as_f64(), album["b"].as_f64()), (Some(want), Some(want)));
    assert_eq!(album["c"], -3.0); // no album: track mode
    assert_eq!(album["d"], -5.0); // another artist: its own album
    assert!(!album.contains_key("e"));
}

fn items(n: usize) -> Vec<Value> {
    (0..n).map(|i| json!({"id": format!("id{i}"), "path": format!("C:/m/{i}.mp3"), "size": 100 + i, "mtime": 1000 + i, "album": "", "artist": ""})).collect()
}

fn name(p: &Path) -> String {
    p.file_name().unwrap().to_string_lossy().into_owned()
}

#[test]
fn scan_skips_unchanged_and_remeasures_changed() {
    let t = tempfile::tempdir().unwrap();
    let calls = RefCell::new(Vec::<String>::new());
    let fake = |p: &Path| {
        calls.borrow_mut().push(name(p));
        Some(obj(json!({"lufs": -12.345, "peak_db": -1.0})))
    };
    let mut its = items(3);
    let progress = RefCell::new(Vec::new());
    let r = l::scan(t.path(), &its, &|| false, &fake, &|d, n| progress.borrow_mut().push((d, n)), false);
    assert_eq!(r, l::ScanResult { measured: 3, skipped: 0, failed: 0 });
    assert_eq!((progress.borrow()[0], *progress.borrow().last().unwrap()), ((0, 3), (3, 3)));
    assert_eq!(l::load(t.path())["id0"], json!({"lufs": -12.35, "peak_db": -1.0, "size": 100, "mtime": 1000}));
    calls.borrow_mut().clear();
    assert_eq!(l::scan(t.path(), &its, &|| false, &fake, &|_, _| {}, false), l::ScanResult { measured: 0, skipped: 3, failed: 0 });
    assert!(calls.borrow().is_empty());
    its[1]["size"] = json!(999);
    its[2]["mtime"] = json!(5);
    assert_eq!(l::scan(t.path(), &its, &|| false, &fake, &|_, _| {}, false), l::ScanResult { measured: 2, skipped: 1, failed: 0 });
    assert_eq!(*calls.borrow(), ["1.mp3", "2.mp3"]);
    assert_eq!(l::load(t.path())["id1"]["size"], 999);
}

#[test]
fn scan_failures_and_prune() {
    let t = tempfile::tempdir().unwrap();
    let fake = |p: &Path| if name(p).contains('1') { None } else { Some(obj(json!({"lufs": -9.0, "peak_db": 0.0}))) };
    let its = items(3);
    assert_eq!(l::scan(t.path(), &its, &|| false, &fake, &|_, _| {}, false), l::ScanResult { measured: 2, skipped: 0, failed: 1 });
    let keys = |t: &Path| l::load(t).keys().cloned().collect::<Vec<_>>();
    assert_eq!(keys(t.path()), ["id0", "id2"]);
    l::scan(t.path(), &its[..1], &|| false, &fake, &|_, _| {}, false); // gone from the library: kept unless prune
    assert_eq!(keys(t.path()), ["id0", "id2"]);
    l::scan(t.path(), &its[..1], &|| false, &fake, &|_, _| {}, true);
    assert_eq!(keys(t.path()), ["id0"]);
}

#[test]
fn scan_saves_every_ten() {
    let t = tempfile::tempdir().unwrap();
    let saved_at = RefCell::new(Vec::new());
    let n = Cell::new(0);
    let dir = t.path().to_path_buf();
    // what's on disk when each file is measured: 10 after the 10th, 20 after the 20th
    let fake = |_: &Path| {
        let on_disk = l::load(&dir).len();
        if saved_at.borrow().last() != Some(&on_disk) && on_disk > 0 {
            saved_at.borrow_mut().push(on_disk);
        }
        n.set(n.get() + 1);
        Some(obj(json!({"lufs": -9.0, "peak_db": 0.0})))
    };
    l::scan(t.path(), &items(25), &|| false, &fake, &|_, _| {}, false);
    saved_at.borrow_mut().push(l::load(t.path()).len());
    assert_eq!(*saved_at.borrow(), [10, 20, 25]);
}

#[test]
fn scan_cancel_stops_between_files() {
    let t = tempfile::tempdir().unwrap();
    let calls = Cell::new(0);
    let cancel = Cell::new(false);
    let fake = |_: &Path| {
        calls.set(calls.get() + 1);
        if calls.get() == 2 {
            cancel.set(true);
        }
        Some(obj(json!({"lufs": -9.0, "peak_db": 0.0})))
    };
    let r = l::scan(t.path(), &items(5), &|| cancel.get(), &fake, &|_, _| {}, false);
    assert_eq!(calls.get(), 2);
    assert_eq!(r.measured, 1); // the one cancelled midway isn't counted
    assert_eq!(l::load(t.path()).keys().cloned().collect::<Vec<_>>(), ["id0"]);
    let ok = |_: &Path| Some(obj(json!({"lufs": -9.0, "peak_db": 0.0})));
    assert_eq!(l::scan(t.path(), &items(5), &|| false, &ok, &|_, _| {}, false).skipped, 1);
}

#[test]
fn gains_for_reads_the_saved_file() {
    let t = tempfile::tempdir().unwrap();
    let f = t.path().join("music").join("loudness.json");
    std::fs::create_dir_all(f.parent().unwrap()).unwrap();
    std::fs::write(&f, r#"{"a": {"lufs": -18.0, "peak_db": -5.0, "size": 1, "mtime": 1}}"#).unwrap();
    assert_eq!(l::gains_for(&[json!({"id": "a"})], "track", 0.5, &l::load(t.path())), obj(json!({"a": 0.5})));
}

fn real_ffmpeg() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("BAKIN_TEST_FFMPEG").map(PathBuf::from).filter(|p| p.is_file()) {
        return Some(p);
    }
    let p = PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("BakinData").join("tools").join("ffmpeg").join("ffmpeg.exe");
    p.is_file().then_some(p).or_else(|| bakin_core::tools::which("ffmpeg.exe"))
}

#[test]
fn measure_without_ffmpeg_and_a_real_sine() {
    let t = tempfile::tempdir().unwrap();
    assert!(l::measure(None, &t.path().join("x.mp3"), None).is_none());
    let Some(ff) = real_ffmpeg() else { return };
    let wav = t.path().join("sine.wav");
    let gen = |args: &[&str], out: &Path| {
        let mut c = bakin_core::tools::command(&ff);
        c.args(["-nostdin", "-hide_banner", "-loglevel", "error", "-f", "lavfi", "-i"]).args(args).arg(out);
        assert_eq!(bakin_core::tools::run_capture(c, std::time::Duration::from_secs(60), None).unwrap().code, Some(0));
    };
    gen(&["sine=f=1000:d=3,volume=0.5"], &wav);
    let r = l::measure(Some(&ff), &wav, None).expect("measured");
    // what ffmpeg itself says about it, the reference
    let mut c = bakin_core::tools::command(&ff);
    c.args(["-nostdin", "-hide_banner", "-nostats", "-i"]).arg(&wav).args(["-af", "ebur128", "-f", "null", "-"]);
    let cap = bakin_core::tools::run_capture(c, std::time::Duration::from_secs(60), None).unwrap();
    let text = String::from_utf8_lossy(&cap.stderr);
    let expected: f64 = text.lines().filter_map(|x| x.trim().strip_prefix("I:")).filter_map(|x| x.trim().strip_suffix("LUFS")).filter_map(|x| x.trim().parse().ok()).last().unwrap();
    let lufs = r["lufs"].as_f64().unwrap();
    assert!((lufs - expected).abs() <= 1.0, "{lufs} vs {expected}");
    assert!(r["peak_db"].as_f64().unwrap() < 0.0);
    let long = t.path().join("long.wav");
    gen(&["sine=f=440:d=120"], &long);
    let cancel = bakin_core::job::Cancel::new();
    cancel.set(); // cancelled before it finishes: killed, nothing returned
    assert!(l::measure(Some(&ff), &long, Some(&cancel)).is_none());
    assert!(l::measure(Some(&ff), &t.path().join("missing.mp3"), None).is_none());
}
