//! Thumbnails (PLAN-1.0 A7; OPT A2, E4, E5, H1): what `bakin/library.py`
//! `thumb_file` makes, in Rust, in the same cache, so the thumbnails Python
//! already made are used as they are and Python uses the ones Rust makes.
//!
//! * **Cache**: `<data>/thumbs/<key[:2]>/<key>.jpg`, key = sha1(`"path|size|mtime|px"`)
//!   (`size` in bytes, `mtime` truncated to seconds, as `covers.rs` and `ids` do). A square
//!   box (`Size::Fit(px)`) is exactly Python's: the picture fits in `px`×`px` keeping its
//!   shape, a song's 16:9 cover is cut to its square middle first, JPEG quality 88 for
//!   covers and 82 for photos; never made bigger than the original. `Size::Fill(w, h)` (the
//!   grid's 16:9 tiles) is new: cut to the tile's shape, then exactly `w`×`h`; its key
//!   ends in `|WxH`, which Python never asks for.
//! * **Sizes in physical pixels, by use** ([`size_for`]): a list row's 36 logical px × the
//!   monitor's scale, a grid tile 224×126 × scale, the player and the Windows media
//!   overlay 320 (what the cache already holds). Never the original (OPT A2).
//! * **Fast**: a JPEG is scaled down while it is decoded (PIL's `draft`, with
//!   jpeg-decoder's IDCT scaling and the same factor PIL picks), then resized with
//!   `fast_image_resize` (Catmull-Rom = PIL's bicubic). A smaller size is made from a
//!   bigger thumbnail already in the cache when there is one (as Python does).
//! * **A song's cover** comes from its tags with lofty (`audiotags.cover`: FLAC's first
//!   picture, ID3's front cover or else the first, MP4 `covr`, Vorbis/Opus pictures).
//! * **[`Pool`]**: 2 threads at below-normal priority, newest request first (what is on
//!   screen now beats what scrolled past), each request cancellable until it is done.
//! * **[`prune`]**: the cache keeps under ~300 MB (least recently used first; a thumbnail
//!   used is touched at most once a day) and drops thumbnails of files that are gone.

use std::collections::HashSet;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use fast_image_resize as fr;
use image::{ImageFormat, RgbImage};

/// `library.THUMB_PX`: photos in today's grid.
pub const THUMB_PX: u32 = 420;
/// Covers for the player and the Windows media overlay (SMTC).
pub const COVER_PX: u32 = 320;
/// Today's list rows (the web UI's 96 px covers).
pub const ROW_PX: u32 = 96;
/// The sizes Python makes; a smaller one can be cut from them.
pub const PYTHON_SIZES: [u32; 3] = [ROW_PX, COVER_PX, THUMB_PX];
/// `library.THUMBABLE` and `library.AUDIO`.
pub const THUMBABLE: [&str; 9] = ["jpg", "jpeg", "png", "webp", "gif", "bmp", "tif", "tiff", "jfif"];
pub const AUDIO: [&str; 11] = ["mp3", "wav", "flac", "m4a", "aac", "ogg", "oga", "opus", "wma", "aif", "aiff"];
/// The cache's cap (OPT E5: it grew without limit, 108 MB in the user's Bakin).
pub const CACHE_CAP_BYTES: u64 = 300 * 1024 * 1024;
/// PIL refuses pictures over 2 × `MAX_IMAGE_PIXELS` (a decompression bomb): so do we.
pub const MAX_PIXELS: u64 = 2 * 89_478_485;
/// A used thumbnail's file time is moved forward at most this often (it is the LRU's clock).
const TOUCH_EVERY: Duration = Duration::from_secs(24 * 3600);
/// [`prune`] never deletes what was written this recently as an orphan (a library not yet re-read).
const ORPHAN_GRACE: Duration = Duration::from_secs(3600);

/// How big a thumbnail is, in physical pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Size {
    /// Fits in a `px`×`px` square keeping its shape (Python's only kind).
    Fit(u32),
    /// Cut to `w`:`h` around the middle, then exactly `w`×`h` (never enlarged).
    Fill(u32, u32),
}

impl Size {
    /// The last part of the cache key.
    pub fn tag(&self) -> String {
        match self {
            Size::Fit(px) => px.to_string(),
            Size::Fill(w, h) => format!("{w}x{h}"),
        }
    }

    /// The box the result must cover (for choosing how much to scale while decoding).
    fn target(&self) -> (u32, u32) {
        match *self {
            Size::Fit(px) => (px, px),
            Size::Fill(w, h) => (w, h),
        }
    }
}

/// Where a thumbnail is drawn (OPT H1; desktop/proto/list/RESULTS.md recommendation 1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Use {
    /// A song row's cover: 36 logical px.
    Row,
    /// A photo tile: 224×126 logical px (16:9).
    Grid,
    /// The player and the media overlay: 320 px whatever the scale (the cached size).
    Player,
}

/// The size to ask for, in physical pixels, at a monitor scale (1.0 = 100 %, 1.5 = 150 %).
pub fn size_for(use_: Use, scale: f32) -> Size {
    let scale = if scale.is_finite() && scale > 0.0 { scale } else { 1.0 };
    let px = |logical: f32| ((logical * scale).round() as u32).max(1);
    match use_ {
        Use::Row => Size::Fit(px(36.0)),
        Use::Grid => Size::Fill(px(224.0), px(126.0)),
        Use::Player => Size::Fit(COVER_PX),
    }
}

/// What the key is made of: an item of the library as `library.scan` lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    /// `str(path)`, exactly as the library lists it (backslashes on Windows).
    pub path: String,
    pub size: u64,
    /// Seconds, truncated (Python's `int(st_mtime)`).
    pub mtime: u64,
    /// `kind == "audio"`: the picture is the cover in its tags.
    pub audio: bool,
}

impl Item {
    /// The item for a file on disk (None if it can't be read).
    pub fn of(path: &Path) -> Option<Item> {
        let meta = std::fs::metadata(path).ok()?;
        let mtime = meta.modified().ok()?.duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        Some(Item { path: path.to_string_lossy().into_owned(), size: meta.len(), mtime, audio: AUDIO.contains(&ext(&path.to_string_lossy()).as_str()) })
    }

