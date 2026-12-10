//! Convert files to another format (`bakin/convert.py`, PLAN-1.0 D3): audio and video with the
//! ffmpeg Bakin manages (progress from `-progress pipe:1`), pictures with the `image` crate
//! (JPG/PNG; WebP and AVIF with quality go through ffmpeg: `image` writes WebP only lossless).
//!
//! Always writes new files next to the original (or into a chosen folder) and never overwrites
//! anything: a name that is taken gets « (1)», « (2)»… The original is only read. A conversion is
//! written to a `.<name>.bakin-tmp.<ext>` first and renamed when it's whole.
//!
//! Differences with the engine (accepted, QA C262): AVIF/HEIC pictures aren't read (Pillow didn't
//! read HEIC either); EXIF is dropped from pictures (the rotation is applied, the ICC profile kept).

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde_json::{json, Map, Value};

use crate::ids::kind_of;
use crate::job::{Cancel, Job};
use crate::tools::{self, Tools};

pub const IMAGE_TARGETS: [&str; 4] = ["jpg", "png", "webp", "avif"];
pub const AUDIO_TARGETS: [&str; 6] = ["mp3", "m4a", "opus", "flac", "ogg", "wav"];
pub const VIDEO_TARGETS: [&str; 4] = ["mp4", "webm", "mkv", "gif"];
/// Pictures Bakin reads itself (decoders built into `image`).
pub const IMAGE_READS: [&str; 9] = ["jpg", "jpeg", "jfif", "png", "webp", "gif", "bmp", "tif", "tiff"];

#[derive(Debug, Clone, PartialEq)]
pub struct ConvertError(pub String);

impl std::fmt::Display for ConvertError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// The options of a conversion, checked (`clean_options`).
#[derive(Clone, Debug, PartialEq)]
pub struct Opts {
    pub target: String,
    /// Pictures (JPG/WebP/AVIF), 1–100.
    pub quality: i64,
    /// Pictures: the longest side; 0 = keep.
    pub max_size: i64,
    pub audio_quality: String,
    pub video_max_height: i64,
    pub video_quality: String,
    pub keep_metadata: bool,
    /// "" = next to each original.
    pub out_dir: String,
}

impl Opts {
    /// As `queue.json` keeps it (`opts`, with the queue's `max_posts`).
    pub fn to_value(&self) -> Value {
        json!({"target": self.target, "quality": self.quality, "max_size": self.max_size, "audio_quality": self.audio_quality,
            "video_max_height": self.video_max_height, "video_quality": self.video_quality, "keep_metadata": self.keep_metadata,
            "out_dir": self.out_dir, "max_posts": 0})
    }
}

fn num(o: &Map<String, Value>, k: &str, lo: i64, hi: i64, d: i64) -> i64 {
    match o.get(k) {
        None => d,
        Some(v) => crate::mediadl::py_int(v).map(|n| n.clamp(lo, hi)).unwrap_or(d),
    }
}

pub fn clean_options(o: &Value) -> Result<Opts, ConvertError> {
    let empty = Map::new();
    let o = o.as_object().unwrap_or(&empty);
    let target = o.get("target").filter(|v| crate::queue::truthy(v)).map(crate::mediadl::py_str).unwrap_or_default().to_lowercase();
    if !IMAGE_TARGETS.contains(&target.as_str()) && !AUDIO_TARGETS.contains(&target.as_str()) && !VIDEO_TARGETS.contains(&target.as_str()) {
        return Err(ConvertError("Formato de salida inválido.".into()));
    }
    let q = o.get("audio_quality").filter(|v| crate::queue::truthy(v)).map(crate::mediadl::py_str).unwrap_or_else(|| "0".into());
    let vq = o.get("video_quality").map(crate::mediadl::py_str).unwrap_or_default();
    Ok(Opts {
        target,
        quality: num(o, "quality", 1, 100, 90),
        max_size: num(o, "max_size", 0, 20000, 0),
        audio_quality: if ["0", "320", "192", "128"].contains(&q.as_str()) { q } else { "0".into() },
        video_max_height: num(o, "video_max_height", 0, 4320, 0),
        video_quality: if ["high", "medium", "small"].contains(&vq.as_str()) { vq } else { "high".into() },
        keep_metadata: o.get("keep_metadata").is_none_or(crate::queue::truthy),
        out_dir: o.get("out_dir").filter(|v| crate::queue::truthy(v)).map(crate::mediadl::py_str).unwrap_or_default().trim().to_string(),
    })
}

