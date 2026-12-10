//! Wallhaven's wallpapers in Rust for the native app (PLAN-1.0 α7 P1;
//! docs/research/2026-11-11-fondos-descargas.md). The web's engine (`bakin/wallhaven.py`) keeps
//! its own behaviour; this is the native binary's.
//!
//! * **«Ya la tienes» is what is on the disk now** ([`have`]): every `wallhaven-<id>[-<W>x<H>].<ext>`
//!   under the Wallhaven folder, wherever it came from (a download, a copy by hand). The old
//!   append-only `.wallhaven-archive.txt` is only history («la bajaste antes»), never a block.
//! * **The identity is id + size**: the original is `wallhaven-<id>.<ext>`, a chosen size
//!   `wallhaven-<id>-<W>x<H>.<ext>`; sizes live side by side. Only the exact same size counts as a
//!   repeat, and then the caller decides ([`OnExists`]): replace (the old file to the Recycle Bin,
//!   the same name keeps its tags and favourite) or skip (counted apart).
//! * **Sizes are made here** from the original ([`render`]): never bigger (a smaller original is kept
//!   as it is, said as `smaller`), «Llenar» crops (from the framing, the centre by default) and
//!   «Entera» pads with the picture's own average colour.
//! * **«Selección»**: a cart that outlives Bakin (`wallhaven-selection.json` in the data folder).

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::{json, Map, Value};

use crate::net::Fetch;

pub const FOLDER: &str = "Wallhaven";
pub const ARCHIVE: &str = ".wallhaven-archive.txt";
pub const SELECTION: &str = "wallhaven-selection.json";
/// More than this share of the picture cut by «Llenar» is said on its row.
pub const CROP_WARN: f64 = 0.15;
const MAX_TAGS: usize = 30;

/// A chosen size (None: the original).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Size {
    pub w: u32,
    pub h: u32,
}

impl Size {
    /// "1920x1080" → Size; "original" / "" → None.
    pub fn parse(s: &str) -> Option<Size> {
        let (w, h) = s.trim().split_once(['x', '×'])?;
        let (w, h) = (w.trim().parse().ok()?, h.trim().parse().ok()?);
        (w > 0 && h > 0 && w <= 16384 && h <= 16384).then_some(Size { w, h })
    }
    pub fn key(s: Option<Size>) -> String {
        s.map(|s| format!("{}x{}", s.w, s.h)).unwrap_or_else(|| "original".into())
    }
}

/// «Original», «1920×1080».
pub fn size_label(s: Option<Size>) -> String {
    match s {
        Some(s) => format!("{}×{}", s.w, s.h),
        None => crate::i18n::tr("Original").into_owned(),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Mode {
    /// crop to the size's shape (the default)
    #[default]
    Fill,
    /// all of it, with bands
    Whole,
}

impl Mode {
    pub fn parse(s: &str) -> Mode {
        if s == "whole" { Mode::Whole } else { Mode::Fill }
    }
    pub fn key(self) -> &'static str {
        match self {
            Mode::Fill => "fill",
            Mode::Whole => "whole",
        }
    }
}

pub fn file_name(id: &str, ext: &str, size: Option<Size>) -> String {
    match size {
        Some(s) => format!("wallhaven-{id}-{}x{}.{ext}", s.w, s.h),
        None => format!("wallhaven-{id}.{ext}"),
    }
}

fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 16 && id.chars().all(|c| c.is_ascii_alphanumeric())
}

/// `wallhaven-<id>[-<W>x<H>].<ext>` → (id, size).
pub fn parse_name(name: &str) -> Option<(String, Option<Size>)> {
    let stem = name.strip_prefix("wallhaven-")?;
    let (stem, ext) = stem.rsplit_once('.')?;
    if !crate::wallpaper::IMAGES.contains(&ext.to_ascii_lowercase().as_str()) {
        return None;
    }
    match stem.split_once('-') {
        Some((id, size)) => {
            let s = Size::parse(size)?;
            valid_id(id).then(|| (id.to_string(), Some(s)))
        }
        None => valid_id(stem).then(|| (stem.to_string(), None)),
    }
}

/// The Wallhaven folder of a library root.
pub fn dest(root: &Path) -> PathBuf {
    root.join(FOLDER)
}

/// What is on the disk now: id → its sizes and where each one is (a walk of the folder; files
/// copied in by hand count too, files deleted from anywhere stop counting).
pub fn have(dest: &Path) -> BTreeMap<String, BTreeMap<Option<Size>, PathBuf>> {
    let mut out: BTreeMap<String, BTreeMap<Option<Size>, PathBuf>> = BTreeMap::new();
    let mut stack = vec![dest.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            let p = e.path();
            if e.file_type().is_ok_and(|t| t.is_dir()) {
                stack.push(p);
            } else if let Some((id, size)) = p.file_name().and_then(|n| n.to_str()).and_then(parse_name) {
                out.entry(id).or_default().insert(size, p);
            }
        }
    }
    out
}

/// For the cards: id → the sizes you have («Original», «1920×1080»), and the ones only in history.
pub fn have_json(dest: &Path) -> Value {
    let h = have(dest);
    let ids: Map<String, Value> = h.iter().map(|(id, sizes)| (id.clone(), json!(sizes.keys().map(|s| Size::key(*s)).collect::<Vec<_>>()))).collect();
    let before: Vec<String> = history(dest).into_iter().filter(|id| !h.contains_key(id)).collect();
    json!({"have": ids, "before": before})
}

/// The old archive's ids: «la bajaste antes», never a block.
pub fn history(dest: &Path) -> BTreeSet<String> {
    std::fs::read_to_string(dest.join(ARCHIVE)).unwrap_or_default().lines().map(str::trim).filter(|l| valid_id(l)).map(String::from).collect()
}

/// One wallpaper asked for.
#[derive(Clone, Debug, PartialEq)]
pub struct Want {
    pub id: String,
    pub size: Option<Size>,
    pub mode: Mode,
    pub focus: (f64, f64),
}

impl Want {
    pub fn from_json(v: &Value) -> Option<Want> {
        let id = v.get("id").and_then(Value::as_str).filter(|i| valid_id(i))?.to_string();
        let size = v.get("size").and_then(Value::as_str).and_then(Size::parse);
        let mode = Mode::parse(v.get("mode").and_then(Value::as_str).unwrap_or(""));
        let f = v.get("focus").and_then(Value::as_array);
        let focus = f.map(|a| (a.first().and_then(Value::as_f64).unwrap_or(0.5), a.get(1).and_then(Value::as_f64).unwrap_or(0.5))).unwrap_or((0.5, 0.5));
        Some(Want { id, size, mode, focus })
    }
    pub fn to_json(&self) -> Value {
        json!({"id": self.id, "size": Size::key(self.size), "mode": self.mode.key(), "focus": [self.focus.0, self.focus.1]})
    }
}

/// The wants that are already on the disk in that exact size (rule 2: only these ask).
pub fn conflicts(wants: &[Want], have: &BTreeMap<String, BTreeMap<Option<Size>, PathBuf>>) -> Vec<usize> {
    wants.iter().enumerate().filter(|(_, w)| have.get(&w.id).is_some_and(|s| s.contains_key(&w.size))).map(|(i, _)| i).collect()
}