    fn ext(&self) -> String {
        ext(&self.path)
    }

    /// Python makes a thumbnail only of a picture or a song.
    pub fn thumbable(&self) -> bool {
        self.audio || THUMBABLE.contains(&self.ext().as_str())
    }
}

fn ext(path: &str) -> String {
    let name = path.rsplit(['\\', '/']).next().unwrap_or(path);
    name.rsplit_once('.').map(|(_, e)| e.to_lowercase()).unwrap_or_default()
}

/// sha1(`"path|size|mtime|px"`), as `library.thumb_path`.
pub fn key(item: &Item, size: Size) -> String {
    sha1_smol::Sha1::from(format!("{}|{}|{}|{}", item.path, item.size, item.mtime, size.tag())).digest().to_string()
}

/// `<data>/thumbs/<key[:2]>/<key>.jpg`.
pub fn cache_path(data_dir: &Path, item: &Item, size: Size) -> PathBuf {
    path_of_key(data_dir, &key(item, size))
}

fn path_of_key(data_dir: &Path, key: &str) -> PathBuf {
    data_dir.join("thumbs").join(&key[..2]).join(format!("{key}.jpg"))
}

#[derive(Debug)]
pub enum Error {
    /// Not a picture nor a song (Python returns "").
    NotThumbable,
    /// A song without a cover in its tags.
    NoCover,
    Decode(String),
    Io(std::io::Error),
    Cancelled,
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::NotThumbable => write!(f, "not a picture nor a song"),
            Error::NoCover => write!(f, "no cover"),
            Error::Decode(e) => write!(f, "can't decode: {e}"),
            Error::Io(e) => write!(f, "{e}"),
            Error::Cancelled => write!(f, "cancelled"),
        }
    }
}

impl std::error::Error for Error {}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Error::Io(e)
    }
}

/// A thumbnail: its pixels (RGB, for drawing) and its file in the cache.
#[derive(Debug)]
pub struct Thumb {
    pub image: RgbImage,
    pub file: PathBuf,
}

impl Thumb {
    /// BGRA with opaque alpha, the order GPUI's `RenderImage` wants.
    pub fn to_bgra(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.image.as_raw().len() / 3 * 4);
        for p in self.image.pixels() {
            out.extend_from_slice(&[p[2], p[1], p[0], 255]);
        }
        out
    }
}

/// `library.thumb_file`: the thumbnail's file in the cache, made if needed.
pub fn thumb_file(data_dir: &Path, item: &Item, size: Size) -> Result<PathBuf, Error> {
    let cache = cache_path(data_dir, item, size);
    if cache.is_file() {
        touch(&cache, SystemTime::now());
        return Ok(cache);
    }
    let image = render(data_dir, item, size, &|| false)?;
    write_cache(&cache, &image, item.audio)?;
    Ok(cache)
}

/// The thumbnail with its pixels: read from the cache, or made and saved there.
/// `cancelled` is asked between the slow steps.
pub fn thumb(data_dir: &Path, item: &Item, size: Size, cancelled: &dyn Fn() -> bool) -> Result<Thumb, Error> {
    let cache = cache_path(data_dir, item, size);
    if cancelled() {
        return Err(Error::Cancelled);
    }
    let t = crate::perf::enabled().then(std::time::Instant::now);
    if let Ok(bytes) = std::fs::read(&cache) {
        if let Ok(img) = image::load_from_memory_with_format(&bytes, ImageFormat::Jpeg) {
            touch(&cache, SystemTime::now());
            if let Some(t) = t {
                crate::perf::sample("thumb.cached", t.elapsed().as_secs_f64() * 1000.0);
            }
            return Ok(Thumb { image: img.into_rgb8(), file: cache });
        }
    }
    let image = render(data_dir, item, size, cancelled)?;
    if cancelled() {
        return Err(Error::Cancelled);
    }
    write_cache(&cache, &image, item.audio)?;
    if let Some(t) = t {
        crate::perf::sample(if item.audio { "thumb.make_cover" } else { "thumb.make" }, t.elapsed().as_secs_f64() * 1000.0);
    }
    Ok(Thumb { image, file: cache })
}

/// Make the thumbnail's pixels without looking at or writing the cache entry for `size`
/// (a bigger thumbnail already cached is still used as the source, as Python does).
pub fn render(data_dir: &Path, item: &Item, size: Size, cancelled: &dyn Fn() -> bool) -> Result<RgbImage, Error> {
    if !item.thumbable() {
        return Err(Error::NotThumbable);
    }
    let (tw, th) = size.target();
    // a bigger thumbnail already made: shrinking it is quick
    let bigger = bigger_cached(data_dir, item, size);
    let mut img = match &bigger {
        Some(path) => decode(&std::fs::read(path)?, (tw * 2, th * 2))?,
        None if item.audio => {
            let art = cover(Path::new(&item.path)).ok_or(Error::NoCover)?;
            decode(&art, (tw * 2, th * 2))?
        }
        None => decode(&std::fs::read(&item.path)?, (tw * 2, th * 2))?,
    };
    if cancelled() {
        return Err(Error::Cancelled);
    }
    if item.audio {
        // YouTube thumbnails are 16:9 with bars: keep the square middle
        let (w, h) = img.dimensions();
        if w as f64 > h as f64 * 1.2 {
            img = image::imageops::crop_imm(&img, (w - h) / 2, 0, h, h).to_image();
        }
    }
    let (w, h) = img.dimensions();
    Ok(match size {
        Size::Fit(px) => match pil_thumbnail_size(w, h, px) {
            Some((nw, nh)) => resize(img, (0, 0, w, h), nw, nh)?,
            None => img,
        },
        Size::Fill(fw, fh) => {
            let (cx, cy, cw, ch) = fill_crop(w, h, fw, fh);
            let (nw, nh) = if cw < fw || ch < fh { (cw, ch) } else { (fw, fh) };
            resize(img, (cx, cy, cw, ch), nw, nh)?
        }
    })
}