pub fn target_kind(target: &str) -> &'static str {
    if IMAGE_TARGETS.contains(&target) {
        "image"
    } else if AUDIO_TARGETS.contains(&target) {
        "audio"
    } else {
        "video"
    }
}

fn ext(p: &Path) -> String {
    p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default()
}

fn name(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

/// What each kind of file can become ("audio" from a video extracts its sound).
fn allowed(kind: &str) -> &'static [&'static str] {
    match kind {
        "image" => &["image"],
        "audio" => &["audio"],
        "video" => &["video", "audio"],
        _ => &[],
    }
}

/// Why `src` can't become `target`, or None.
pub fn can_convert(src: &Path, target: &str) -> Option<String> {
    let e = ext(src);
    let kind = kind_of(&e);
    if !allowed(kind).contains(&target_kind(target)) {
        let what = match kind {
            "image" => "una imagen",
            "audio" => "un audio",
            "video" => "un video",
            _ => "este archivo",
        };
        return Some(format!("{}: {what} no se puede convertir a {}", name(src), target.to_uppercase()));
    }
    if e == target || (["jpeg", "jfif"].contains(&e.as_str()) && target == "jpg") {
        return Some(format!("{} ya es {}", name(src), target.to_uppercase()));
    }
    if kind == "image" && !IMAGE_READS.contains(&e.as_str()) {
        return Some(format!("{}: Bakin no puede leer imágenes {}", name(src), e.to_uppercase()));
    }
    None
}

/// The new file's path: next to the original (or in `out_dir`), never one that exists.
pub fn output_path(src: &Path, target: &str, out_dir: &str) -> PathBuf {
    let folder = if out_dir.is_empty() { src.parent().map(Path::to_path_buf).unwrap_or_default() } else { PathBuf::from(out_dir) };
    let stem = src.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let mut dest = folder.join(format!("{stem}.{target}"));
    let mut n = 1;
    while dest.exists() {
        dest = folder.join(format!("{stem} ({n}).{target}"));
        n += 1;
    }
    dest
}

fn audio_codec(t: &str) -> [&'static str; 2] {
    match t {
        "mp3" => ["-c:a", "libmp3lame"],
        "m4a" => ["-c:a", "aac"],
        "opus" => ["-c:a", "libopus"],
        "flac" => ["-c:a", "flac"],
        "ogg" => ["-c:a", "libvorbis"],
        _ => ["-c:a", "pcm_s16le"],
    }
}

/// Containers that keep embedded cover art.
const COVER_OK: [&str; 3] = ["mp3", "m4a", "flac"];

pub fn audio_quality_args(target: &str, q: &str) -> Vec<String> {
    if ["flac", "wav"].contains(&target) {
        return vec![];
    }
    let v: &[&str] = if q == "0" {
        // best VBR, like yt-dlp's --audio-quality 0
        match target {
            "mp3" => &["-q:a", "0"],
            "m4a" => &["-b:a", "256k"],
            "opus" => &["-b:a", "192k"],
            _ => &["-q:a", "8"],
        }
    } else {
        return vec!["-b:a".into(), format!("{q}k")];
    };
    v.iter().map(|s| s.to_string()).collect()
}

fn crf(quality: &str, container: &str) -> i64 {
    match (quality, container) {
        ("high", "mp4") => 18,
        ("high", _) => 28,
        ("medium", "mp4") => 23,
        ("medium", _) => 33,
        ("small", "mp4") => 28,
        _ => 40,
    }
}