/// How much of an `ow`×`oh` picture «Llenar» cuts to fill `w`×`h` (0..1).
pub fn crop_loss(ow: u32, oh: u32, w: u32, h: u32) -> f64 {
    if ow == 0 || oh == 0 || w == 0 || h == 0 {
        return 0.0;
    }
    let (_, _, cw, ch) = crate::wallpaper::crop_rect_at(ow, oh, w, h, (0.5, 0.5));
    1.0 - (cw as f64 * ch as f64) / (ow as f64 * oh as f64)
}

/// The picture at a size: never bigger (`smaller` = the original was kept as it is).
pub fn render(img: &image::DynamicImage, size: Size, mode: Mode, focus: (f64, f64)) -> (image::DynamicImage, bool) {
    let (ow, oh) = (img.width(), img.height());
    if ow < size.w && oh < size.h {
        return (img.clone(), true);
    }
    match mode {
        Mode::Fill => {
            let (x, y, w, h) = crate::wallpaper::crop_rect_at(ow, oh, size.w, size.h, focus);
            let part = img.crop_imm(x, y, w, h);
            if w > size.w || h > size.h {
                (part.resize_exact(size.w, size.h, image::imageops::FilterType::Lanczos3), false)
            } else {
                (part, w < size.w)
            }
        }
        Mode::Whole => {
            let fit = img.resize(size.w, size.h, image::imageops::FilterType::Lanczos3);
            let fit = if fit.width() > ow || fit.height() > oh { img.clone() } else { fit };
            let avg = average(img);
            let mut canvas = image::RgbImage::from_pixel(size.w, size.h, image::Rgb(avg));
            let (x, y) = ((size.w.saturating_sub(fit.width())) / 2, (size.h.saturating_sub(fit.height())) / 2);
            image::imageops::overlay(&mut canvas, &fit.to_rgb8(), x as i64, y as i64);
            (image::DynamicImage::ImageRgb8(canvas), false)
        }
    }
}

fn average(img: &image::DynamicImage) -> [u8; 3] {
    let t = img.thumbnail(32, 32).to_rgb8();
    let n = (t.width() * t.height()).max(1) as u64;
    let s = t.pixels().fold([0u64; 3], |a, p| [a[0] + p[0] as u64, a[1] + p[1] as u64, a[2] + p[2] as u64]);
    [(s[0] / n) as u8, (s[1] / n) as u8, (s[2] / n) as u8]
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OnExists {
    Replace,
    Skip,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Stats {
    pub done: usize,
    pub replaced: usize,
    /// already there in that size (skipped)
    pub skipped: usize,
    pub failed: usize,
    /// asked bigger than the original: the original was kept
    pub smaller: usize,
    pub blocked: bool,
    pub cancelled: bool,
    pub files: Vec<String>,
    pub errors: Vec<String>,
}

impl Stats {
    /// «12 nuevas · 3 ya las tenías».
    pub fn message(&self) -> String {
        let mut parts = vec![crate::i18n::tn("{n} nueva", "{n} nuevas", self.done as i64, &[])];
        if self.replaced > 0 {
            parts.push(crate::i18n::tn("{n} reemplazada", "{n} reemplazadas", self.replaced as i64, &[]));
        }
        if self.skipped > 0 {
            parts.push(crate::i18n::tn("{n} ya la tenías", "{n} ya las tenías", self.skipped as i64, &[]));
        }
        if self.smaller > 0 {
            parts.push(crate::i18n::tn("{n} más chica que lo pedido", "{n} más chicas que lo pedido", self.smaller as i64, &[]));
        }
        if self.failed > 0 {
            parts.push(crate::i18n::tn("{n} falló", "{n} fallaron", self.failed as i64, &[]));
        }
        parts.join(" · ")
    }
    pub fn to_json(&self) -> Value {
        let outcome = if self.cancelled {
            "cancelled"
        } else if self.blocked {
            "error"
        } else {
            "ok"
        };
        json!({"outcome": outcome, "blocked": self.blocked, "message": self.message(), "done": self.done, "replaced": self.replaced,
               "skipped": self.skipped, "failed": self.failed, "smaller": self.smaller, "files": self.files, "errors": self.errors})
    }
}

/// `wallhaven.cc/api/v1/w/<id>`'s `data`: the file, its size, its tags.
pub fn info(fetch: &dyn Fetch, id: &str) -> Result<Value, String> {
    let b = fetch.get_bytes(&format!("https://wallhaven.cc/api/v1/w/{id}"), 1 << 20)?;
    let v: Value = serde_json::from_slice(&b).map_err(|_| "Wallhaven respondió algo raro.".to_string())?;
    let d = v.get("data").filter(|d| d.is_object()).cloned().ok_or_else(|| "Wallhaven no tiene ese fondo.".to_string())?;
    if d.get("purity").and_then(Value::as_str) == Some("nsfw") {
        return Err("Ese fondo no es apto: Bakin no baja contenido NSFW.".into());
    }
    Ok(d)
}

/// What a job asks for, from the window or a follow.
pub struct Job<'a> {
    pub root: &'a Path,
    /// the subfolder (the search's words, «Selección»…)
    pub label: &'a str,
    pub wants: Vec<Want>,
    pub on_exists: OnExists,
    /// between requests to Wallhaven (1.5 s; none with saved answers)
    pub pace: Duration,
}

/// The Wallhaven folder marked as Bakin's (`mark_folder`): the library lists it as a collection,
/// so what was downloaded shows in Imágenes.
pub fn mark_folder(dest: &Path) {
    let m = dest.join(crate::index::MEDIA_MARKER);
    if !m.exists() && std::fs::create_dir_all(dest).is_ok() {
        let _ = std::fs::write(&m, json!({"preset": "Wallhaven", "source": "wallhaven.cc", "created": crate::index::utc_now_iso()}).to_string());
    }
}

/// Where a job's files go: `dest/<label>`, or the Wallhaven folder itself for [`HERE`].
pub fn sub_folder(dest: &Path, label: &str) -> PathBuf {
    if label == HERE {
        dest.to_path_buf()
    } else {
        dest.join(safe_name(label))
    }
}

/// The label of «next to the one you have» when that one is in the Wallhaven folder itself
/// («Volver a bajar en otra medida», rule 2: sizes live side by side).
pub const HERE: &str = ".";

pub fn safe_name(text: &str) -> String {
    let cleaned: String = text.chars().map(|c| if "<>:\"/\\|?*".contains(c) || (c as u32) < 32 { ' ' } else { c }).collect();
    let name = cleaned.trim_matches(|c: char| c == ' ' || c == '.').split_whitespace().collect::<Vec<_>>().join(" ");
    let name: String = name.chars().take(60).collect();
    if name.is_empty() || name == ".." { "Wallhaven".into() } else { name }
}

/// Downloads `job.wants`: each original fetched once to a `.part`, then each size made from it.
/// `send_to_bin` takes a file away (the Recycle Bin); `cancel` says to stop; `emit` gets the
/// queue's events (`wallhaven_progress`, `media_item`, `media_file`).
pub fn run(fetch: &dyn Fetch, job: &Job, send_to_bin: &dyn Fn(&Path) -> Result<(), String>, cancel: &dyn Fn() -> bool, emit: &dyn Fn(Value)) -> Stats {
    let mut st = Stats::default();
    let dest = dest(job.root);
    let sub = sub_folder(&dest, job.label);
    if std::fs::create_dir_all(&sub).is_err() {
        st.failed = job.wants.len();
        st.errors.push("No se pudo crear la carpeta de Wallhaven.".into());
        return st;
    }
    mark_folder(&dest);
    let mut on_disk = have(&dest);
    let mut meta = crate::meta::Meta::load(&dest.join(crate::ids::META_FILE));
    let count = job.wants.len();
    let mut asked = false;
    for (i, w) in job.wants.iter().enumerate() {
        if cancel() {
            st.cancelled = true;
            break;
        }
        emit(json!({"kind": "wallhaven_progress", "index": i + 1, "count": count}));
        let existing = on_disk.get(&w.id).and_then(|s| s.get(&w.size)).cloned();
        if existing.is_some() && job.on_exists == OnExists::Skip {
            st.skipped += 1;
            continue;
        }
        if asked {
            std::thread::sleep(job.pace);
        }
        asked = true;
        let one = (|| -> Result<(PathBuf, bool, bool), String> {
            let full = info(fetch, &w.id)?;
            let url = full.get("path").and_then(Value::as_str).unwrap_or("");
            if !url.starts_with("https://w.wallhaven.cc/") {
                return Err("Wallhaven no dio el archivo de ese fondo.".into());
            }
            emit(json!({"kind": "media_item", "title": format!("Fondo {} · {}", w.id, size_label(w.size)), "extractor_key": "Wallhaven"}));
            let ext = url.rsplit('.').next().filter(|e| crate::wallpaper::IMAGES.contains(&e.to_ascii_lowercase().as_str())).unwrap_or("jpg").to_ascii_lowercase();
            let mut bytes = Vec::new();
            fetch.get(url, &mut |b, _| {
                if cancel() {
                    return Err("cancelado".into());
                }
                if bytes.len() + b.len() > 200 << 20 {
                    return Err("el archivo es demasiado grande".into());
                }
                bytes.extend_from_slice(b);
                Ok(())
            })?;
            let (out_bytes, out_ext, smaller) = match w.size {
                None => (bytes, ext.clone(), false),
                Some(size) => {
                    let img = image::load_from_memory(&bytes).map_err(|_| "No se pudo leer la imagen.".to_string())?;
                    let (pic, smaller) = render(&img, size, w.mode, w.focus);
                    if smaller {
                        (bytes, ext.clone(), true)
                    } else {
                        let mut out = std::io::Cursor::new(Vec::new());
                        let fmt = if crate::wallpaper::hard_edges(&pic) { image::ImageFormat::Png } else { image::ImageFormat::Jpeg };
                        if fmt == image::ImageFormat::Jpeg {
                            image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 95).encode_image(&pic.to_rgb8()).map_err(|e| e.to_string())?;
                        } else {
                            pic.write_to(&mut out, fmt).map_err(|e| e.to_string())?;
                        }
                        (out.into_inner(), if fmt == image::ImageFormat::Png { "png".into() } else { "jpg".into() }, false)
                    }
                }
            };
            // the same size already there: the same place (its tags and favourite stay with the name)
            let size_on_disk = if smaller { None } else { w.size };
            let target = match on_disk.get(&w.id).and_then(|s| s.get(&size_on_disk)) {
                Some(old) => old.with_extension(&out_ext),
                None => sub.join(file_name(&w.id, &out_ext, size_on_disk)),
            };
            let replaced = match on_disk.get(&w.id).and_then(|s| s.get(&size_on_disk)) {
                Some(old) if job.on_exists == OnExists::Replace => {
                    send_to_bin(old)?;
                    true
                }
                Some(_) => return Err("skip".into()),
                None => false,
            };
            let part = target.with_extension(format!("{out_ext}.part"));
            std::fs::write(&part, &out_bytes).map_err(|e| e.to_string())?;
            std::fs::rename(&part, &target).map_err(|e| e.to_string())?;
            let tags: Vec<String> = full.get("tags").and_then(Value::as_array).into_iter().flatten().filter_map(|t| t.get("name").and_then(Value::as_str)).map(|t| t.trim().to_lowercase()).filter(|t| !t.is_empty()).take(MAX_TAGS).collect();
            if let Ok(rel) = target.strip_prefix(&dest) {
                let rel = rel.to_string_lossy().replace('\\', "/");
                let mut m = Map::new();
                if !tags.is_empty() && meta.tags(&rel).is_empty() {
                    m.insert("tags".into(), json!(tags));
                }
                m.insert("wallhaven".into(), json!({"id": w.id, "size": Size::key(size_on_disk), "mode": w.mode.key()}));
                meta.update(&rel, m);
                let _ = meta.save();
            }
            Ok((target, replaced, smaller))
        })();
        match one {
            Ok((target, replaced, smaller)) => {
                if replaced {
                    st.replaced += 1;
                } else {
                    st.done += 1;
                }
                st.smaller += usize::from(smaller);
                emit(json!({"kind": "media_file", "path": target.to_string_lossy(), "smaller": smaller}));
                st.files.push(target.to_string_lossy().into_owned());
                on_disk.entry(w.id.clone()).or_default().insert(if smaller { None } else { w.size }, target);
            }
            Err(e) if e == "skip" => st.skipped += 1,
            Err(e) if e.starts_with("429") => {
                st.blocked = true;
                st.errors.push("Wallhaven pidió esperar (429).".into());
                break;
            }
            Err(e) if e == "cancelado" => {
                st.cancelled = true;
                break;
            }
            Err(e) => {
                st.failed += 1;
                if st.errors.len() < 5 {
                    st.errors.push(format!("{}: {e}", w.id));
                }
            }
        }
    }
    st
}