/// The cached thumbnail to cut this one from: Python's 320 then 420 (and today's 96 for
/// a size at most half of it), only if it is at least as big as what is asked.
fn bigger_cached(data_dir: &Path, item: &Item, size: Size) -> Option<PathBuf> {
    let (tw, th) = size.target();
    let mut candidates: Vec<u32> = Vec::new();
    if tw.max(th) * 2 <= ROW_PX {
        candidates.push(ROW_PX);
    }
    candidates.extend([COVER_PX, THUMB_PX]);
    candidates.into_iter().filter(|&px| Size::Fit(px) != size).find_map(|px| {
        let path = cache_path(data_dir, item, Size::Fit(px));
        match size {
            Size::Fit(want) => (px > want && path.is_file()).then_some(path),
            // the box must cover the tile (a tall photo's 420 is too narrow for a wide tile)
            Size::Fill(fw, fh) => {
                let (w, h) = jpeg_size(&path)?;
                (w >= fw && h >= fh).then_some(path)
            }
        }
    })
}

fn jpeg_size(path: &Path) -> Option<(u32, u32)> {
    image::ImageReader::open(path).ok()?.with_guessed_format().ok()?.into_dimensions().ok()
}

/// Move a used thumbnail's time forward (the LRU's clock), at most once a day.
fn touch(path: &Path, now: SystemTime) {
    let old = std::fs::metadata(path).and_then(|m| m.modified()).ok();
    if old.is_some_and(|t| now.duration_since(t).unwrap_or_default() < TOUCH_EVERY) {
        return;
    }
    if let Ok(f) = std::fs::OpenOptions::new().append(true).open(path) {
        let _ = f.set_modified(now);
    }
}

/// Write the JPEG atomically (a temporary file, then a rename): Python may read it meanwhile.
fn write_cache(path: &Path, img: &RgbImage, audio: bool) -> Result<(), Error> {
    let data = encode_jpeg(img, if audio { 88 } else { 82 })?;
    let dir = path.parent().expect("thumbs/<xx>/");
    std::fs::create_dir_all(dir)?;
    let mut tmp = tempfile::Builder::new().prefix(".thumb").suffix(".tmp").tempfile_in(dir)?;
    tmp.write_all(&data)?;
    tmp.persist(path).map_err(|e| Error::Io(e.error))?;
    Ok(())
}

pub fn encode_jpeg(img: &RgbImage, quality: u8) -> Result<Vec<u8>, Error> {
    let mut out = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, quality)
        .encode_image(img)
        .map_err(|e| Error::Decode(e.to_string()))?;
    Ok(out)
}

// ------------------------------------------------------------------ decoding

fn limits() -> image::Limits {
    let mut l = image::Limits::default();
    l.max_image_width = Some(65_535);
    l.max_image_height = Some(65_535);
    l.max_alloc = Some(MAX_PIXELS * 4);
    l
}

/// PIL's `draft("RGB", (rw, rh))` factor for a JPEG of `w`×`h`: the biggest of 8, 4, 2, 1
/// that leaves it at least `rw`×`rh`.
pub fn pil_draft_scale(w: u32, h: u32, rw: u32, rh: u32) -> u32 {
    let scale = (w / rw.max(1)).min(h / rh.max(1));
    [8, 4, 2, 1].into_iter().find(|&i| scale >= i).unwrap_or(1)
}

/// Decode a picture to RGB; a JPEG at least `draft` big is scaled down while decoding,
/// by the factor PIL's `draft` would use (the same size, so the same thumbnail size).
pub fn decode(bytes: &[u8], draft: (u32, u32)) -> Result<RgbImage, Error> {
    if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        if let Some(img) = decode_jpeg_scaled(bytes, draft)? {
            return Ok(img);
        }
    }
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format()?;
    reader.limits(limits());
    let img = reader.decode().map_err(|e| Error::Decode(e.to_string()))?;
    if img.width() as u64 * img.height() as u64 > MAX_PIXELS {
        return Err(Error::Decode("too big".into()));
    }
    Ok(img.into_rgb8())
}

/// A JPEG scaled by 1/2, 1/4 or 1/8 while decoding; None when it isn't scaled (zune-jpeg,
/// through `image`, is faster at full size) or isn't plain grey/RGB (CMYK: `image` does it).
fn decode_jpeg_scaled(bytes: &[u8], (rw, rh): (u32, u32)) -> Result<Option<RgbImage>, Error> {
    let mut d = jpeg_decoder::Decoder::new(bytes);
    d.read_info().map_err(|e| Error::Decode(e.to_string()))?;
    let Some(info) = d.info() else { return Ok(None) };
    let (w, h) = (info.width as u32, info.height as u32);
    if w as u64 * h as u64 > MAX_PIXELS {
        return Err(Error::Decode("too big".into()));
    }
    let i = pil_draft_scale(w, h, rw, rh);
    let gray = match info.pixel_format {
        jpeg_decoder::PixelFormat::L8 => true,
        jpeg_decoder::PixelFormat::RGB24 => false,
        _ => return Ok(None),
    };
    if i == 1 {
        return Ok(None);
    }
    let (sw, sh) = (w.div_ceil(i), h.div_ceil(i));
    let (ow, oh) = d.scale(sw as u16, sh as u16).map_err(|e| Error::Decode(e.to_string()))?;
    let px = d.decode().map_err(|e| Error::Decode(e.to_string()))?;
    let (ow, oh) = (ow as u32, oh as u32);
    let rgb = if gray { px.iter().flat_map(|&v| [v, v, v]).collect() } else { px };
    RgbImage::from_raw(ow, oh, rgb).map(Some).ok_or_else(|| Error::Decode("short image".into()))
}