/// ffmpeg's arguments for an audio or video conversion.
pub fn ffmpeg_args(src: &Path, dest: &Path, o: &Opts) -> Vec<String> {
    let t = o.target.as_str();
    let mut a: Vec<String> = vec!["-hide_banner".into(), "-nostdin".into(), "-y".into(), "-i".into(), src.display().to_string()];
    let s = |xs: &[&str]| xs.iter().map(|x| x.to_string()).collect::<Vec<String>>();
    let meta = if o.keep_metadata { s(&["-map_metadata", "0"]) } else { s(&["-map_metadata", "-1"]) };
    if AUDIO_TARGETS.contains(&t) {
        if COVER_OK.contains(&t) && o.keep_metadata && kind_of(&ext(src)) == "audio" {
            a.extend(s(&["-map", "0:a", "-map", "0:v?", "-c:v", "copy", "-disposition:v", "attached_pic"]));
        } else {
            a.extend(s(&["-map", "0:a", "-vn"]));
        }
        a.extend(s(&audio_codec(t)));
        a.extend(audio_quality_args(t, &o.audio_quality));
        a.extend(meta);
    } else {
        let h = o.video_max_height;
        let scale = (h > 0).then(|| format!("scale=-2:'min({h},ih)'"));
        if t == "gif" {
            let fps = if h > 0 { format!("fps=12,scale=-2:'min({h},ih)':flags=lanczos,") } else { "fps=12,scale=-2:'min(480,ih)':flags=lanczos,".into() };
            a.extend(["-vf".into(), format!("{fps}split[a][b];[a]palettegen[p];[b][p]paletteuse"), "-an".into()]);
        } else if t == "mkv" && h == 0 {
            a.extend(s(&["-map", "0", "-c", "copy"])); // the container only: lossless and fast
            a.extend(meta);
        } else if t == "mp4" || t == "mkv" {
            a.extend(s(&["-c:v", "libx264", "-preset", "medium", "-crf"]));
            a.push(crf(&o.video_quality, "mp4").to_string());
            a.extend(s(&["-pix_fmt", "yuv420p", "-c:a", "aac", "-b:a", "192k", "-movflags", "+faststart"]));
            a.extend(meta);
            if let Some(sc) = scale {
                a.extend(["-vf".into(), sc]);
            }
        } else {
            a.extend(s(&["-c:v", "libvpx-vp9", "-crf"]));
            a.push(crf(&o.video_quality, "webm").to_string());
            a.extend(s(&["-b:v", "0", "-row-mt", "1", "-c:a", "libopus", "-b:a", "160k"]));
            a.extend(meta);
            if let Some(sc) = scale {
                a.extend(["-vf".into(), sc]);
            }
        }
    }
    a.extend(s(&["-progress", "pipe:1", "-nostats"]));
    a.push(dest.display().to_string());
    a
}

/// A file's length in seconds (ffprobe).
pub fn duration_of(ffprobe: Option<&Path>, src: &Path) -> Option<f64> {
    let out = tools::run_quick(ffprobe?, &["-v", "quiet", "-print_format", "json", "-show_entries", "format=duration", &src.display().to_string()], Duration::from_secs(30))?;
    let v: Value = serde_json::from_str(&out).ok()?;
    crate::mediadl::py_str(v.get("format")?.get("duration")?).parse().ok()
}

/// Runs ffmpeg in a job of its own (the ✕ ends it and anything it started), reporting 0–1.
pub fn run_ffmpeg(tools: &Tools, args: Vec<String>, total: Option<f64>, progress: &dyn Fn(f64), cancel: &Cancel) -> Result<(), ConvertError> {
    use std::io::{BufRead, BufReader, Read};
    let ff = tools.ffmpeg.clone().ok_or_else(|| ConvertError("Falta ffmpeg: instálalo desde «Herramientas».".into()))?;
    let job = Job::new();
    let mut cmd = tools::command(&ff);
    cmd.args(&args).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped());
    let mut child = match &job {
        Some(j) => j.spawn(&mut cmd),
        None => crate::job::guard(&cmd).and_then(|_| cmd.spawn()),
    }
    .map_err(|e| ConvertError(format!("No se pudo ejecutar ffmpeg: {e}")))?;
    let mut err = child.stderr.take().expect("piped");
    let tail = std::thread::spawn(move || {
        let mut s = Vec::new();
        let _ = err.read_to_end(&mut s);
        let text = String::from_utf8_lossy(&s).into_owned();
        let lines: Vec<String> = text.lines().map(|l| l.trim_end().to_string()).collect();
        lines[lines.len().saturating_sub(15)..].to_vec()
    });
    let done = Cancel::new();
    let watcher = {
        let (cancel, done, job) = (cancel.clone(), done.clone(), job.clone());
        std::thread::spawn(move || loop {
            if done.is_set() {
                return;
            }
            if cancel.wait(Duration::from_millis(300)) {
                if let Some(j) = &job {
                    j.terminate();
                }
                return;
            }
        })
    };
    let out = child.stdout.take().expect("piped");
    for line in BufReader::new(out).lines().map_while(Result::ok) {
        if let (Some(v), Some(total)) = (line.trim().strip_prefix("out_time_us="), total.filter(|t| *t > 0.0)) {
            if let Ok(us) = v.parse::<f64>() {
                progress((us / 1e6 / total).min(1.0));
            }
        }
    }
    let code = child.wait().ok().and_then(|s| s.code());
    done.set();
    let _ = watcher.join();
    let tail = tail.join().unwrap_or_default();
    if cancel.is_set() {
        return Err(ConvertError("cancelado".into()));
    }
    if code != Some(0) {
        let msg = tail.iter().rev().find(|l| !l.is_empty() && !l.starts_with('[')).or(tail.last()).cloned().unwrap_or_default();
        return Err(ConvertError(format!("ffmpeg no pudo convertirlo ({})", msg.chars().take(200).collect::<String>())));
    }
    Ok(())
}

