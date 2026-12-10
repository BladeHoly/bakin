//! «Poner de fondo» for the native window (PLAN-1.0 α7 P6): the monitors, a photo as the desktop
//! background of one monitor or all of them (IDesktopWallpaper), each with its own copy framed to
//! its shape, and the lock screen. The same rules as the Tauri shell's `wallpaper.rs` (which stays
//! until β): monitors numbered with the main one first, then left to right, looked up on every
//! call; **only pictures inside the library** go on the desktop (SEC §8, `in_library`).
//!
//! Tests never touch the real desktop: with BAKIN_DRY_WALLPAPER=1 nothing is set and each request
//! is appended to `<data>/wallpaper-dry.json`; BAKIN_DRY_MONITORS ("1920x1080,1080x1920") stands
//! in for the monitors.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};

/// One monitor.
#[derive(Debug, Clone, PartialEq)]
pub struct Monitor {
    /// 1-based: the main monitor, then left to right.
    pub number: usize,
    pub id: String,
    pub w: i32,
    pub h: i32,
    pub vertical: bool,
}

impl Monitor {
    /// As the page sees it (`wallpaper_monitors`).
    pub fn to_json(&self) -> Value {
        json!({"number": self.number, "w": self.w, "h": self.h, "vertical": self.vertical})
    }
    /// «Monitor 2 · 1080×1920 (vertical)».
    pub fn label(&self) -> String {
        let mut s = crate::i18n::tr_vars("Monitor {n} · {w}×{h}", &[("n", &self.number.to_string()), ("w", &self.w.to_string()), ("h", &self.h.to_string())]);
        if self.vertical {
            s.push_str(&format!(" ({})", crate::i18n::tr("vertical")));
        }
        s
    }
}

/// Monitors from (device id, left, top, right, bottom), without the disconnected ones (empty
/// rectangle): the main one first, then left to right.
pub fn describe(rects: Vec<(String, i32, i32, i32, i32)>) -> Vec<Monitor> {
    let mut live: Vec<_> = rects.into_iter().filter(|r| r.3 > r.1 && r.4 > r.2).collect();
    live.sort_by_key(|r| (!(r.1 <= 0 && r.2 <= 0 && r.3 > 0 && r.4 > 0), r.1, r.2));
    live.into_iter()
        .enumerate()
        .map(|(i, (id, l, t, r, b))| Monitor { number: i + 1, id, w: r - l, h: b - t, vertical: b - t > r - l })
        .collect()
}

pub const IMAGES: [&str; 5] = ["jpg", "jpeg", "png", "bmp", "webp"];

/// Whether Windows can use this file as a background (by its extension).
pub fn is_image(path: &Path) -> bool {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
    IMAGES.contains(&ext.as_str())
}

/// A picture the window may put on the desktop: an image file inside one of the library's
/// folders (`roots`), never any path on the disk (SEC §8, QA C140).
pub fn in_library(path: &str, roots: &[PathBuf]) -> Result<PathBuf, String> {
    let file = Path::new(path);
    if !is_image(file) || !file.is_file() {
        return Err("Eso no es una imagen que Windows pueda poner de fondo.".into());
    }
    let canon = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    let f = canon(file);
    if !roots.iter().any(|r| f.starts_with(canon(r))) {
        return Err("Esa imagen no está en tu biblioteca.".into());
    }
    Ok(file.to_path_buf())
}

pub fn dry() -> bool {
    std::env::var("BAKIN_DRY_WALLPAPER").is_ok_and(|v| v == "1")
}

/// BAKIN_DRY_MONITORS: only in a test copy (BAKIN_HOME).
fn dry_monitors() -> Option<Vec<Monitor>> {
    std::env::var_os("BAKIN_HOME")?;
    let spec = std::env::var("BAKIN_DRY_MONITORS").ok()?;
    let mut x = 0;
    let rects = spec
        .split(',')
        .enumerate()
        .filter_map(|(i, m)| {
            let (w, h) = m.trim().split_once('x')?;
            let (w, h) = (w.parse::<i32>().ok()?, h.parse::<i32>().ok()?);
            let r = (format!("dry-{i}"), x, 0, x + w, h);
            x += w;
            Some(r)
        })
        .collect();
    Some(describe(rects))
}

