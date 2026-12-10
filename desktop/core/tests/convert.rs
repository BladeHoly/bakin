//! tests/test_convert.py, ported (PLAN-1.0 D8): pictures with `image` (and ffmpeg for WebP/AVIF),
//! audio and video with the real ffmpeg when there is one (`BAKIN_TEST_FFMPEG`, or the one Bakin
//! installed, run read-only as the Python tests do), never overwriting, cancel leaves nothing.

use std::path::{Path, PathBuf};

use bakin_core::convert::{self as c, Opts};
use bakin_core::job::Cancel;
use bakin_core::tools::Tools;
use serde_json::{json, Value};

fn real_ffmpeg() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("BAKIN_TEST_FFMPEG").map(PathBuf::from).filter(|p| p.is_file()) {
        return Some(p);
    }
    let p = PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("BakinData").join("tools").join("ffmpeg").join("ffmpeg.exe");
    p.is_file().then_some(p).or_else(|| bakin_core::tools::which("ffmpeg.exe"))
}

fn tools() -> Tools {
    let ff = real_ffmpeg();
    Tools { ffprobe: ff.as_ref().map(|f| f.with_file_name("ffprobe.exe")).filter(|p| p.is_file()), ffmpeg: ff, ..Tools::default() }
}

fn opts(v: Value) -> Opts {
    let mut o = json!({"target": "png"});
    for (k, x) in v.as_object().unwrap() {
        o[k] = x.clone();
    }
    c::clean_options(&o).unwrap()
}

fn run(files: &[&Path], o: &Opts, t: &Tools) -> (c::Stats, Vec<Value>) {
    let ev = std::sync::Mutex::new(Vec::new());
    let files: Vec<PathBuf> = files.iter().map(|p| p.to_path_buf()).collect();
    let s = c::convert_files(&files, o, t, &|e| ev.lock().unwrap().push(e), &Cancel::new());
    (s, ev.into_inner().unwrap())
}

#[test]
fn image_to_each_format_keeps_original_and_never_overwrites() {
    let t = tempfile::tempdir().unwrap();
    let src = t.path().join("foto.png");
    image::RgbaImage::from_pixel(400, 300, image::Rgba([200, 30, 90, 128])).save(&src).unwrap();
    let original = std::fs::read(&src).unwrap();
    std::fs::write(t.path().join("foto.jpg"), b"already here").unwrap();
    let (stats, _) = run(&[&src], &opts(json!({"target": "jpg", "quality": 85})), &Tools::default());
    assert_eq!(stats.done, 1);
    assert_eq!(Path::new(&stats.outputs[0]).file_name().unwrap(), "foto (1).jpg");
    assert_eq!(std::fs::read(t.path().join("foto.jpg")).unwrap(), b"already here");
    assert_eq!(std::fs::read(&src).unwrap(), original);
    let out = image::ImageReader::open(&stats.outputs[0]).unwrap().with_guessed_format().unwrap();
    assert_eq!(out.format(), Some(image::ImageFormat::Jpeg));
    let im = out.decode().unwrap();
    assert_eq!((im.width(), im.height(), im.color()), (400, 300, image::ColorType::Rgb8));
    if tools().ffmpeg.is_some() {
        for (target, magic) in [("webp", &b"WEBP"[..]), ("avif", &b"ftypavif"[..])] {
            let (st, ev) = run(&[&src], &opts(json!({"target": target})), &tools());
            assert_eq!(st.done, 1, "{target}: {ev:?}");
            let bytes = std::fs::read(&st.outputs[0]).unwrap();
            assert!(bytes.windows(magic.len()).any(|w| w == magic), "{target}");
        }
    }
    let left: Vec<String> = std::fs::read_dir(t.path()).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| n.contains("bakin-tmp") || n.contains("bakin-src")).collect();
    assert!(left.is_empty(), "{left:?}");
}