/// A picture: decoded with `image`, its EXIF rotation applied, fitted in `max_size`, then written
/// as JPG/PNG here, or as WebP/AVIF by ffmpeg (from a lossless PNG of the result).
pub fn convert_image(src: &Path, dest: &Path, o: &Opts, tools: &Tools, cancel: &Cancel) -> Result<(), ConvertError> {
    use image::{ImageDecoder, ImageEncoder, ImageReader};
    let bad = |e: &dyn std::fmt::Display| ConvertError(format!("No se pudo leer la imagen ({e})"));
    let reader = ImageReader::open(src).map_err(|e| bad(&e))?.with_guessed_format().map_err(|e| bad(&e))?;
    let mut decoder = reader.into_decoder().map_err(|e| bad(&e))?;
    let icc = if o.keep_metadata { decoder.icc_profile().ok().flatten() } else { None };
    let orientation = decoder.orientation().unwrap_or(image::metadata::Orientation::NoTransforms);
    let mut im = image::DynamicImage::from_decoder(decoder).map_err(|e| bad(&e))?;
    im.apply_orientation(orientation); // the rotation baked in
    let max = o.max_size as u32;
    if max > 0 && im.width().max(im.height()) > max {
        im = im.resize(max, max, image::imageops::FilterType::Lanczos3);
    }
    let write_err = |e: &dyn std::fmt::Display| ConvertError(format!("No se pudo escribir la imagen ({e})"));
    match o.target.as_str() {
        "jpg" => {
            // no alpha in a JPG: over white, like the engine's _flatten
            let rgb = if im.color().has_alpha() {
                let rgba = im.to_rgba8();
                let mut bg = image::RgbImage::from_pixel(rgba.width(), rgba.height(), image::Rgb([255, 255, 255]));
                for (x, y, p) in rgba.enumerate_pixels() {
                    let a = p[3] as u32;
                    let px = bg.get_pixel_mut(x, y);
                    for c in 0..3 {
                        px[c] = ((p[c] as u32 * a + 255 * (255 - a)) / 255) as u8;
                    }
                }
                bg
            } else {
                im.to_rgb8()
            };
            let f = std::fs::File::create(dest).map_err(|e| write_err(&e))?;
            let mut enc = image::codecs::jpeg::JpegEncoder::new_with_quality(std::io::BufWriter::new(f), o.quality as u8);
            if let Some(icc) = icc {
                let _ = enc.set_icc_profile(icc);
            }
            enc.write_image(rgb.as_raw(), rgb.width(), rgb.height(), image::ExtendedColorType::Rgb8).map_err(|e| write_err(&e))
        }
        "png" => {
            let f = std::fs::File::create(dest).map_err(|e| write_err(&e))?;
            let mut enc = image::codecs::png::PngEncoder::new_with_quality(std::io::BufWriter::new(f), image::codecs::png::CompressionType::Best, image::codecs::png::FilterType::Adaptive);
            if let Some(icc) = icc {
                let _ = enc.set_icc_profile(icc);
            }
            let rgba = im.to_rgba8();
            let (w, h) = rgba.dimensions();
            if im.color().has_alpha() {
                enc.write_image(rgba.as_raw(), w, h, image::ExtendedColorType::Rgba8).map_err(|e| write_err(&e))
            } else {
                let rgb = im.to_rgb8();
                enc.write_image(rgb.as_raw(), w, h, image::ExtendedColorType::Rgb8).map_err(|e| write_err(&e))
            }
        }
        t => {
            // WebP / AVIF with quality: ffmpeg, from a lossless PNG of what was decoded
            let tmp = dest.with_extension("bakin-src.png");
            im.save_with_format(&tmp, image::ImageFormat::Png).map_err(|e| write_err(&e))?;
            let q = o.quality;
            let mut a: Vec<String> = vec!["-hide_banner".into(), "-nostdin".into(), "-y".into(), "-i".into(), tmp.display().to_string()];
            if t == "webp" {
                a.extend(["-c:v", "libwebp", "-quality", &q.to_string(), "-compression_level", "6"].map(String::from));
            } else {
                // AV1 still picture: crf 63 (worst) … 0 (lossless), from the 1–100 quality
                let crf = ((100 - q) * 63 / 99).clamp(0, 63);
                a.extend(["-c:v", "libaom-av1", "-still-picture", "1", "-crf", &crf.to_string(), "-pix_fmt", "yuv420p"].map(String::from));
            }
            a.extend(["-frames:v", "1", "-progress", "pipe:1", "-nostats"].map(String::from));
            a.push(dest.display().to_string());
            let r = run_ffmpeg(tools, a, None, &|_| {}, cancel);
            let _ = std::fs::remove_file(&tmp);
            r
        }
    }
}