#[cfg(windows)]
mod com {
    use windows::core::HSTRING;
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_ALL, COINIT_APARTMENTTHREADED};
    use windows::Win32::UI::Shell::{DesktopWallpaper, IDesktopWallpaper, DWPOS_FILL};

    /// Runs `f` with the desktop wallpaper object, on a thread of its own (COM, STA).
    fn with<T: Send + 'static>(f: impl FnOnce(&IDesktopWallpaper) -> windows::core::Result<T> + Send + 'static) -> Result<T, String> {
        std::thread::spawn(move || unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let out = CoCreateInstance::<_, IDesktopWallpaper>(&DesktopWallpaper, None, CLSCTX_ALL).and_then(|dw| f(&dw));
            CoUninitialize();
            out
        })
        .join()
        .map_err(|_| "no se pudo hablar con Windows".to_string())?
        .map_err(|e| format!("Windows no aceptó el fondo: {}", e.message()))
    }

    pub fn rects() -> Result<Vec<(String, i32, i32, i32, i32)>, String> {
        with(|dw| unsafe {
            let mut out = Vec::new();
            for i in 0..dw.GetMonitorDevicePathCount()? {
                let p = dw.GetMonitorDevicePathAt(i)?;
                let id = p.to_string().unwrap_or_default();
                CoTaskMemFree(Some(p.0 as _));
                let r = dw.GetMonitorRECT(&HSTRING::from(id.as_str())).unwrap_or_default();
                out.push((id, r.left, r.top, r.right, r.bottom));
            }
            Ok(out)
        })
    }

    pub fn set(pairs: Vec<(String, String)>) -> Result<(), String> {
        with(move |dw| unsafe {
            for (id, file) in &pairs {
                dw.SetWallpaper(&HSTRING::from(id.as_str()), &HSTRING::from(file.as_str()))?;
            }
            dw.SetPosition(DWPOS_FILL)
        })
    }
}

/// The monitors now (never cached: ids change when one is reconnected).
pub fn monitors() -> Result<Vec<Monitor>, String> {
    if let Some(m) = dry_monitors() {
        return Ok(m);
    }
    #[cfg(windows)]
    return com::rects().map(describe);
    #[cfg(not(windows))]
    Err("Solo en Windows.".into())
}

/// The framings the user chose (`wallpapers.json` › `focus`: `"{w}x{h}|{path}"` → [x, y]).
pub fn focus_map(data: &Path) -> BTreeMap<String, [f64; 2]> {
    std::fs::read_to_string(data.join("wallpapers.json"))
        .ok()
        .and_then(|s| serde_json::from_str::<Value>(&s).ok())
        .and_then(|v| v.get("focus").cloned())
        .and_then(|f| serde_json::from_value(f).ok())
        .unwrap_or_default()
}

/// «Ajustar encuadre»: keeps (or, at the centre, forgets) where `path` is framed on a `w`×`h` monitor.
pub fn set_focus(data: &Path, path: &str, w: i32, h: i32, x: f64, y: f64) -> Result<(), String> {
    let file = data.join("wallpapers.json");
    let mut v: Value = std::fs::read_to_string(&file).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_else(|| json!({}));
    if !v.is_object() {
        v = json!({});
    }
    let key = focus_key(path, w, h);
    let f = v.as_object_mut().unwrap().entry("focus").or_insert_with(|| json!({}));
    if let Some(m) = f.as_object_mut() {
        if (x - 0.5).abs() < 1e-3 && (y - 0.5).abs() < 1e-3 {
            m.remove(&key);
        } else {
            m.insert(key, json!([x.clamp(0.0, 1.0), y.clamp(0.0, 1.0)]));
        }
    }
    crate::write_json_atomic(&file, &v, Some(2)).map_err(|e| e.to_string())
}