/// `Image.thumbnail((px, px))`'s size, or None when it already fits (PIL never enlarges).
pub fn pil_thumbnail_size(w: u32, h: u32, px: u32) -> Option<(u32, u32)> {
    let (x, y) = (px as f64, px as f64);
    if x >= w as f64 && y >= h as f64 {
        return None;
    }
    let aspect = w as f64 / h as f64;
    // max(min(floor(n), ceil(n), key=key), 1): the floor wins a tie
    let round_aspect = |n: f64, key: &dyn Fn(f64) -> f64| -> f64 {
        let (f, c) = (n.floor(), n.ceil());
        (if key(c) < key(f) { c } else { f }).max(1.0)
    };
    let (nx, ny) = if x / y >= aspect {
        (round_aspect(y * aspect, &|n| (aspect - n / y).abs()), y)
    } else {
        (x, round_aspect(x / aspect, &|n| if n == 0.0 { 0.0 } else { (aspect - x / n).abs() }))
    };
    Some((nx as u32, ny as u32))
}

/// The middle part of `w`×`h` with the shape of `fw`×`fh`: (x, y, width, height).
pub fn fill_crop(w: u32, h: u32, fw: u32, fh: u32) -> (u32, u32, u32, u32) {
    let (w64, h64, fw64, fh64) = (w as u64, h as u64, fw.max(1) as u64, fh.max(1) as u64);
    if w64 * fh64 > h64 * fw64 {
        let cw = ((h64 * fw64 + fh64 / 2) / fh64).clamp(1, w64) as u32;
        ((w - cw) / 2, 0, cw, h)
    } else {
        let ch = ((w64 * fh64 + fw64 / 2) / fw64).clamp(1, h64) as u32;
        (0, (h - ch) / 2, w, ch)
    }
}

/// Resize a part of `img` to `nw`×`nh` (Catmull-Rom, PIL's bicubic).
fn resize(img: RgbImage, (x, y, cw, ch): (u32, u32, u32, u32), nw: u32, nh: u32) -> Result<RgbImage, Error> {
    let (w, h) = img.dimensions();
    if (x, y, cw, ch, nw, nh) == (0, 0, w, h, w, h) {
        return Ok(img);
    }
    let src = fr::images::Image::from_vec_u8(w, h, img.into_raw(), fr::PixelType::U8x3).map_err(|e| Error::Decode(e.to_string()))?;
    let mut dst = fr::images::Image::new(nw, nh, fr::PixelType::U8x3);
    let opts = fr::ResizeOptions::new()
        .resize_alg(fr::ResizeAlg::Convolution(fr::FilterType::CatmullRom))
        .crop(x as f64, y as f64, cw as f64, ch as f64);
    fr::Resizer::new().resize(&src, &mut dst, &opts).map_err(|e| Error::Decode(e.to_string()))?;
    RgbImage::from_raw(nw, nh, dst.into_vec()).ok_or_else(|| Error::Decode("resize".into()))
}

/// `audiotags.cover`: the cover art in a song's tags (FLAC's first picture, ID3's front
/// cover or else the first one, MP4's `covr`, Vorbis/Opus pictures).
pub fn cover(path: &Path) -> Option<Vec<u8>> {
    use lofty::file::TaggedFileExt;
    use lofty::picture::PictureType;
    use lofty::tag::TagType;
    let file = lofty::probe::Probe::open(path).ok()?.guess_file_type().ok()?.read().ok()?;
    let mut tags: Vec<&lofty::tag::Tag> = file.primary_tag().into_iter().collect();
    tags.extend(file.tags().iter().filter(|t| Some(t.tag_type()) != file.primary_tag().map(|p| p.tag_type())));
    for tag in tags {
        let pics = tag.pictures();
        let front = (tag.tag_type() == TagType::Id3v2).then(|| pics.iter().find(|p| p.pic_type() == PictureType::CoverFront)).flatten();
        if let Some(p) = front.or(pics.first()) {
            return Some(p.data().to_vec());
        }
    }
    None
}

// ------------------------------------------------------------------ the pool

type Done = Box<dyn FnOnce(Result<Thumb, Error>) + Send>;

struct Job {
    item: Item,
    size: Size,
    cancel: Arc<AtomicBool>,
    done: Done,
}

struct Inner {
    data_dir: PathBuf,
    queue: Mutex<Vec<Job>>,
    cv: Condvar,
    stop: AtomicBool,
}

/// A request in the pool: [`Ticket::cancel`] drops it if it hasn't started, or stops
/// it between steps (its callback then gets [`Error::Cancelled`]).
#[derive(Clone, Debug)]
pub struct Ticket(Arc<AtomicBool>);

impl Ticket {
    pub fn cancel(&self) {
        self.0.store(true, Ordering::Relaxed);
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

/// Makes thumbnails off the UI thread (OPT A4): `threads` workers (2) at below-normal
/// priority, newest request first. Dropping the pool cancels what is queued.
pub struct Pool {
    inner: Arc<Inner>,
    workers: Vec<std::thread::JoinHandle<()>>,
}

impl Pool {
    pub fn new(data_dir: PathBuf, threads: usize) -> Pool {
        let inner = Arc::new(Inner { data_dir, queue: Mutex::new(Vec::new()), cv: Condvar::new(), stop: AtomicBool::new(false) });
        let workers = (0..threads.max(1))
            .map(|i| {
                let inner = inner.clone();
                std::thread::Builder::new().name(format!("bakin-thumb-{i}")).spawn(move || work(&inner)).expect("thumbnail worker")
            })
            .collect();
        Pool { inner, workers }
    }

    /// Ask for a thumbnail; `done` is called on a worker thread with the result.
    pub fn request(&self, item: Item, size: Size, done: impl FnOnce(Result<Thumb, Error>) + Send + 'static) -> Ticket {
        let cancel = Arc::new(AtomicBool::new(false));
        let job = Job { item, size, cancel: cancel.clone(), done: Box::new(done) };
        self.inner.queue.lock().unwrap().push(job);
        self.inner.cv.notify_one();
        Ticket(cancel)
    }

    /// Cancel everything still queued (a view closed, the window went to the tray).
    pub fn cancel_all(&self) {
        for j in self.inner.queue.lock().unwrap().iter() {
            j.cancel.store(true, Ordering::Relaxed);
        }
    }

    /// Requests not started yet.
    pub fn pending(&self) -> usize {
        self.inner.queue.lock().unwrap().len()
    }
}

impl Drop for Pool {
    fn drop(&mut self) {
        self.inner.stop.store(true, Ordering::Relaxed);
        self.cancel_all();
        self.inner.cv.notify_all();
        for w in self.workers.drain(..) {
            let _ = w.join();
        }
    }
}

fn work(inner: &Inner) {
    lower_priority();
    loop {
        let job = {
            let mut q = inner.queue.lock().unwrap();
            loop {
                if let Some(j) = q.pop() {
                    break j;
                }
                if inner.stop.load(Ordering::Relaxed) {
                    return;
                }
                q = inner.cv.wait(q).unwrap();
            }
        };
        let cancel = job.cancel.clone();
        let stop = &inner.stop;
        let cancelled = move || cancel.load(Ordering::Relaxed) || stop.load(Ordering::Relaxed);
        let result = if cancelled() { Err(Error::Cancelled) } else { thumb(&inner.data_dir, &job.item, job.size, &cancelled) };
        (job.done)(result);
    }
}

/// Below normal: a game in front keeps its CPU.
fn lower_priority() {
    #[cfg(windows)]
    // SAFETY: changes only this thread's priority, through its pseudo-handle.
    unsafe {
        use windows::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL};
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL);
    }
}