/// A JPEG with an EXIF orientation (APP1 written by hand: `image` doesn't write EXIF).
fn jpeg_with_orientation(path: &Path, w: u32, h: u32, orientation: u16) {
    let mut jpg = Vec::new();
    image::RgbImage::from_pixel(w, h, image::Rgb([10, 120, 200])).write_to(&mut std::io::Cursor::new(&mut jpg), image::ImageFormat::Jpeg).unwrap();
    let mut tiff = b"II*\0\x08\0\0\0".to_vec();
    tiff.extend_from_slice(&1u16.to_le_bytes()); // one entry
    tiff.extend_from_slice(&0x0112u16.to_le_bytes());
    tiff.extend_from_slice(&3u16.to_le_bytes()); // SHORT
    tiff.extend_from_slice(&1u32.to_le_bytes());
    tiff.extend_from_slice(&orientation.to_le_bytes());
    tiff.extend_from_slice(&[0, 0]);
    tiff.extend_from_slice(&0u32.to_le_bytes()); // no next IFD
    let mut app1 = b"Exif\0\0".to_vec();
    app1.extend(tiff);
    let mut out = jpg[..2].to_vec(); // SOI
    out.extend_from_slice(&[0xFF, 0xE1]);
    out.extend_from_slice(&((app1.len() + 2) as u16).to_be_bytes());
    out.extend(app1);
    out.extend_from_slice(&jpg[2..]);
    std::fs::write(path, out).unwrap();
}

#[test]
fn image_resize_and_exif_rotation_baked_in() {
    let t = tempfile::tempdir().unwrap();
    let src = t.path().join("rot.jpg");
    jpeg_with_orientation(&src, 800, 400, 6); // rotate 90° on display
    let (stats, ev) = run(&[&src], &opts(json!({"target": "png", "max_size": 200})), &Tools::default());
    assert_eq!(stats.done, 1, "{ev:?}");
    let im = image::open(&stats.outputs[0]).unwrap();
    assert_eq!((im.width(), im.height()), (100, 200)); // rotated, then fit in 200
}

#[test]
fn wrong_pairs_are_refused_per_file() {
    let t = tempfile::tempdir().unwrap();
    let img = t.path().join("a.png");
    image::RgbImage::new(10, 10).save(&img).unwrap();
    let song = t.path().join("s.mp3");
    std::fs::write(&song, b"x").unwrap();
    assert!(c::can_convert(&img, "mp3").is_some() && c::can_convert(&song, "png").is_some());
    assert_eq!(c::can_convert(&img, "png").as_deref(), Some("a.png ya es PNG"));
    assert_eq!(c::can_convert(&t.path().join("v.mp4"), "mp3"), None); // audio out of a video is fine
    let (stats, events) = run(&[&img, &song], &opts(json!({"target": "jpg"})), &Tools::default());
    assert_eq!((stats.done, stats.failed), (1, 1));
    let states: Vec<&str> = events.iter().map(|e| e["status"].as_str().unwrap()).filter(|s| *s != "working").collect();
    assert_eq!(states, ["done", "error"]);
}

#[test]
fn bad_options_rejected() {
    assert!(c::clean_options(&json!({"target": "exe"})).is_err());
    let o = c::clean_options(&json!({"target": "mp3", "audio_quality": "999", "quality": 500, "video_quality": "x"})).unwrap();
    assert_eq!((o.audio_quality.as_str(), o.quality, o.video_quality.as_str()), ("0", 100, "high"));
}

fn at<'a>(a: &'a [String], f: &str) -> &'a str {
    &a[a.iter().position(|x| x == f).unwrap() + 1]
}

#[test]
fn ffmpeg_args_shapes() {
    let a = c::ffmpeg_args(Path::new("in.flac"), Path::new("out.mp3"), &c::clean_options(&json!({"target": "mp3"})).unwrap());
    assert!(at(&a, "-c:a") == "libmp3lame" && a.iter().any(|x| x == "-q:a") && a.iter().any(|x| x == "attached_pic"));
    let a = c::ffmpeg_args(Path::new("in.mp4"), Path::new("out.opus"), &c::clean_options(&json!({"target": "opus", "audio_quality": "128"})).unwrap());
    assert!(a.iter().any(|x| x == "-vn") && at(&a, "-b:a") == "128k");
    let a = c::ffmpeg_args(Path::new("in.mp4"), Path::new("out.mkv"), &c::clean_options(&json!({"target": "mkv"})).unwrap());
    assert_eq!(at(&a, "-c"), "copy"); // container change only
    let a = c::ffmpeg_args(Path::new("in.mkv"), Path::new("out.mp4"), &c::clean_options(&json!({"target": "mp4", "video_max_height": 720})).unwrap());
    assert!(a.iter().any(|x| x == "libx264") && a.iter().any(|x| x == "scale=-2:'min(720,ih)'"));
    assert!(at(&a, "-i") == "in.mkv" && a.last().unwrap() == "out.mp4");
}