/// Puts `path` on these monitors (or, in a test copy, writes down that it would). Each gets its
/// own copy framed to its size; the original if that fails.
pub fn apply(data: &Path, chosen: &[&Monitor], path: &str) -> Result<(), String> {
    let focus = focus_map(data);
    let shown: Vec<(&Monitor, String)> = chosen
        .iter()
        .map(|m| {
            let f = focus.get(&focus_key(path, m.w, m.h)).map(|f| (f[0], f[1])).unwrap_or((0.5, 0.5));
            (*m, framed(data, path, m.w, m.h, f).unwrap_or_else(|| path.to_string()))
        })
        .collect();
    if dry() || std::env::var_os("BAKIN_HOME").is_some() {
        // a test copy never changes the user's desktop, whatever the variables say
        let log = data.join("wallpaper-dry.json");
        let mut done: Vec<Value> = std::fs::read_to_string(&log).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        done.extend(shown.iter().map(|(m, file)| json!({ "monitor": m.number, "w": m.w, "h": m.h, "path": path, "shown": file })));
        return std::fs::write(&log, serde_json::to_string_pretty(&done).unwrap_or_default()).map_err(|e| e.to_string());
    }
    #[cfg(windows)]
    return com::set(shown.into_iter().map(|(m, file)| (m.id.clone(), file)).collect());
    #[cfg(not(windows))]
    Err("Solo en Windows.".into())
}

/// `path` (inside `roots`) on monitor `number`, or on all of them.
pub fn set(data: &Path, roots: &[PathBuf], path: &str, number: Option<usize>) -> Result<Vec<usize>, String> {
    in_library(path, roots)?;
    let all = monitors()?;
    let chosen: Vec<&Monitor> = match number {
        Some(n) => all.iter().filter(|m| m.number == n).collect(),
        None => all.iter().collect(),
    };
    if chosen.is_empty() {
        return Err("Ese monitor ya no está conectado.".into());
    }
    apply(data, &chosen, path)?;
    Ok(chosen.iter().map(|m| m.number).collect())
}

/// The part of a `sw`×`sh` photo that fills a `mw`×`mh` monitor, placed where the user framed it:
/// `focus` 0..1 along the side that is cut (0 = left / top, 0.5 = centre, 1 = right / bottom).
pub fn crop_rect_at(sw: u32, sh: u32, mw: u32, mh: u32, focus: (f64, f64)) -> (u32, u32, u32, u32) {
    let (sw64, sh64, mw64, mh64) = (sw as u64, sh as u64, mw.max(1) as u64, mh.max(1) as u64);
    let at = |room: u32, f: f64| ((room as f64) * f.clamp(0.0, 1.0)).floor() as u32;
    if sw64 * mh64 > sh64 * mw64 {
        let w = ((sh64 * mw64 + mh64 / 2) / mh64).clamp(1, sw64) as u32;
        (at(sw - w, focus.0), 0, w, sh)
    } else {
        let h = ((sw64 * mh64 + mw64 / 2) / mw64).clamp(1, sh64) as u32;
        (0, at(sh - h, focus.1), sw, h)
    }
}

/// Where a photo's framing for a monitor shape is kept (wallpapers.json `focus`).
pub fn focus_key(path: &str, mw: i32, mh: i32) -> String {
    format!("{mw}x{mh}|{path}")
}

const FRAMED_KEEP: usize = 40;