/// This thread's priority (for the test).
#[cfg(windows)]
pub fn thread_priority() -> i32 {
    // SAFETY: reads this thread's priority through its pseudo-handle.
    unsafe { windows::Win32::System::Threading::GetThreadPriority(windows::Win32::System::Threading::GetCurrentThread()) }
}

// ------------------------------------------------------------------ pruning

/// What [`prune`] did.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct PruneReport {
    pub files_before: usize,
    pub bytes_before: u64,
    /// Thumbnails of files no longer in the library (or changed since).
    pub orphans_removed: usize,
    /// Least recently used, to get under the cap.
    pub lru_removed: usize,
    pub bytes_after: u64,
}

/// Every key a thumbnail of these items may have: Python's sizes, and each use at each
/// monitor scale in `scales`. A thumbnail with any other key is an orphan for [`prune`].
pub fn live_keys<'a>(items: impl IntoIterator<Item = &'a Item>, scales: &[f32]) -> HashSet<String> {
    let mut sizes: Vec<Size> = PYTHON_SIZES.iter().map(|&px| Size::Fit(px)).collect();
    for &s in scales.iter().chain([1.0, 1.25, 1.5, 1.75, 2.0].iter()) {
        for u in [Use::Row, Use::Grid, Use::Player] {
            let size = size_for(u, s);
            if !sizes.contains(&size) {
                sizes.push(size);
            }
        }
    }
    items.into_iter().flat_map(|it| sizes.iter().map(move |&s| key(it, s))).collect()
}

/// Keep the cache under `cap` bytes: thumbnails whose key isn't in `live` (when given)
/// go first, then the least recently used until it is under 90 % of the cap. Leftover
/// temporary files go too. Only `thumbs/<xx>/<40 hex>.jpg` files are ever deleted.
pub fn prune(data_dir: &Path, cap: u64, live: Option<&HashSet<String>>, now: SystemTime) -> std::io::Result<PruneReport> {
    let root = data_dir.join("thumbs");
    let mut files: Vec<(SystemTime, u64, PathBuf, String)> = Vec::new();
    let mut report = PruneReport::default();
    let Ok(dirs) = std::fs::read_dir(&root) else { return Ok(report) };
    for d in dirs.flatten() {
        let name = d.file_name().to_string_lossy().into_owned();
        if name.len() != 2 || !d.path().is_dir() {
            continue;
        }
        for f in std::fs::read_dir(d.path())?.flatten() {
            let fname = f.file_name().to_string_lossy().into_owned();
            let Ok(meta) = f.metadata() else { continue };
            let mtime = meta.modified().unwrap_or(now);
            let old = now.duration_since(mtime).unwrap_or_default() > ORPHAN_GRACE;
            if fname.starts_with(".thumb") && fname.ends_with(".tmp") {
                if old {
                    let _ = std::fs::remove_file(f.path());
                }
                continue;
            }
            let Some(key) = fname.strip_suffix(".jpg") else { continue };
            if key.len() != 40 || !key.starts_with(&name) || !key.bytes().all(|b| b.is_ascii_hexdigit()) {
                continue;
            }
            report.files_before += 1;
            report.bytes_before += meta.len();
            if old && live.is_some_and(|l| !l.contains(key)) && std::fs::remove_file(f.path()).is_ok() {
                report.orphans_removed += 1;
                continue;
            }
            files.push((mtime, meta.len(), f.path(), key.to_string()));
        }
    }
    let mut total: u64 = files.iter().map(|f| f.1).sum();
    if total > cap {
        files.sort_by_key(|f| f.0);
        let goal = cap / 10 * 9;
        for (_, len, path, _) in &files {
            if total <= goal {
                break;
            }
            if std::fs::remove_file(path).is_ok() {
                total -= len;
                report.lru_removed += 1;
            }
        }
    }
    report.bytes_after = total;
    Ok(report)
}

/// The first [`prune`] after start (not during the startup's own work), then every [`PRUNE_EVERY`].
pub const PRUNE_FIRST: Duration = Duration::from_secs(90);
pub const PRUNE_EVERY: Duration = Duration::from_secs(6 * 3600);