// ------------------------------------------------------------------ «Selección»

/// The cart: what was picked (each card as the search gave it, plus `size` and `mode`).
pub fn selection_load(data: &Path) -> Vec<Value> {
    std::fs::read_to_string(data.join(SELECTION)).ok().and_then(|s| serde_json::from_str::<Value>(&s).ok()).and_then(|v| v.get("items").and_then(Value::as_array).cloned()).unwrap_or_default()
}

pub fn selection_save(data: &Path, items: &[Value]) -> std::io::Result<()> {
    if items.is_empty() {
        let _ = std::fs::remove_file(data.join(SELECTION));
        return Ok(());
    }
    crate::write_json_atomic(&data.join(SELECTION), &json!({"_v": 1, "items": items}), Some(1))
}

/// The cart's estimated total: an original's bytes, a size's in proportion to its pixels.
pub fn estimate(items: &[Value]) -> u64 {
    items
        .iter()
        .map(|i| {
            let bytes = i.get("file_size").and_then(Value::as_u64).unwrap_or(0);
            let (w, h) = (i.get("width").and_then(Value::as_u64).unwrap_or(0), i.get("height").and_then(Value::as_u64).unwrap_or(0));
            match i.get("size").and_then(Value::as_str).and_then(Size::parse) {
                Some(s) if w * h > 0 => (bytes as f64 * ((s.w as f64 * s.h as f64) / (w * h) as f64).min(1.0)) as u64,
                _ => bytes,
            }
        })
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_carry_the_id_and_the_size() {
        assert_eq!(parse_name("wallhaven-abc123.jpg"), Some(("abc123".into(), None)));
        assert_eq!(parse_name("wallhaven-abc123-1920x1080.png"), Some(("abc123".into(), Some(Size { w: 1920, h: 1080 }))));
        assert_eq!(parse_name("wallhaven-abc123.txt"), None);
        assert_eq!(parse_name("wallhaven-../x.jpg"), None);
        assert_eq!(parse_name("foto.jpg"), None);
        assert_eq!(file_name("abc123", "jpg", Some(Size { w: 1920, h: 1080 })), "wallhaven-abc123-1920x1080.jpg");
    }

    #[test]
    fn the_disk_says_what_you_have_not_the_archive() {
        let d = std::env::temp_dir().join(format!("bakin-wh-have-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("Paisajes")).unwrap();
        std::fs::write(d.join(ARCHIVE), "gone11\nkept22\n").unwrap();
        std::fs::write(d.join("Paisajes").join("wallhaven-kept22.jpg"), b"x").unwrap();
        // copied in by hand, in another size
        std::fs::write(d.join("wallhaven-kept22-1920x1080.jpg"), b"x").unwrap();
        let h = have(&d);
        assert_eq!(h["kept22"].len(), 2, "two sizes side by side");
        mark_folder(&d);
        assert!(d.join(crate::index::MEDIA_MARKER).is_file(), "the library lists it");
        assert!(!h.contains_key("gone11"), "deleted: no longer counts");
        let j = have_json(&d);
        assert_eq!(j["before"], json!(["gone11"]), "the archive is only history");
        let wants = vec![Want { id: "kept22".into(), size: Some(Size { w: 1920, h: 1080 }), mode: Mode::Fill, focus: (0.5, 0.5) }, Want { id: "kept22".into(), size: Some(Size { w: 2560, h: 1440 }), mode: Mode::Fill, focus: (0.5, 0.5) }, Want { id: "gone11".into(), size: None, mode: Mode::Fill, focus: (0.5, 0.5) }];
        assert_eq!(conflicts(&wants, &h), vec![0], "only the exact same size asks");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn sizes_never_grow_and_fill_or_whole() {
        let img = image::DynamicImage::new_rgb8(3440, 1440);
        let (p, small) = render(&img, Size { w: 1920, h: 1080 }, Mode::Fill, (0.5, 0.5));
        assert_eq!((p.width(), p.height(), small), (1920, 1080, false));
        let (p, _) = render(&img, Size { w: 1920, h: 1080 }, Mode::Whole, (0.5, 0.5));
        assert_eq!((p.width(), p.height()), (1920, 1080));
        let little = image::DynamicImage::new_rgb8(1920, 1080);
        let (p, small) = render(&little, Size { w: 3840, h: 2160 }, Mode::Fill, (0.5, 0.5));
        assert_eq!((p.width(), p.height(), small), (1920, 1080, true));
        assert!(crop_loss(3440, 1440, 1920, 1080) > CROP_WARN, "21:9 to 16:9 says so");
        assert!(crop_loss(3840, 2160, 1920, 1080) < 0.01);
    }

    #[test]
    fn the_selection_outlives_bakin_and_empties() {
        let d = std::env::temp_dir().join(format!("bakin-wh-sel-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let items = vec![json!({"id": "a1", "file_size": 4_000_000, "width": 3840, "height": 2160, "size": "1920x1080"}), json!({"id": "b2", "file_size": 1000, "size": "original"})];
        selection_save(&d, &items).unwrap();
        assert_eq!(selection_load(&d), items);
        assert_eq!(estimate(&items), 1_000_000 + 1000);
        selection_save(&d, &[]).unwrap();
        assert!(selection_load(&d).is_empty());
        let _ = std::fs::remove_dir_all(&d);
    }
}

/// Tags for wallpapers that arrived without them (copied by hand into the folder, rule 1): asked
/// later and a few at a time — at most `max`, `pace` apart, and nothing more after a 429 (`Err`
/// with "429"). Returns how many got their tags.
pub fn tag_adopted(fetch: &dyn Fetch, dest: &Path, max: usize, pace: Duration) -> Result<usize, String> {
    let mut meta = crate::meta::Meta::load(&dest.join(crate::ids::META_FILE));
    let mut done = 0;
    let mut asked = 0;
    for (id, sizes) in have(dest) {
        for (size, path) in sizes {
            if asked >= max {
                return Ok(done);
            }
            let Ok(rel) = path.strip_prefix(dest) else { continue };
            let rel = rel.to_string_lossy().replace('\\', "/");
            if meta.get(&rel).contains_key("wallhaven") {
                continue;
            }
            if asked > 0 {
                std::thread::sleep(pace);
            }
            asked += 1;
            let full = match info(fetch, &id) {
                Ok(f) => f,
                Err(e) if e.starts_with("429") => return Err(e),
                Err(_) => {
                    // not on Wallhaven any more: remembered, never asked again
                    let mut m = Map::new();
                    m.insert("wallhaven".into(), json!({"id": id, "size": Size::key(size), "mode": "adopted"}));
                    meta.update(&rel, m);
                    let _ = meta.save();
                    continue;
                }
            };
            let tags: Vec<String> = full.get("tags").and_then(Value::as_array).into_iter().flatten().filter_map(|t| t.get("name").and_then(Value::as_str)).map(|t| t.trim().to_lowercase()).filter(|t| !t.is_empty()).take(MAX_TAGS).collect();
            let mut m = Map::new();
            if !tags.is_empty() && meta.tags(&rel).is_empty() {
                m.insert("tags".into(), json!(tags));
            }
            m.insert("wallhaven".into(), json!({"id": id, "size": Size::key(size), "mode": "adopted"}));
            meta.update(&rel, m);
            meta.save().map_err(|e| e.to_string())?;
            done += 1;
        }
    }
    Ok(done)
}

#[cfg(test)]
mod adopted_tests {
    use super::*;

    #[test]
    fn hand_copied_wallpapers_get_their_tags_a_few_at_a_time_and_stop_on_429() {
        let root = std::env::temp_dir().join(format!("bakin-wh-adopt-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (dest, fx) = (root.join("Wallhaven"), root.join("fx"));
        std::fs::create_dir_all(&dest).unwrap();
        std::fs::create_dir_all(&fx).unwrap();
        for id in ["aa1", "bb2", "cc3"] {
            std::fs::write(dest.join(format!("wallhaven-{id}.jpg")), b"x").unwrap();
        }
        std::fs::write(fx.join("aa1"), r#"{"data": {"tags": [{"name": "Montaña"}]}}"#).unwrap();
        std::fs::write(fx.join("bb2"), r#"{"data": {"tags": [{"name": "mar"}]}}"#).unwrap();
        let f = crate::net::DirFetch { root: fx.clone() };
        assert_eq!(tag_adopted(&f, &dest, 2, Duration::ZERO), Ok(2), "two at a time");
        let m = crate::meta::Meta::load(&dest.join(crate::ids::META_FILE));
        assert_eq!(m.tags("wallhaven-aa1.jpg"), vec!["montaña".to_string()]);
        // cc3 isn't on Wallhaven: remembered, never asked again; the others are done
        assert_eq!(tag_adopted(&f, &dest, 5, Duration::ZERO), Ok(0));
        assert_eq!(tag_adopted(&f, &dest, 5, Duration::ZERO), Ok(0));
        struct TooMany;
        impl Fetch for TooMany {
            fn get(&self, _: &str, _: &mut dyn FnMut(&[u8], Option<u64>) -> Result<(), String>) -> Result<(), String> {
                Err("429: demasiados pedidos".into())
            }
        }
        std::fs::write(dest.join("wallhaven-dd4.jpg"), b"x").unwrap();
        assert!(tag_adopted(&TooMany, &dest, 5, Duration::ZERO).unwrap_err().starts_with("429"), "stops on 429");
        let _ = std::fs::remove_dir_all(&root);
    }
}

// ------------------------------------------------------------------ the search (α7 P1, in Rust)
//
// The same API calls and rules as `bakin/wallhaven.py`: SFW, and «sketchy» only when asked, never
// NSFW (also dropped if the site sent one); one request every 1.5 s across Bakin (the API allows
// 45 a minute), 429 stops. The optional API key comes from Windows' Credential Manager (the same
// entry Python writes; a test copy has its own) and goes only to `wallhaven.cc/api/v1`, in a
// header, never in a URL, an error or a log.

pub const API: &str = "https://wallhaven.cc/api/v1";
pub const CATEGORIES: [&str; 3] = ["general", "anime", "people"];
pub const SORTS: [&str; 6] = ["toplist", "date_added", "relevance", "random", "views", "favorites"];
pub const TOP_RANGES: [&str; 7] = ["1d", "3d", "1w", "1M", "3M", "6M", "1y"];
/// The colour palette the site accepts.
pub const COLORS: [&str; 29] = [
    "660000", "990000", "cc0000", "cc3333", "ea4c88", "993399", "663399", "333399", "0066cc", "0099cc", "66cccc", "77cc33", "669900", "336600", "666600", "999900", "cccc33", "ffff00", "ffcc33", "ff9900",
    "ff6600", "cc6633", "996633", "663300", "000000", "999999", "cccccc", "ffffff", "424153",
];
/// Between two requests to Wallhaven, across the whole app.
pub const MIN_GAP: Duration = Duration::from_millis(1500);

/// The Credential Manager's name for this copy: a test copy (BAKIN_HOME) has its own, so it never
/// reads or overwrites the real one (`wallhaven.key_target`).
pub fn key_target() -> String {
    match std::env::var("BAKIN_HOME") {
        Ok(home) if !home.is_empty() => format!("bakin-wallhaven-test-{}", &sha1_smol::Sha1::from(home.as_bytes()).digest().to_string()[..8]),
        _ => "bakin-wallhaven".into(),
    }
}

/// The saved API key, read each time (it may have just been saved or forgotten), or None.
pub fn api_key() -> Option<String> {
    #[cfg(windows)]
    {
        crate::vault::cred_get(&key_target()).ok().flatten().filter(|k| !k.trim().is_empty())
    }
    #[cfg(not(windows))]
    None
}

static LAST: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);

/// Waits for this request's turn (none with the fixtures: a test copy never goes online).
fn wait_turn() {
    if crate::net::fixtures().is_some() {
        return;
    }
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(t) = *last {
        let gap = MIN_GAP.saturating_sub(t.elapsed());
        if !gap.is_zero() {
            std::thread::sleep(gap);
        }
    }
    *last = Some(std::time::Instant::now());
}

fn encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// An API call: its JSON, or the error said for the user (429 → «más despacio»).
pub fn api_get(fetch: &dyn crate::net::Fetch, path: &str, params: &[(String, String)], key: Option<&str>) -> Result<Value, String> {
    let q: Vec<String> = params.iter().filter(|(_, v)| !v.is_empty()).map(|(k, v)| format!("{k}={}", encode(v))).collect();
    let url = format!("{API}{path}{}{}", if q.is_empty() { "" } else { "?" }, q.join("&"));
    wait_turn();
    let headers: Vec<(&str, &str)> = key.map(|k| vec![("X-API-Key", k)]).unwrap_or_default();
    let body = fetch.get_bytes_with(&url, &headers, 4 << 20).map_err(|e| {
        if e.starts_with("429") {
            "429: Wallhaven pidió ir más despacio (demasiados pedidos). Se reintenta solo en un rato.".to_string()
        } else if e == "HTTP 404" || e == "404" {
            "Ese fondo o esa colección no existe en Wallhaven (o no es pública).".to_string()
        } else if e == "HTTP 401" && key.is_some() {
            "Wallhaven no aceptó la clave de API: revísala en Configuración › Cuentas.".to_string()
        } else if e == "HTTP 401" {
            "Wallhaven pide una cuenta para eso: agrega tu clave de API en Configuración › Cuentas.".to_string()
        } else if let Some(code) = e.strip_prefix("HTTP ") {
            format!("Wallhaven respondió con un error ({code}). Prueba en un rato.")
        } else {
            "No se pudo conectar con Wallhaven: revisa la conexión a internet.".to_string()
        }
    })?;
    serde_json::from_slice(&body).map_err(|_| "Wallhaven devolvió una respuesta que no se entiende.".to_string())
}

fn is_size(s: &str) -> bool {
    s.split_once('x').is_some_and(|(w, h)| (2..=5).contains(&w.len()) && (2..=5).contains(&h.len()) && w.bytes().all(|b| b.is_ascii_digit()) && h.bytes().all(|b| b.is_ascii_digit()))
}

/// What Bakin's dialog (or a pasted search link) asks, as API parameters (`clean_filters`).
/// Purity is only ever SFW, or SFW + sketchy: never NSFW.
pub fn clean_filters(f: &Value) -> Vec<(String, String)> {
    let s = |k: &str| f.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    let bits = match f.get("categories") {
        Some(Value::String(b)) if b.len() == 3 && b.bytes().all(|c| c == b'0' || c == b'1') => b.clone(),
        Some(Value::Array(a)) if !a.is_empty() => CATEGORIES.iter().map(|c| if a.iter().any(|x| x.as_str() == Some(c)) { '1' } else { '0' }).collect(),
        _ => "111".into(),
    };
    let bits = if bits == "000" { "111".to_string() } else { bits };
    let purity = s("purity");
    let sketchy = f.get("sketchy").is_some_and(crate::meta::truthy) || (purity.len() == 3 && purity.as_bytes()[1] == b'1');
    let sorting = Some(s("sorting")).filter(|x| SORTS.contains(&x.as_str())).unwrap_or_else(|| "toplist".into());
    let mut out = vec![
        ("q".to_string(), s("q").split_whitespace().collect::<Vec<_>>().join(" ").chars().take(200).collect::<String>()),
        ("categories".into(), bits),
        ("purity".into(), if sketchy { "110" } else { "100" }.into()),
        ("sorting".into(), sorting.clone()),
        ("order".into(), if s("order") == "asc" { "asc" } else { "desc" }.into()),
    ];
    if sorting == "toplist" {
        let r = s("topRange");
        out.push(("topRange".into(), if TOP_RANGES.contains(&r.as_str()) { r } else { "1M".into() }));
    }
    let seed = s("seed");
    if sorting == "random" && seed.len() == 6 && seed.bytes().all(|b| b.is_ascii_alphanumeric()) {
        out.push(("seed".into(), seed));
    }
    if is_size(&s("atleast")) {
        out.push(("atleast".into(), s("atleast")));
    }
    let ratios: Vec<String> = match f.get("ratios") {
        Some(Value::String(r)) => r.split(',').map(String::from).collect(),
        Some(Value::Array(a)) => a.iter().filter_map(Value::as_str).map(String::from).collect(),
        _ => vec![],
    };
    let ratios: Vec<String> = ratios.into_iter().filter(|r| r.split_once('x').is_some_and(|(a, b)| (1..=3).contains(&a.len()) && (1..=3).contains(&b.len()) && a.bytes().chain(b.bytes()).all(|c| c.is_ascii_digit()))).take(6).collect();
    if !ratios.is_empty() {
        out.push(("ratios".into(), ratios.join(",")));
    }
    let color = s("colors").trim_start_matches('#').to_lowercase();
    if COLORS.contains(&color.as_str()) {
        out.push(("colors".into(), color));
    }
    out
}

/// One wallpaper as the window shows it (`_slim`); None for NSFW, always.
pub fn slim(w: &Value) -> Option<Value> {
    if w.get("purity").and_then(Value::as_str) == Some("nsfw") {
        return None;
    }
    let id = w.get("id").and_then(Value::as_str).filter(|i| valid_id(i))?;
    let path = w.get("path").and_then(Value::as_str).filter(|p| !p.is_empty())?;
    let thumbs = w.get("thumbs").cloned().unwrap_or(Value::Null);
    Some(json!({
        "id": id, "url": w.get("url"), "path": path,
        "thumb": thumbs.get("large").or_else(|| thumbs.get("small")), "small": thumbs.get("small"),
        "width": w.get("dimension_x"), "height": w.get("dimension_y"), "resolution": w.get("resolution"),
        "ratio": w.get("ratio"), "file_size": w.get("file_size"), "file_type": w.get("file_type"),
        "purity": w.get("purity"), "category": w.get("category"), "colors": w.get("colors").cloned().unwrap_or(json!([])),
    }))
}

/// A page of results (`_page`).
pub fn page_of(data: &Value) -> Value {
    let meta = data.get("meta").cloned().unwrap_or(Value::Null);
    let items: Vec<Value> = data.get("data").and_then(Value::as_array).into_iter().flatten().filter_map(slim).collect();
    let n = items.len();
    json!({"items": items, "page": meta.get("current_page").cloned().unwrap_or(json!(1)), "last_page": meta.get("last_page").cloned().unwrap_or(json!(1)),
           "total": meta.get("total").cloned().unwrap_or(json!(n)), "seed": meta.get("seed").cloned().unwrap_or(Value::Null)})
}

/// A search (with the saved key when there is one: «sketchy» and the user's own settings).
pub fn search(fetch: &dyn crate::net::Fetch, filters: &Value, page: u64, key: Option<&str>) -> Result<Value, String> {
    let mut params = clean_filters(filters);
    params.push(("page".into(), page.max(1).to_string()));
    let mut out = page_of(&api_get(fetch, "/search", &params, key)?);
    out["filters"] = Value::Object(params.into_iter().map(|(k, v)| (k, json!(v))).collect());
    Ok(out)
}

fn valid_user(u: &str) -> bool {
    !u.is_empty() && u.chars().count() <= 40 && u.chars().all(|c| c.is_alphanumeric() || c == '_' || c == '.' || c == '-')
}

/// One collection's wallpapers (a private one needs the key).
pub fn collection(fetch: &dyn crate::net::Fetch, user: &str, cid: &str, page: u64, sketchy: bool, key: Option<&str>) -> Result<Value, String> {
    if !valid_user(user) || cid.is_empty() || !cid.bytes().all(|b| b.is_ascii_digit()) {
        return Err("Ese enlace de colección no es válido.".into());
    }
    let params = vec![("purity".to_string(), if sketchy { "110" } else { "100" }.to_string()), ("page".into(), page.max(1).to_string())];
    Ok(page_of(&api_get(fetch, &format!("/collections/{}/{cid}", encode(user)), &params, key)?))
}

/// The user's own collections, private ones too (needs the key).
pub fn my_collections(fetch: &dyn crate::net::Fetch, key: Option<&str>) -> Result<Vec<Value>, String> {
    let Some(key) = key else { return Err("Para ver tus colecciones agrega tu clave de API en Configuración › Cuentas.".into()) };
    let v = api_get(fetch, "/collections", &[], Some(key))?;
    Ok(v.get("data")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|c| c.get("id").is_some_and(|i| !i.is_null()))
        .map(|c| {
            let id = c["id"].as_u64().map(|n| n.to_string()).or_else(|| c["id"].as_str().map(String::from)).unwrap_or_default();
            json!({"id": id, "label": c.get("label").and_then(Value::as_str).unwrap_or(""), "count": c.get("count").and_then(Value::as_u64).unwrap_or(0), "public": c.get("public").is_some_and(crate::meta::truthy)})
        })
        .collect())
}

/// `check_key`: Ok only when it looks like a key and Wallhaven accepts it (one `/settings` call).
/// The key goes only in the `X-API-Key` header, never in an answer or a message.
pub fn check_key(fetch: &dyn crate::net::Fetch, key: &str) -> Result<(), String> {
    if !(20..=64).contains(&key.len()) || !key.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return Err("Esa no parece una clave de API de Wallhaven (se copia de wallhaven.cc › Settings › Account).".into());
    }
    api_get(fetch, "/settings", &[], Some(key)).map(|_| ())
}

/// One job never takes more than this many wallpapers (`MAX_PER_JOB`).
pub const MAX_PER_JOB: u64 = 500;

fn job_id(id: &str) -> bool {
    (4..=10).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
}

fn decode_query(q: &str) -> Vec<(String, String)> {
    let dec = |s: &str| {
        let b = s.as_bytes();
        let (mut out, mut i) = (Vec::new(), 0);
        while i < b.len() {
            match b[i] {
                b'+' => out.push(b' '),
                b'%' if i + 2 < b.len() => {
                    match u8::from_str_radix(std::str::from_utf8(&b[i + 1..i + 3]).unwrap_or("zz"), 16) {
                        Ok(v) => {
                            out.push(v);
                            i += 2;
                        }
                        Err(_) => out.push(b'%'),
                    }
                }
                c => out.push(c),
            }
            i += 1;
        }
        String::from_utf8_lossy(&out).into_owned()
    };
    q.split(['&', ';']).filter(|p| !p.is_empty()).filter_map(|p| {
        let (k, v) = p.split_once('=')?;
        let v = dec(v);
        (!v.is_empty()).then(|| (dec(k), v))
    }).collect()
}

/// A pasted Wallhaven link (`parse_url`): one wallpaper, a search, or a public collection.
pub fn parse_url(url: &str) -> Option<Value> {
    let u = url.trim();
    let low = u.to_ascii_lowercase();
    let mut at = 0;
    for p in ["https://", "http://"] {
        if low.starts_with(p) {
            at = p.len();
            break;
        }
    }
    if low[at..].starts_with("www.") {
        at += 4;
    }
    let (rest, lrest) = (&u[at..], &low[at..]);
    for p in ["wallhaven.cc/w/", "whvn.cc/"] {
        if let Some(tail) = lrest.strip_prefix(p) {
            let id: String = tail.chars().take_while(|c| c.is_ascii_alphanumeric()).take(10).collect();
            return (id.len() >= 4).then(|| json!({"type": "wallpaper", "id": id}));
        }
    }
    if let Some(tail) = lrest.strip_prefix("w.wallhaven.cc/full/") {
        let two: String = tail.chars().take(2).collect();
        if two.len() == 2 && two.chars().all(|c| c.is_alphanumeric() || c == '_') {
            if let Some(t) = tail[two.len()..].strip_prefix("/wallhaven-") {
                let id: String = t.chars().take_while(|c| c.is_ascii_alphanumeric()).take(10).collect();
                return (id.len() >= 4).then(|| json!({"type": "wallpaper", "id": id}));
            }
        }
        return None;
    }
    let (path, lpath) = (rest.strip_prefix("wallhaven.cc/")?, lrest.strip_prefix("wallhaven.cc/")?);
    if lpath.starts_with("user/") {
        let tail = &path[5..];
        let user: String = tail.chars().take_while(|c| c.is_alphanumeric() || *c == '_' || *c == '.' || *c == '-').collect();
        let after = &tail[user.len()..];
        let id: String = after.strip_prefix("/favorites/")?.chars().take_while(char::is_ascii_digit).collect();
        return (valid_user(&user) && !id.is_empty()).then(|| json!({"type": "collection", "user": user, "id": id}));
    }
    for (page, sorting) in [("search", ""), ("toplist", "toplist"), ("latest", "date_added"), ("hot", "views"), ("random", "random")] {
        let Some(tail) = lpath.strip_prefix(page) else { continue };
        if !(tail.is_empty() || tail.starts_with('/') || tail.starts_with('?') || tail.starts_with('#')) {
            continue;
        }
        let tail = &path[page.len()..];
        let tail = tail.strip_prefix('/').unwrap_or(tail);
        let query = tail.strip_prefix('?').map(|q| q.split('#').next().unwrap_or("")).unwrap_or("");
        let mut params: Map<String, Value> = Map::new();
        for (k, v) in decode_query(query) {
            params.insert(k, json!(v));
        }
        if !sorting.is_empty() && !params.contains_key("sorting") {
            params.insert("sorting".into(), json!(sorting));
        }
        let filters: Map<String, Value> = clean_filters(&Value::Object(params)).into_iter().map(|(k, v)| (k, json!(v))).collect();
        return Some(json!({"type": "search", "filters": filters}));
    }
    None
}

/// A job's folder name when it has no label (`label_for`).
pub fn label_for(job: &Value) -> String {
    let s = |k: &str| job.get(k).map(|v| v.as_str().map(String::from).unwrap_or_else(|| v.to_string())).unwrap_or_default();
    match job.get("type").and_then(Value::as_str) {
        Some("wallpaper") => return "Fondos sueltos".into(),
        Some("collection") => return format!("{} - colección {}", s("user"), s("id")),
        _ => {}
    }
    let f = job.get("filters").cloned().unwrap_or(json!({}));
    if let Some(q) = f.get("q").and_then(Value::as_str).filter(|q| !q.is_empty()) {
        return q.to_string();
    }
    match f.get("sorting").and_then(Value::as_str) {
        Some("toplist") => "Populares",
        Some("date_added") => "Recientes",
        Some("random") => "Al azar",
        Some("views") => "Más vistos",
        Some("favorites") => "Favoritos",
        _ => "Búsqueda",
    }
    .into()
}

/// A Wallhaven job as a pasted link or a follow asks it, checked (`_clean_wallhaven_job`).
pub fn clean_job(job: &Value, options_limit: u64) -> Result<Value, String> {
    let s = |k: &str| job.get(k).map(|v| v.as_str().map(String::from).unwrap_or_else(|| if v.is_null() { String::new() } else { v.to_string() })).unwrap_or_default();
    let kind = s("type");
    let mut clean = match kind.as_str() {
        "wallpaper" if job_id(&s("id")) => json!({"type": "wallpaper", "id": s("id")}),
        "ids" => {
            let mut ids: Vec<String> = Vec::new();
            for i in job.get("ids").and_then(Value::as_array).into_iter().flatten() {
                let i = i.as_str().map(String::from).unwrap_or_else(|| i.to_string());
                if job_id(&i) && !ids.contains(&i) {
                    ids.push(i);
                }
            }
            if ids.is_empty() {
                return Err("Elige al menos un fondo.".into());
            }
            ids.truncate(MAX_PER_JOB as usize);
            json!({"type": "ids", "ids": ids})
        }
        "search" => {
            let f: Map<String, Value> = clean_filters(job.get("filters").unwrap_or(&Value::Null)).into_iter().map(|(k, v)| (k, json!(v))).collect();
            json!({"type": "search", "filters": f})
        }
        "collection" if valid_user(&s("user")) && !s("id").is_empty() && s("id").bytes().all(|b| b.is_ascii_digit()) => {
            json!({"type": "collection", "user": s("user"), "id": s("id"), "sketchy": job.get("sketchy").is_some_and(crate::meta::truthy)})
        }
        _ => return Err("Ese pedido de Wallhaven no es válido.".into()),
    };
    let asked = job.get("limit").and_then(|v| v.as_u64().or_else(|| v.as_str().and_then(|x| x.parse().ok()))).filter(|n| *n > 0).unwrap_or(options_limit);
    let limit = if asked > 0 { asked } else if kind == "search" || kind == "collection" { 24 } else { 0 };
    if limit > 0 {
        clean["limit"] = json!(limit.clamp(1, MAX_PER_JOB));
    }
    let label = job.get("label").and_then(Value::as_str).filter(|l| !l.is_empty()).map(String::from).unwrap_or_else(|| label_for(&clean));
    clean["label"] = json!(safe_name(&label));
    Ok(clean)
}

/// A Wallhaven user name (`[\w.-]{1,40}`), the one that goes with the key.
pub fn valid_user_name(user: &str) -> bool {
    valid_user(user)
}

#[cfg(test)]
mod search_tests {
    use super::*;
    use std::sync::Mutex;

    /// Answers one saved page and remembers the URLs and headers it was asked for.
    struct Spy {
        body: String,
        asked: Mutex<Vec<(String, Vec<(String, String)>)>>,
    }
    impl crate::net::Fetch for Spy {
        fn get(&self, url: &str, sink: &mut dyn FnMut(&[u8], Option<u64>) -> Result<(), String>) -> Result<(), String> {
            self.get_with(url, &[], sink)
        }
        fn get_with(&self, url: &str, headers: &[(&str, &str)], sink: &mut dyn FnMut(&[u8], Option<u64>) -> Result<(), String>) -> Result<(), String> {
            self.asked.lock().unwrap().push((url.to_string(), headers.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()));
            sink(self.body.as_bytes(), None)
        }
    }

    fn page() -> String {
        json!({"data": [
            {"id": "abc123", "path": "https://w.wallhaven.cc/full/ab/wallhaven-abc123.jpg", "purity": "sfw", "dimension_x": 3840, "dimension_y": 2160, "thumbs": {"large": "https://th.wallhaven.cc/lg/ab/abc123.jpg", "small": "https://th.wallhaven.cc/small/ab/abc123.jpg"}},
            {"id": "nope11", "path": "https://w.wallhaven.cc/full/no/wallhaven-nope11.jpg", "purity": "nsfw"},
            {"id": "spicy1", "path": "https://w.wallhaven.cc/full/sp/wallhaven-spicy1.png", "purity": "sketchy"}
        ], "meta": {"current_page": 1, "last_page": 3, "total": 50}})
        .to_string()
    }

    #[test]
    fn filters_are_cleaned_like_python_and_never_nsfw() {
        let p = |f: Value| clean_filters(&f).into_iter().collect::<std::collections::BTreeMap<_, _>>();
        let f = p(json!({"q": "  montañas   nieve ", "categories": ["anime"], "sketchy": true, "purity": "111", "sorting": "random", "seed": "abc123", "atleast": "1920x1080", "ratios": ["16x9", "bad", "9x16"], "colors": "#0066CC"}));
        assert_eq!(f["q"], "montañas nieve");
        assert_eq!(f["categories"], "010");
        assert_eq!(f["purity"], "110", "sketchy at most, never NSFW");
        assert_eq!(f["seed"], "abc123");
        assert_eq!(f["ratios"], "16x9,9x16");
        assert_eq!(f["colors"], "0066cc");
        let d = p(json!({"categories": [], "purity": "001"}));
        assert_eq!((d["categories"].as_str(), d["purity"].as_str(), d["sorting"].as_str(), d["topRange"].as_str()), ("111", "100", "toplist", "1M"));
        assert!(!p(json!({"colors": "123456"})).contains_key("colors"));
    }

    #[test]
    fn a_search_drops_nsfw_and_the_key_goes_only_in_a_header() {
        let spy = Spy { body: page(), asked: Mutex::new(vec![]) };
        let r = search(&spy, &json!({"q": "a b", "sketchy": true}), 2, Some("SECRETKEY123456789012")).unwrap();
        let ids: Vec<&str> = r["items"].as_array().unwrap().iter().map(|i| i["id"].as_str().unwrap()).collect();
        assert_eq!(ids, ["abc123", "spicy1"]);
        assert_eq!(r["items"][0]["thumb"], "https://th.wallhaven.cc/lg/ab/abc123.jpg");
        assert_eq!((r["last_page"].as_u64(), r["total"].as_u64()), (Some(3), Some(50)));
        let asked = spy.asked.lock().unwrap();
        let (url, headers) = &asked[0];
        assert!(url.starts_with("https://wallhaven.cc/api/v1/search?q=a+b&"), "{url}");
        assert!(url.contains("purity=110") && url.contains("page=2"));
        assert!(!url.contains("SECRET"), "never in the URL");
        assert_eq!(headers, &vec![("X-API-Key".to_string(), "SECRETKEY123456789012".to_string())]);
        drop(asked);
        let spy2 = Spy { body: page(), asked: Mutex::new(vec![]) };
        search(&spy2, &json!({}), 1, None).unwrap();
        assert!(spy2.asked.lock().unwrap()[0].1.is_empty(), "no key, no header");
    }

    #[test]
    fn collections_and_errors_never_carry_the_key() {
        let spy = Spy { body: json!({"data": [{"id": 7, "label": "Mías", "count": 3, "public": 0}, {"id": null}]}).to_string(), asked: Mutex::new(vec![]) };
        assert!(my_collections(&spy, None).is_err(), "needs the key");
        let c = my_collections(&spy, Some("k")).unwrap();
        assert_eq!(c, vec![json!({"id": "7", "label": "Mías", "count": 3, "public": false})]);
        assert!(collection(&spy, "no válido!", "7", 1, false, None).is_err());
        assert!(collection(&spy, "user", "7a", 1, false, None).is_err());
        struct Code(&'static str);
        impl crate::net::Fetch for Code {
            fn get(&self, _: &str, _: &mut dyn FnMut(&[u8], Option<u64>) -> Result<(), String>) -> Result<(), String> {
                Err(self.0.into())
            }
        }
        assert!(search(&Code("429: demasiados pedidos"), &json!({}), 1, None).unwrap_err().starts_with("429"));
        assert!(search(&Code("HTTP 401"), &json!({}), 1, Some("k")).unwrap_err().contains("no aceptó la clave"));
        let e = search(&Code("sin conexión: x"), &json!({}), 1, Some("TOPSECRET")).unwrap_err();
        assert!(!e.contains("TOPSECRET"));
    }

    #[test]
    fn a_key_is_checked_once_and_never_said() {
        struct Code(&'static str);
        impl crate::net::Fetch for Code {
            fn get(&self, _: &str, _: &mut dyn FnMut(&[u8], Option<u64>) -> Result<(), String>) -> Result<(), String> {
                Err(self.0.into())
            }
        }
        // test_wallhaven.py::check_key: the shape first (no request), then Wallhaven's word
        let short = check_key(&Code("unused"), "abc").unwrap_err();
        assert!(short.contains("no parece una clave"));
        let key = "A1b2C3d4E5f6G7h8I9j0K1";
        let e = check_key(&Code("HTTP 401"), key).unwrap_err();
        assert!(e.contains("no aceptó la clave") && !e.contains(key));
        assert!(check_key(&Code("429: x"), key).unwrap_err().starts_with("429"));
        let ok = Spy { body: "{\"data\": {}}".into(), asked: Mutex::new(vec![]) };
        check_key(&ok, key).unwrap();
        let asked = ok.asked.lock().unwrap();
        assert!(asked[0].0.ends_with("/settings") && !asked[0].0.contains(key));
        assert_eq!(asked[0].1, vec![("X-API-Key".to_string(), key.to_string())]);
        assert!(valid_user_name("ana.b-c_1") && !valid_user_name("no válido!") && !valid_user_name(""));
    }

    #[test]
    fn pasted_links_and_follows_make_the_same_jobs_as_python() {
        // test_wallhaven.py::test_links and ::test_a_search_link_keeps_its_filters_but_never_nsfw
        assert_eq!(parse_url("https://wallhaven.cc/w/94x38z"), Some(json!({"type": "wallpaper", "id": "94x38z"})));
        assert_eq!(parse_url("whvn.cc/94X38Z"), Some(json!({"type": "wallpaper", "id": "94x38z"})));
        assert_eq!(parse_url("https://w.wallhaven.cc/full/94/wallhaven-94x38z.jpg"), Some(json!({"type": "wallpaper", "id": "94x38z"})));
        assert_eq!(parse_url("https://wallhaven.cc/user/Someone/favorites/123"), Some(json!({"type": "collection", "user": "Someone", "id": "123"})));
        assert_eq!(parse_url("https://example.com/w/94x38z"), None);
        assert_eq!(parse_url("https://wallhaven.cc/user/Someone"), None);
        let s = parse_url("https://wallhaven.cc/search?q=space+sky&categories=110&purity=111&sorting=views").unwrap();
        assert_eq!((s["type"].as_str(), s["filters"]["q"].as_str(), s["filters"]["categories"].as_str()), (Some("search"), Some("space sky"), Some("110")));
        assert_eq!((s["filters"]["purity"].as_str(), s["filters"]["sorting"].as_str()), (Some("110"), Some("views")), "never NSFW");
        assert_eq!(parse_url("https://wallhaven.cc/latest").unwrap()["filters"]["sorting"], "date_added");
        assert_eq!(parse_url("wallhaven.cc/search?q=%C3%B1and%C3%BA").unwrap()["filters"]["q"], "ñandú");
        // _clean_wallhaven_job: the limit, the label, what isn't a job
        let w = clean_job(&parse_url("https://wallhaven.cc/w/94x38z").unwrap(), 0).unwrap();
        assert_eq!(w, json!({"type": "wallpaper", "id": "94x38z", "label": "Fondos sueltos"}));
        let c = clean_job(&json!({"type": "collection", "user": "Someone", "id": 123}), 0).unwrap();
        assert_eq!((c["limit"].as_u64(), c["label"].as_str(), c["sketchy"].as_bool()), (Some(24), Some("Someone - colección 123"), Some(false)));
        let q = clean_job(&json!({"type": "search", "filters": {"q": "a/b"}, "limit": 9000}), 0).unwrap();
        assert_eq!((q["limit"].as_u64(), q["label"].as_str()), (Some(MAX_PER_JOB), Some("a b")));
        let ids = clean_job(&json!({"type": "ids", "ids": ["abcd", "abcd", "NOPE", "x"]}), 0).unwrap();
        assert_eq!(ids["ids"], json!(["abcd"]));
        assert!(clean_job(&json!({"type": "ids", "ids": []}), 0).unwrap_err().contains("al menos un fondo"));
        assert!(clean_job(&json!({"type": "nsfw"}), 0).is_err());
    }
}