fn make(ff: &Path, args: &[&str], dest: &Path) -> PathBuf {
    let mut cmd = bakin_core::tools::command(ff);
    cmd.args(["-hide_banner", "-loglevel", "error", "-y"]).args(args).arg(dest);
    let cap = bakin_core::tools::run_capture(cmd, std::time::Duration::from_secs(120), None).unwrap();
    assert_eq!(cap.code, Some(0), "{}", String::from_utf8_lossy(&cap.stderr));
    dest.to_path_buf()
}

fn probe(t: &Tools, file: &str, entries: &str) -> String {
    bakin_core::tools::run_quick(t.ffprobe.as_ref().unwrap(), &["-v", "quiet", "-show_entries", entries, "-of", "csv=p=0", file], std::time::Duration::from_secs(30)).unwrap_or_default()
}

#[test]
fn real_audio_and_video_conversions() {
    let tl = tools();
    let Some(ff) = tl.ffmpeg.clone() else { return };
    let t = tempfile::tempdir().unwrap();
    let song = make(&ff, &["-f", "lavfi", "-i", "sine=frequency=440:duration=2", "-c:a", "libmp3lame", "-metadata", "title=Prueba"], &t.path().join("tema.mp3"));
    let clip = make(&ff, &["-f", "lavfi", "-i", "testsrc=duration=1:size=640x360:rate=24", "-f", "lavfi", "-i", "sine=duration=1", "-shortest", "-c:v", "libx264", "-c:a", "aac"], &t.path().join("clip.mp4"));
    let (stats, events) = run(&[&song], &c::clean_options(&json!({"target": "flac"})).unwrap(), &tl);
    assert!(stats.done == 1 && stats.outputs[0].ends_with("tema.flac"), "{events:?}");
    assert!(events.iter().any(|e| e["status"] == "working"));
    let p = probe(&tl, &stats.outputs[0], "format_tags=title:stream=codec_name");
    assert!(p.contains("flac") && p.contains("Prueba"), "{p}"); // metadata kept
    for (target, codec) in [("opus", "opus"), ("webm", "vp9"), ("mkv", "h264"), ("gif", "gif")] {
        let o = c::clean_options(&json!({"target": target, "video_max_height": if target == "webm" { 240 } else { 0 }})).unwrap();
        let (st, ev) = run(&[&clip], &o, &tl);
        assert_eq!(st.done, 1, "{target}: {ev:?}");
        let out = probe(&tl, &st.outputs[0], "stream=codec_name,height");
        assert!(out.contains(codec), "{target}: {out}");
        if target == "webm" {
            assert!(out.contains("240"));
        }
    }
}

#[test]
fn cancel_stops_ffmpeg_and_leaves_nothing() {
    let tl = tools();
    let Some(ff) = tl.ffmpeg.clone() else { return };
    let t = tempfile::tempdir().unwrap();
    let folder = t.path().join("videos");
    std::fs::create_dir_all(&folder).unwrap();
    let clip = make(&ff, &["-f", "lavfi", "-i", "testsrc=duration=30:size=1280x720:rate=30", "-c:v", "libx264", "-preset", "ultrafast"], &folder.join("largo.mp4"));
    let cancel = Cancel::new();
    let c2 = cancel.clone();
    let timer = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(1500));
        c2.set();
    });
    let stats = c::convert_files(&[clip], &c::clean_options(&json!({"target": "webm"})).unwrap(), &tl, &|_| {}, &cancel);
    timer.join().unwrap();
    assert_eq!(stats.done, 0);
    let names: Vec<String> = std::fs::read_dir(&folder).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    assert_eq!(names, ["largo.mp4"]);
}