/// A copy of the photo framed to one monitor, made smaller to its exact size (never bigger). JPEG
/// q95 (OPT H3) unless the picture has hard edges (few colours: a screenshot, line art), then PNG.
/// Kept in `<data>/wallpapers/cache`; made once per photo, size and framing.
pub fn framed(data: &Path, path: &str, mw: i32, mh: i32, focus: (f64, f64)) -> Option<String> {
    let (mw, mh) = (u32::try_from(mw).ok()?, u32::try_from(mh).ok()?);
    let meta = std::fs::metadata(path).ok()?;
    let mtime = meta.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs();
    let at = if focus == (0.5, 0.5) { String::new() } else { format!("|{:.3},{:.3}", focus.0, focus.1) };
    let key = sha1_smol::Sha1::from(format!("{path}|{}|{mtime}|{mw}x{mh}{at}", meta.len())).digest().to_string();
    let dir = data.join("wallpapers").join("cache");
    for ext in ["jpg", "png"] {
        let out = dir.join(format!("{key}.{ext}"));
        if out.is_file() {
            return Some(out.to_string_lossy().into_owned());
        }
    }
    let img = image::ImageReader::open(path).ok()?.with_guessed_format().ok()?.decode().ok()?;
    let part = frame_at(&img, mw, mh, focus);
    std::fs::create_dir_all(&dir).ok()?;
    let hard = hard_edges(&part);
    let (ext, fmt) = if hard { ("png", image::ImageFormat::Png) } else { ("jpg", image::ImageFormat::Jpeg) };
    let out = dir.join(format!("{key}.{ext}"));
    let tmp = dir.join(format!("{key}.tmp"));
    if hard {
        part.save_with_format(&tmp, fmt).ok()?;
    } else {
        let f = std::fs::File::create(&tmp).ok()?;
        let mut enc = image::codecs::jpeg::JpegEncoder::new_with_quality(std::io::BufWriter::new(f), 95);
        enc.encode_image(&part.to_rgb8()).ok()?;
    }
    std::fs::rename(&tmp, &out).ok()?;
    prune(&dir, FRAMED_KEEP);
    Some(out.to_string_lossy().into_owned())
}

/// Few distinct colours over a sample: a screenshot or line art, where JPEG rings.
pub fn hard_edges(img: &image::DynamicImage) -> bool {
    let small = img.thumbnail(64, 64).to_rgb8();
    let mut seen = std::collections::HashSet::new();
    for p in small.pixels() {
        seen.insert((p[0] >> 2, p[1] >> 2, p[2] >> 2));
        if seen.len() > 96 {
            return false;
        }
    }
    true
}

pub fn frame_at(img: &image::DynamicImage, mw: u32, mh: u32, focus: (f64, f64)) -> image::DynamicImage {
    let (x, y, w, h) = crop_rect_at(img.width(), img.height(), mw, mh, focus);
    let part = img.crop_imm(x, y, w, h);
    if w > mw { part.resize_exact(mw, mh, image::imageops::FilterType::Lanczos3) } else { part }
}

fn prune(dir: &Path, keep: usize) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    let mut files: Vec<_> = entries
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "png" || x == "jpg"))
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .collect();
    files.sort_by(|a, b| b.0.cmp(&a.0));
    for (_, p) in files.into_iter().skip(keep) {
        let _ = std::fs::remove_file(p);
    }
}

/// Read-only: whether this Windows lets an app change the lock screen.
pub fn lockscreen_supported() -> bool {
    #[cfg(windows)]
    return windows::System::UserProfile::UserProfilePersonalizationSettings::IsSupported().unwrap_or(false);
    #[cfg(not(windows))]
    false
}

/// «Pantalla de bloqueo»: asks Windows once; a test copy only asks whether it is supported.
pub fn lockscreen_set(roots: &[PathBuf], path: &str) -> Result<Value, String> {
    in_library(path, roots)?;
    #[cfg(windows)]
    {
        use windows::core::HSTRING;
        use windows::Storage::StorageFile;
        use windows::System::UserProfile::UserProfilePersonalizationSettings;
        let supported = UserProfilePersonalizationSettings::IsSupported().unwrap_or(false);
        if !supported || dry() || std::env::var_os("BAKIN_HOME").is_some() {
            return Ok(json!({ "supported": supported, "set": false }));
        }
        // on a thread of its own, never the window's (an STA: COM's modal loop would dispatch the
        // window's messages in the middle of the click, QA C1013)
        let path = path.to_string();
        let set = std::thread::spawn(move || -> windows::core::Result<bool> {
            let f = StorageFile::GetFileFromPathAsync(&HSTRING::from(path))?.join()?;
            UserProfilePersonalizationSettings::Current()?.TrySetLockScreenImageAsync(&f)?.join()
        })
        .join()
        .ok()
        .and_then(Result::ok)
        .unwrap_or(false);
        Ok(json!({ "supported": true, "set": set }))
    }
    #[cfg(not(windows))]
    Ok(json!({ "supported": false, "set": false }))
}