/// What a conversion did.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Stats {
    pub done: usize,
    pub failed: usize,
    pub outputs: Vec<String>,
}

/// Every file, one after the other, with `convert_file` events (`convert_files`).
pub fn convert_files(files: &[PathBuf], o: &Opts, tools: &Tools, emit: &dyn Fn(Value), cancel: &Cancel) -> Stats {
    let mut stats = Stats::default();
    let n = files.len();
    for (i, src) in files.iter().enumerate() {
        if cancel.is_set() {
            break;
        }
        let base = |extra: Value| {
            let mut m = json!({"kind": "convert_file", "index": i + 1, "count": n, "name": name(src), "src": src.display().to_string()});
            for (k, v) in extra.as_object().unwrap() {
                m[k] = v.clone();
            }
            m
        };
        if let Some(why) = can_convert(src, &o.target) {
            stats.failed += 1;
            emit(base(json!({"status": "error", "message": why})));
            continue;
        }
        let out_dir = if o.out_dir.is_empty() { src.parent().map(Path::to_path_buf).unwrap_or_default() } else { PathBuf::from(&o.out_dir) };
        let _ = std::fs::create_dir_all(&out_dir);
        let mut dest = output_path(src, &o.target, &o.out_dir);
        let stem = dest.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let tmp = dest.with_file_name(format!(".{stem}.bakin-tmp.{}", o.target));
        emit(base(json!({"status": "working", "progress": 0})));
        let last = std::cell::Cell::new(Instant::now() - Duration::from_secs(1));
        let prog = |f: f64| {
            if last.get().elapsed() > Duration::from_millis(300) {
                last.set(Instant::now());
                emit(base(json!({"status": "working", "progress": (f * 1000.0).round() / 1000.0})));
            }
        };
        let r = if target_kind(&o.target) == "image" {
            convert_image(src, &tmp, o, tools, cancel)
        } else {
            let total = duration_of(tools.ffprobe.as_deref(), src);
            run_ffmpeg(tools, ffmpeg_args(src, &tmp, o), total, &prog, cancel)
        }
        .and_then(|_| {
            if dest.exists() {
                // appeared meanwhile: never overwrite
                dest = output_path(src, &o.target, &o.out_dir);
            }
            std::fs::rename(&tmp, &dest).map_err(|e| ConvertError(e.to_string()))
        });
        if let Err(e) = r {
            let _ = std::fs::remove_file(&tmp);
            if cancel.is_set() {
                break;
            }
            stats.failed += 1;
            emit(base(json!({"status": "error", "message": e.0.chars().take(300).collect::<String>()})));
            continue;
        }
        stats.done += 1;
        stats.outputs.push(dest.display().to_string());
        let size = std::fs::metadata(&dest).map(|m| m.len()).unwrap_or(0);
        emit(base(json!({"status": "done", "progress": 1, "out": dest.display().to_string(), "out_name": name(&dest), "size": size})));
    }
    stats
}

/// A file for the list (`describe`).
pub fn describe(path: &Path) -> Option<Value> {
    let m = std::fs::metadata(path).ok()?;
    let mtime = m.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs();
    Some(json!({"path": path.display().to_string(), "name": name(path), "kind": kind_of(&ext(path)), "ext": ext(path), "size": m.len(), "mtime": mtime}))
}

/// The formats offered (`formats`): WebP and AVIF pictures need ffmpeg.
pub fn formats(tools: &Tools) -> Value {
    let ff = tools.ffmpeg.is_some();
    let image: Vec<&str> = IMAGE_TARGETS.iter().copied().filter(|t| ff || !["webp", "avif"].contains(t)).collect();
    json!({"image": image, "audio": AUDIO_TARGETS, "video": VIDEO_TARGETS, "ffmpeg": ff})
}

/// A file that may go in the list (not one of Bakin's half-written conversions).
pub fn is_allowed_input(p: &Path) -> bool {
    p.is_file() && !name(p).contains(".bakin-tmp.")
}