/// Keeps `<data>/thumbs` under [`CACHE_CAP_BYTES`] for as long as Bakin runs: a thread below normal
/// priority prunes it [`PRUNE_FIRST`] after start and every [`PRUNE_EVERY`] (QA C1041: `prune`
/// existed and was tested, but nothing called it, so the cache grew without limit). Once per process.
pub fn start_pruning(data_dir: PathBuf) {
    static STARTED: std::sync::Once = std::sync::Once::new();
    STARTED.call_once(|| {
        let _ = std::thread::Builder::new().name("bakin-thumbs-prune".into()).spawn(move || {
            lower_priority();
            std::thread::sleep(PRUNE_FIRST);
            loop {
                let _ = prune(&data_dir, CACHE_CAP_BYTES, None, SystemTime::now());
                std::thread::sleep(PRUNE_EVERY);
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgb;

    /// A synthetic picture: gradients and a few rings (never a real photo or cover).
    pub fn synthetic(w: u32, h: u32, seed: u32) -> RgbImage {
        RgbImage::from_fn(w, h, |x, y| {
            let (u, v) = (x as f32 / w as f32, y as f32 / h as f32);
            let d = ((u - 0.5).powi(2) + (v - 0.5).powi(2)).sqrt();
            let ring = ((d * 40.0 + seed as f32).sin() * 0.5 + 0.5) * 60.0;
            Rgb([(u * 200.0 + ring) as u8, (v * 180.0 + seed as f32 * 7.0 % 50.0) as u8, ((1.0 - u) * 150.0 + ring) as u8])
        })
    }

    fn jpeg_file(dir: &Path, name: &str, w: u32, h: u32) -> Item {
        let p = dir.join(name);
        std::fs::write(&p, encode_jpeg(&synthetic(w, h, 3), 92).unwrap()).unwrap();
        Item::of(&p).unwrap()
    }

    #[test]
    fn the_cache_name_matches_the_engines() {
        // python: hashlib.sha1(r"C:\Music\a.opus|1234|1700000000|320".encode()).hexdigest() (covers.rs)
        let it = Item { path: r"C:\Music\a.opus".into(), size: 1234, mtime: 1_700_000_000, audio: true };
        let want = Path::new("D").join("thumbs").join("71").join("7120e7dbe7719536f1b5af4374236ba173b1a9e4.jpg");
        assert_eq!(cache_path(Path::new("D"), &it, Size::Fit(320)), want);
        // python: hashlib.sha1("C:\\Fotos\\ñ.jpg|99|1767225600|420".encode("utf-8")).hexdigest()
        let it = Item { path: "C:\\Fotos\\ñ.jpg".into(), size: 99, mtime: 1_767_225_600, audio: false };
        assert_eq!(key(&it, Size::Fit(420)), "90965f90f88554f4bc991ee17aa45898f9a24a6b");
        assert!(key(&it, Size::Fill(224, 126)) != key(&it, Size::Fit(224)));
    }

    #[test]
    fn sizes_are_physical_pixels_by_use() {
        assert_eq!(size_for(Use::Row, 1.0), Size::Fit(36));
        assert_eq!(size_for(Use::Row, 1.25), Size::Fit(45));
        assert_eq!(size_for(Use::Row, 1.5), Size::Fit(54));
        assert_eq!(size_for(Use::Grid, 1.0), Size::Fill(224, 126));
        assert_eq!(size_for(Use::Grid, 1.5), Size::Fill(336, 189));
        assert_eq!(size_for(Use::Player, 2.0), Size::Fit(320));
        assert_eq!(size_for(Use::Row, f32::NAN), Size::Fit(36));
    }

    #[test]
    fn pil_sizes() {
        // values from PIL 13:Image.new("RGB", (w, h)).thumbnail((px, px)) / draft
        assert_eq!(pil_thumbnail_size(1920, 1080, 420), Some((420, 236)));
        assert_eq!(pil_thumbnail_size(1080, 1920, 420), Some((236, 420)));
        assert_eq!(pil_thumbnail_size(1000, 563, 96), Some((96, 54)));
        assert_eq!(pil_thumbnail_size(3000, 7, 96), Some((96, 1)));
        assert_eq!(pil_thumbnail_size(640, 640, 320), Some((320, 320)));
        assert_eq!(pil_thumbnail_size(300, 200, 320), None);
        assert_eq!(pil_draft_scale(3840, 2160, 840, 840), 2);
        assert_eq!(pil_draft_scale(3840, 2160, 192, 192), 8);
        assert_eq!(pil_draft_scale(1280, 720, 640, 640), 1);
        assert_eq!(pil_draft_scale(1280, 720, 192, 192), 2);
    }

    #[test]
    fn fill_cuts_the_middle() {
        assert_eq!(fill_crop(1920, 1080, 224, 126), (0, 0, 1920, 1080));
        assert_eq!(fill_crop(1000, 1000, 224, 126), (0, 218, 1000, 563));
        assert_eq!(fill_crop(4000, 1000, 224, 126), (1111, 0, 1778, 1000));
    }

    #[test]
    fn a_photo_fits_its_box_and_lands_in_the_cache() {
        let t = tempfile::tempdir().unwrap();
        let it = jpeg_file(t.path(), "foto.jpg", 1920, 1080);
        let f = thumb_file(t.path(), &it, Size::Fit(THUMB_PX)).unwrap();
        assert_eq!(f, cache_path(t.path(), &it, Size::Fit(THUMB_PX)));
        assert_eq!(jpeg_size(&f), Some((420, 236)));
        // the second time it is the cached file, untouched
        let before = std::fs::read(&f).unwrap();
        assert_eq!(thumb_file(t.path(), &it, Size::Fit(THUMB_PX)).unwrap(), f);
        assert_eq!(std::fs::read(&f).unwrap(), before);
        // and the grid tile is exact
        let tile = thumb(t.path(), &it, Size::Fill(224, 126), &|| false).unwrap();
        assert_eq!(tile.image.dimensions(), (224, 126));
        assert_eq!(tile.to_bgra().len(), 224 * 126 * 4);
    }

    #[test]
    fn small_ones_are_cut_from_a_bigger_cached_one() {
        let t = tempfile::tempdir().unwrap();
        let it = jpeg_file(t.path(), "foto.jpg", 1600, 1600);
        thumb_file(t.path(), &it, Size::Fit(THUMB_PX)).unwrap();
        // the original is gone: only the cached 420 can give the 36
        std::fs::write(&it.path, b"gone").unwrap();
        let row = thumb(t.path(), &it, Size::Fit(36), &|| false).unwrap();
        assert_eq!(row.image.dimensions(), (36, 36));
        // a tile too wide for the cached box needs the original, which is broken now
        let tall = Item { path: it.path.clone(), ..it.clone() };
        assert!(bigger_cached(t.path(), &tall, Size::Fill(448, 252)).is_none());
    }

    #[test]
    fn never_bigger_than_the_original() {
        let t = tempfile::tempdir().unwrap();
        let it = jpeg_file(t.path(), "chica.jpg", 200, 100);
        let th = thumb(t.path(), &it, Size::Fit(420), &|| false).unwrap();
        assert_eq!(th.image.dimensions(), (200, 100));
        let tile = thumb(t.path(), &it, Size::Fill(448, 252), &|| false).unwrap();
        assert_eq!(tile.image.dimensions(), (178, 100));
    }

    #[test]
    fn other_formats_and_broken_files() {
        let t = tempfile::tempdir().unwrap();
        let png = t.path().join("a.png");
        synthetic(640, 480, 1).save(&png).unwrap();
        let it = Item::of(&png).unwrap();
        assert_eq!(thumb(t.path(), &it, Size::Fit(96), &|| false).unwrap().image.dimensions(), (96, 72));
        let bad = t.path().join("roto.jpg");
        std::fs::write(&bad, b"\xFF\xD8\xFFnot really").unwrap();
        assert!(matches!(thumb_file(t.path(), &Item::of(&bad).unwrap(), Size::Fit(96)), Err(Error::Decode(_))));
        let pdf = t.path().join("notas.pdf");
        std::fs::write(&pdf, b"%PDF").unwrap();
        assert!(matches!(thumb_file(t.path(), &Item::of(&pdf).unwrap(), Size::Fit(96)), Err(Error::NotThumbable)));
        // a decompression bomb's header is refused before any pixel is decoded
        assert!(decode(&huge_png_header(), (96, 96)).is_err());
    }

    /// A PNG that claims 60000×60000 (3.6 G pixels) with no data.
    fn huge_png_header() -> Vec<u8> {
        let mut ihdr = b"IHDR".to_vec();
        ihdr.extend(60000u32.to_be_bytes());
        ihdr.extend(60000u32.to_be_bytes());
        ihdr.extend([8, 2, 0, 0, 0]);
        let crc = crc32(&ihdr);
        let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
        out.extend(13u32.to_be_bytes());
        out.extend(ihdr);
        out.extend(crc.to_be_bytes());
        out
    }

    fn crc32(data: &[u8]) -> u32 {
        let mut c = 0xFFFF_FFFFu32;
        for &b in data {
            c ^= b as u32;
            for _ in 0..8 {
                c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
            }
        }
        !c
    }

    /// A copy of a song fixture with a synthetic cover in its tags.
    fn song_with_cover(dir: &Path, fixture: &str, cover: &RgbImage) -> Item {
        use lofty::config::WriteOptions;
        use lofty::file::TaggedFileExt;
        use lofty::picture::{MimeType, Picture, PictureType};
        use lofty::tag::TagExt;
        let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/core/audio").join(fixture);
        let dst = dir.join(fixture);
        std::fs::copy(src, &dst).unwrap();
        let mut f = lofty::read_from_path(&dst).unwrap();
        let tag_type = f.primary_tag_type();
        if f.primary_tag().is_none() {
            f.insert_tag(lofty::tag::Tag::new(tag_type));
        }
        let tag = f.primary_tag_mut().unwrap();
        let pic = Picture::unchecked(encode_jpeg(cover, 90).unwrap()).pic_type(PictureType::CoverFront).mime_type(MimeType::Jpeg).build();
        tag.push_picture(pic);
        tag.save_to_path(&dst, WriteOptions::default()).unwrap();
        Item::of(&dst).unwrap()
    }

    #[test]
    fn a_songs_cover_comes_from_its_tags_cut_square() {
        let t = tempfile::tempdir().unwrap();
        for fixture in ["Zeta - Viejo [aaaaaaaaaaa].mp3", "Perfecto.flac", "Ñandú – canción.m4a", "Nuevo [ccccccccccc].opus"] {
            let it = song_with_cover(t.path(), fixture, &synthetic(1280, 720, 5));
            assert!(it.audio);
            let th = thumb(t.path(), &it, Size::Fit(COVER_PX), &|| false).unwrap_or_else(|e| panic!("{fixture}: {e}"));
            assert_eq!(th.image.dimensions(), (320, 320), "{fixture}");
        }
        // a song without a picture has no cover
        let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/core/audio/sin tags.flac");
        let it = Item::of(&src).unwrap();
        assert!(matches!(thumb_file(t.path(), &it, Size::Fit(96)), Err(Error::NoCover)));
    }

    #[test]
    fn the_pool_makes_newest_first_cancels_and_runs_below_normal() {
        let t = tempfile::tempdir().unwrap();
        let items: Vec<Item> = (0..6).map(|i| jpeg_file(t.path(), &format!("f{i}.jpg"), 800, 600)).collect();
        let pool = Pool::new(t.path().to_path_buf(), 2);
        let (tx, rx) = std::sync::mpsc::channel();
        // hold both workers so the rest stays queued
        let gate = Arc::new((Mutex::new(false), Condvar::new()));
        for _ in 0..2 {
            let (g, tx) = (gate.clone(), tx.clone());
            pool.request(items[0].clone(), Size::Fit(36), move |_| {
                let (m, cv) = &*g;
                let mut open = m.lock().unwrap();
                while !*open {
                    open = cv.wait(open).unwrap();
                }
                #[cfg(windows)]
                tx.send(("prio".to_string(), thread_priority().to_string())).unwrap();
            });
        }
        while pool.pending() > 0 {
            std::thread::yield_now();
        }
        let mut tickets = Vec::new();
        for (i, it) in items.iter().enumerate().skip(1) {
            let tx = tx.clone();
            tickets.push(pool.request(it.clone(), Size::Fill(224, 126), move |r| {
                tx.send((format!("f{i}"), match r {
                    Ok(th) => format!("{}x{}", th.image.width(), th.image.height()),
                    Err(e) => e.to_string(),
                }))
                .unwrap();
            }));
        }
        tickets[1].cancel(); // f2
        {
            let (m, cv) = &*gate;
            *m.lock().unwrap() = true;
            cv.notify_all();
        }
        drop(tx);
        let got: Vec<(String, String)> = rx.iter().collect();
        drop(pool);
        let order: Vec<&str> = got.iter().filter(|g| g.0 != "prio").map(|g| g.0.as_str()).collect();
        // newest first; with two workers the first two can swap
        assert_eq!(order.len(), 5);
        assert!(order[..2].contains(&"f5") && order[..2].contains(&"f4"), "{order:?}");
        let f2 = got.iter().find(|g| g.0 == "f2").unwrap();
        assert_eq!(f2.1, "cancelled");
        assert!(got.iter().filter(|g| g.0.starts_with('f') && g.0 != "f2").all(|g| g.1 == "224x126"), "{got:?}");
        #[cfg(windows)]
        assert!(got.iter().filter(|g| g.0 == "prio").all(|g| g.1 == "-1"), "{got:?}"); // THREAD_PRIORITY_BELOW_NORMAL
        assert!(!cache_path(t.path(), &items[2], Size::Fill(224, 126)).exists());
    }

    fn put(dir: &Path, key: &str, len: usize, age_s: u64, now: SystemTime) -> PathBuf {
        let p = path_of_key(dir, key);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, vec![0u8; len]).unwrap();
        let f = std::fs::OpenOptions::new().append(true).open(&p).unwrap();
        f.set_modified(now - Duration::from_secs(age_s)).unwrap();
        p
    }

    #[test]
    fn pruning_drops_orphans_then_the_least_recently_used() {
        let t = tempfile::tempdir().unwrap();
        let now = SystemTime::now();
        let live_item = Item { path: r"C:\Fotos\a.jpg".into(), size: 10, mtime: 1, audio: false };
        let live = live_keys([&live_item], &[1.5]);
        assert!(live.contains(&key(&live_item, Size::Fit(420))));
        assert!(live.contains(&key(&live_item, Size::Fill(336, 189))));
        let k = |i: u32| format!("{:040x}", i as u128 * 0x1234_5678_9abc_def1);
        let keep_old = put(t.path(), &key(&live_item, Size::Fit(96)), 100, 90 * 86400, now);
        let keep_new = put(t.path(), &key(&live_item, Size::Fit(420)), 100, 10, now);
        let orphan = put(t.path(), &k(1), 100, 2 * 86400, now);
        let fresh_orphan = put(t.path(), &k(2), 100, 60, now); // written a minute ago: kept
        let stranger = t.path().join("thumbs").join("ab").join("notes.txt");
        std::fs::create_dir_all(stranger.parent().unwrap()).unwrap();
        std::fs::write(&stranger, b"x").unwrap();
        let r = prune(t.path(), 1000, Some(&live), now).unwrap();
        assert_eq!((r.files_before, r.orphans_removed, r.lru_removed, r.bytes_after), (4, 1, 0, 300));
        assert!(!orphan.exists() && fresh_orphan.exists() && keep_old.exists() && keep_new.exists() && stranger.exists());
        // over the cap: oldest use first, down to 90 % of it
        let r = prune(t.path(), 250, None, now).unwrap();
        assert_eq!((r.lru_removed, r.bytes_after), (1, 200));
        assert!(!keep_old.exists() && keep_new.exists());
        // nothing there: nothing to do
        let empty = tempfile::tempdir().unwrap();
        assert_eq!(prune(empty.path(), 1, None, now).unwrap(), PruneReport::default());
    }

    /// QA C1041: the disk cache keeps its cap through a long session: thumbnails keep coming
    /// (bytes and files), pruning keeps it under the cap every time, newest kept; and the app
    /// really prunes (`prune` existed and was tested, but nothing called it).
    #[test]
    fn the_disk_cache_stays_under_its_cap_while_it_keeps_growing() {
        let t = tempfile::tempdir().unwrap();
        let now = SystemTime::now();
        let cap = 10_000u64;
        let mut n = 0u32;
        for round in 0..20u64 {
            for _ in 0..40 {
                n += 1;
                // older rounds were used longer ago
                put(t.path(), &format!("{:040x}", n as u128 * 0x9e37_79b9_7f4a_7c15), 100, (20 - round) * 3600 + 10, now);
            }
            let r = prune(t.path(), cap, None, now).unwrap();
            assert!(r.bytes_after <= cap, "round {round}: {r:?}");
            let files: usize = std::fs::read_dir(t.path().join("thumbs")).unwrap().flatten().map(|d| std::fs::read_dir(d.path()).unwrap().count()).sum();
            assert!(files as u64 * 100 <= cap, "round {round}: {files} files");
        }
        // the newest one is still there
        assert!(path_of_key(t.path(), &format!("{:040x}", n as u128 * 0x9e37_79b9_7f4a_7c15)).exists(), "the newest thumbnail was pruned");
        // wired: the app starts the pruning thread with the real cap
        let main = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../app/src/main.rs")).unwrap();
        assert!(main.contains("bakin_core::thumbs::start_pruning("), "the app never prunes the thumbnail cache");
        let src = include_str!("thumbs.rs");
        let body = &src[src.find("pub fn start_pruning").unwrap()..];
        assert!(body[..body.find("\n}\n").unwrap()].contains("prune(&data_dir, CACHE_CAP_BYTES"), "start_pruning doesn't prune at the cap");
        const { assert!(PRUNE_EVERY.as_secs() <= 24 * 3600) };
    }

    #[test]
    fn using_a_thumbnail_moves_it_up_the_lru_once_a_day() {
        let t = tempfile::tempdir().unwrap();
        let now = SystemTime::now();
        let p = put(t.path(), &format!("{:040x}", 7), 10, 3 * 86400, now);
        touch(&p, now);
        let m = std::fs::metadata(&p).unwrap().modified().unwrap();
        assert!(now.duration_since(m).unwrap_or_default() < Duration::from_secs(5));
        let p2 = put(t.path(), &format!("{:040x}", 8), 10, 3600, now);
        touch(&p2, now);
        let m2 = std::fs::metadata(&p2).unwrap().modified().unwrap();
        assert!(now.duration_since(m2).unwrap() >= Duration::from_secs(3599));
    }
}