/// Wallhaven's «Para qué pantalla» (`fillMonitors`): the nearest of its ratios.
pub const WH_RATIOS: [(u32, u32); 12] = [(16, 9), (16, 10), (21, 9), (32, 9), (48, 9), (9, 16), (10, 16), (9, 18), (1, 1), (3, 2), (4, 3), (5, 4)];

pub fn nearest_ratio(w: i32, h: i32) -> String {
    let r = w as f64 / h.max(1) as f64;
    let best = WH_RATIOS.iter().min_by(|a, b| (r - a.0 as f64 / a.1 as f64).abs().total_cmp(&(r - b.0 as f64 / b.1 as f64).abs())).unwrap();
    format!("{}x{}", best.0, best.1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_main_monitor_comes_first_then_left_to_right() {
        let m = describe(vec![("right".into(), 1920, 0, 3840, 1080), ("vertical".into(), -1080, -420, 0, 1500), ("gone".into(), 0, 0, 0, 0), ("main".into(), 0, 0, 1920, 1080)]);
        let got: Vec<_> = m.iter().map(|m| (m.number, m.id.as_str(), m.vertical)).collect();
        assert_eq!(got, vec![(1, "main", false), (2, "vertical", true), (3, "right", false)]);
    }

    #[test]
    fn crops_and_ratios() {
        assert_eq!(crop_rect_at(3840, 2160, 1080, 1920, (0.5, 0.5)), (1312, 0, 1215, 2160));
        assert_eq!(crop_rect_at(3840, 2160, 1080, 1920, (0.0, 0.5)), (0, 0, 1215, 2160));
        assert_eq!(nearest_ratio(1920, 1080), "16x9");
        assert_eq!(nearest_ratio(1080, 1920), "9x16");
        assert_eq!(nearest_ratio(3440, 1440), "21x9");
    }

    #[test]
    fn only_pictures_of_the_library() {
        let dir = std::env::temp_dir().join(format!("bakin-core-wp-{}", std::process::id()));
        let lib = dir.join("lib");
        std::fs::create_dir_all(&lib).unwrap();
        for f in [lib.join("a.jpg"), dir.join("b.jpg"), lib.join("c.txt")] {
            std::fs::write(f, b"x").unwrap();
        }
        let roots = vec![lib.clone()];
        assert!(in_library(lib.join("a.jpg").to_str().unwrap(), &roots).is_ok());
        assert!(in_library(dir.join("b.jpg").to_str().unwrap(), &roots).unwrap_err().contains("biblioteca"));
        assert!(in_library(lib.join("c.txt").to_str().unwrap(), &roots).is_err());
        assert!(in_library(lib.join("..").join("b.jpg").to_str().unwrap(), &roots).is_err(), "no way out with ..");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn focus_is_kept_and_the_centre_forgotten() {
        let dir = std::env::temp_dir().join(format!("bakin-core-wpf-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        set_focus(&dir, "C:\\a.jpg", 1080, 1920, 0.2, 0.5).unwrap();
        assert_eq!(focus_map(&dir).get("1080x1920|C:\\a.jpg"), Some(&[0.2, 0.5]));
        set_focus(&dir, "C:\\a.jpg", 1080, 1920, 0.5, 0.5).unwrap();
        assert!(focus_map(&dir).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn hard_edges_keep_png() {
        let flat = image::DynamicImage::new_rgb8(200, 100);
        assert!(hard_edges(&flat));
        let noisy = image::DynamicImage::ImageRgb8(image::RgbImage::from_fn(200, 100, |x, y| image::Rgb([(x * 7 % 256) as u8, (y * 13 % 256) as u8, ((x * y) % 256) as u8])));
        assert!(!hard_edges(&noisy));
    }
}
