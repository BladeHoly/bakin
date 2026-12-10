//! Images reach GPUI only through here (PLAN-1.0 A7, GPUI part; desktop/proto/list/RESULTS.md).
//!
//! * One [`ImageCache`] for the whole app, **capped at 16 MB** of decoded pixels, LRU. An image
//!   that leaves the cache leaves GPUI's atlas too (`App::drop_image`): the RAM comes back at
//!   once; the VRAM when its atlas texture empties, so [`ImageCache::clear`] runs when the window
//!   goes to the tray (the only thing that gives all of it back, Z6).
//! * Sources are `bk://<key>/<w>x<h>` with the size in **physical pixels**, the size it's drawn at
//!   ([`thumb`] computes it from the logical size and the window's scale): never an original
//!   (a 640 px cover costs a 4 MB atlas texture; 100 of them were 432 MB of VRAM in Z6).
//!   Anything else (a path, a URL, bytes) is refused.
//! * A pool of 2 threads below normal priority makes the thumbnails, newest request first, and
//!   drops a job no row asked for in the last 2 frames (scrolled past).
//!
//! What a key means is the [`ThumbSource`]'s business. `bakin-core` will own the thumbnail files
//! (another agent is porting `thumbs`); until it lands, [`GeneratedThumbs`] (sample pictures made
//! in code, for the gallery and the tests) is the only source: **a stub, on purpose**.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Condvar, Mutex};

use futures::{channel::mpsc, StreamExt};
use gpui::{
    img, App, AppContext, Context, Entity, EntityId, Global, ImageCacheError, Img, RenderImage, Resource,
    SharedString, SharedUri, Window,
};
use image::RgbaImage;

/// The shared cap (Z6: one cache for list and grid, 16 MB).
pub const CAP_BYTES: usize = 16 * 1024 * 1024;
/// Threads making thumbnails.
pub const THREADS: usize = 2;
/// A job whose row hasn't asked for it in this many frames is dropped unstarted.
const STALE_FRAMES: u64 = 2;

/// Makes a thumbnail of `key` at exactly `w`×`h` physical px, as **BGRA** (what `RenderImage`
/// wants). Runs on the pool's threads.
pub trait ThumbSource: Send + Sync + 'static {
    fn thumbnail(&self, key: &str, w: u32, h: u32) -> Result<RgbaImage, String>;
}

/// Sample pictures drawn in code (gradients and circles), for the gallery and the tests: no
/// user picture, no cover, no file. The key is any text; it seeds the colors.
pub struct GeneratedThumbs;

impl ThumbSource for GeneratedThumbs {
    fn thumbnail(&self, key: &str, w: u32, h: u32) -> Result<RgbaImage, String> {
        if w == 0 || h == 0 || w > 4096 || h > 4096 {
            return Err(format!("bad size {w}x{h}"));
        }
        let seed = key.bytes().fold(0x9e37_79b9u32, |s, b| s.rotate_left(5) ^ b as u32).wrapping_mul(0x85eb_ca6b);
        let hue = |o: u32| ((seed >> o) & 0xff) as f32;
        let (a, b) = ([hue(0), hue(8), hue(16)], [hue(24), hue(4), hue(12)]);
        let mut img = RgbaImage::new(w, h);
        let (cx, cy, r) = (w as f32 * 0.62, h as f32 * 0.4, w.min(h) as f32 * 0.28);
        for (x, y, p) in img.enumerate_pixels_mut() {
            let t = (x as f32 / w as f32 + y as f32 / h as f32) / 2.0;
            let mut c = [0f32; 3];
            for k in 0..3 {
                c[k] = a[k] * (1.0 - t) + b[k] * t;
            }
            let d = ((x as f32 - cx).powi(2) + (y as f32 - cy).powi(2)).sqrt();
            if d < r {
                for v in &mut c {
                    *v = *v * 0.55 + 255.0 * 0.45;
                }
            }
            // BGRA
            *p = image::Rgba([c[2] as u8, c[1] as u8, c[0] as u8, 255]);
        }
        Ok(img)
    }
}

/// The URI of a thumbnail: `bk://<key>/<w>x<h>` (physical px).
pub fn uri(key: &str, w: u32, h: u32) -> SharedUri {
    format!("bk://{key}/{w}x{h}").into()
}

/// Parses a `bk://` URI back into (key, w, h).
pub fn parse(uri: &str) -> Option<(String, u32, u32)> {
    let rest = uri.strip_prefix("bk://")?;
    let (key, size) = rest.rsplit_once('/')?;
    let (w, h) = size.split_once('x')?;
    let (w, h) = (w.parse().ok()?, h.parse().ok()?);
    (!key.is_empty() && w > 0 && h > 0).then(|| (key.to_string(), w, h))
}

/// Physical pixels for a logical size on this window (36 logical at 150 % = 54).
pub fn physical(logical: f32, scale: f32) -> u32 {
    (logical * scale).round().max(1.0) as u32
}

/// An image of `key` drawn at `w`×`h` logical px, through the app's cache at the exact physical
/// size. **The only way Bakin draws a picture** (a test greps for other `img(` calls).
pub fn thumb(key: &str, w: f32, h: f32, window: &Window, cx: &App) -> Img {
    let s = window.scale_factor();
    let el = img(uri(key, physical(w, s), physical(h, s))).w(gpui::px(w)).h(gpui::px(h));
    match cx.try_global::<SharedCache>() {
        Some(c) => el.image_cache(&c.0),
        None => el,
    }
}

/// Like [`thumb`], drawn at `w`×`h` but decoded at no more than `most` physical px (the picture's
/// own size): a small picture is made larger on the GPU, like CSS `object-fit: contain`, instead
/// of sitting small in the middle (the viewer; B13).
pub fn thumb_upto(key: &str, w: f32, h: f32, most: (u32, u32), window: &Window, cx: &App) -> Img {
    let s = window.scale_factor();
    let (pw, ph) = (physical(w, s), physical(h, s));
    let k = (most.0 as f32 / pw as f32).min(most.1 as f32 / ph as f32).min(1.0);
    let (dw, dh) = (((pw as f32) * k).round().max(1.0) as u32, ((ph as f32) * k).round().max(1.0) as u32);
    let el = img(uri(key, dw, dh)).w(gpui::px(w)).h(gpui::px(h));
    match cx.try_global::<SharedCache>() {
        Some(c) => el.image_cache(&c.0),
        None => el,
    }
}

use gpui::Styled as _;

/// The top bar's mark, logical px: the user's «B» on its plate (assets/brand/icons/mark, made by
/// tools/geniconset from their art). Never the old stroke «B» (QA C965).
pub const MARK: f32 = 24.0;
/// The mark at each scaling's physical size (100 % … 300 %), so it's always drawn 1:1.
const MARKS: &[(u32, &[u8])] = &[
    (24, include_bytes!("../../../assets/brand/icons/mark/24.png")),
    (30, include_bytes!("../../../assets/brand/icons/mark/30.png")),
    (36, include_bytes!("../../../assets/brand/icons/mark/36.png")),
    (42, include_bytes!("../../../assets/brand/icons/mark/42.png")),
    (48, include_bytes!("../../../assets/brand/icons/mark/48.png")),
    (60, include_bytes!("../../../assets/brand/icons/mark/60.png")),
    (72, include_bytes!("../../../assets/brand/icons/mark/72.png")),
];

/// Which mark a window at `scale` draws: the one of its exact size, else the next bigger one
/// (an odd scaling: a little smaller on the GPU, never blown up), else the biggest.
pub fn mark_px(scale: f32) -> u32 {
    let want = physical(MARK, scale);
    MARKS.iter().map(|m| m.0).find(|&n| n >= want).unwrap_or(MARKS[MARKS.len() - 1].0)
}

fn mark_image(n: u32) -> Option<Arc<RenderImage>> {
    thread_local! {
        static DECODED: std::cell::RefCell<HashMap<u32, Arc<RenderImage>>> = std::cell::RefCell::new(HashMap::new());
    }
    DECODED.with(|d| {
        if let Some(r) = d.borrow().get(&n) {
            return Some(r.clone());
        }
        let bytes = MARKS.iter().find(|m| m.0 == n)?.1;
        let rgba = image::load_from_memory_with_format(bytes, image::ImageFormat::Png).ok()?.into_rgba8();
        let r = crate::backdrop::render_image(rgba);
        d.borrow_mut().insert(n, r.clone());
        Some(r)
    })
}

/// The top bar's mark at [`MARK`] logical px, 1:1 on this window's pixels.
pub fn brand_mark(window: &Window) -> Option<Img> {
    let r = mark_image(mark_px(window.scale_factor()))?;
    Some(img(r).w(gpui::px(MARK)).h(gpui::px(MARK)))
}

struct Job {
    key: u64,
    name: String,
    w: u32,
    h: u32,
}

enum Done {
    Ready(u64, Arc<RenderImage>, usize),
    Cancelled(u64),
    Failed(u64),
}

#[derive(Default)]
struct PoolStats {
    decoded: AtomicU64,
    cancelled: AtomicU64,
}

struct PoolInner {
    queue: Mutex<Vec<Job>>,
    cv: Condvar,
    tick: AtomicU64,
    wanted: Mutex<HashMap<u64, u64>>,
    stats: PoolStats,
    stop: std::sync::atomic::AtomicBool,
}

struct Pool(Arc<PoolInner>);

impl Drop for Pool {
    fn drop(&mut self) {
        self.0.stop.store(true, Relaxed);
        self.0.cv.notify_all();
    }
}

impl Pool {
    fn start(threads: usize, source: Arc<dyn ThumbSource>, tx: mpsc::UnboundedSender<Done>) -> Self {
        let inner = Arc::new(PoolInner {
            queue: Mutex::new(Vec::new()),
            cv: Condvar::new(),
            tick: AtomicU64::new(0),
            wanted: Mutex::new(HashMap::new()),
            stats: PoolStats::default(),
            stop: Default::default(),
        });
        for i in 0..threads {
            let (inner, tx, source) = (inner.clone(), tx.clone(), source.clone());
            std::thread::Builder::new()
                .name(format!("bakin-thumb-{i}"))
                .spawn(move || {
                    below_normal_priority();
                    loop {
                        let job = {
                            let mut q = inner.queue.lock().unwrap();
                            loop {
                                if inner.stop.load(Relaxed) {
                                    return;
                                }
                                // newest first: what is on screen now beats what scrolled past
                                if let Some(j) = q.pop() {
                                    break j;
                                }
                                q = inner.cv.wait(q).unwrap();
                            }
                        };
                        let tick = inner.tick.load(Relaxed);
                        let last = inner.wanted.lock().unwrap().get(&job.key).copied().unwrap_or(0);
                        if tick.saturating_sub(last) > STALE_FRAMES {
                            inner.wanted.lock().unwrap().remove(&job.key);
                            inner.stats.cancelled.fetch_add(1, Relaxed);
                            let _ = tx.unbounded_send(Done::Cancelled(job.key));
                            continue;
                        }
                        let res = source.thumbnail(&job.name, job.w, job.h);
                        inner.wanted.lock().unwrap().remove(&job.key);
                        let msg = match res {
                            Ok(buf) if buf.width() == job.w && buf.height() == job.h => {
                                inner.stats.decoded.fetch_add(1, Relaxed);
                                let bytes = buf.as_raw().len();
                                Done::Ready(job.key, Arc::new(RenderImage::new(vec![image::Frame::new(buf)])), bytes)
                            }
                            // a source that hands back another size is refused: never an original
                            _ => Done::Failed(job.key),
                        };
                        if tx.unbounded_send(msg).is_err() {
                            return;
                        }
                    }
                })
                .expect("spawn thumbnail thread");
        }
        Pool(inner)
    }

    fn submit(&self, job: Job) {
        self.0.queue.lock().unwrap().push(job);
        self.0.cv.notify_one();
    }

    fn want(&self, key: u64, tick: u64) {
        self.0.wanted.lock().unwrap().insert(key, tick);
    }
}

fn below_normal_priority() {
    // a game in the foreground keeps its CPU
    #[cfg(windows)]
    unsafe {
        use windows::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL};
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL);
    }
}

struct Entry {
    image: Option<Arc<RenderImage>>, // None while the pool works on it
    bytes: usize,
    last_used: u64,
}

/// What the cache holds and did (the probe's `/metrics` will show it).
#[derive(Default, Clone, Debug, PartialEq)]
pub struct Stats {
    pub bytes: usize,
    pub peak_bytes: usize,
    pub entries: usize,
    pub pending: usize,
    pub hits: u64,
    pub misses: u64,
    pub evicted: u64,
    pub refused: u64,
    pub decoded: u64,
    pub cancelled: u64,
}

/// The app's image cache (one, shared by every window and list).
pub struct ImageCache {
    cap: usize,
    entries: HashMap<u64, Entry>,
    bytes: usize,
    tick: u64,
    pool: Pool,
    waiters: Vec<EntityId>,
    /// Thumbnails that couldn't be made (a song without a cover): answered as an error from then
    /// on, never asked again (else a failure re-renders, asks, fails... forever: found by α2's
    /// idle CPU check). Forgotten by [`ImageCache::clear`].
    failed: std::collections::HashSet<u64>,
    stats: Stats,
    _task: gpui::Task<()>,
}

/// The app-wide handle ([`install`] sets it; [`thumb`] uses it).
pub struct SharedCache(pub Entity<ImageCache>);
impl Global for SharedCache {}

/// Creates the app's cache with `source` and the 16 MB cap.
pub fn install(source: Arc<dyn ThumbSource>, cx: &mut App) -> Entity<ImageCache> {
    cx.set_global(Source(source.clone()));
    let cache = ImageCache::new(source, CAP_BYTES, THREADS, cx);
    cx.set_global(SharedCache(cache.clone()));
    cache
}

/// The app's thumbnail source (the background's «color de la portada» reads a cover small).
pub struct Source(pub Arc<dyn ThumbSource>);
impl Global for Source {}

pub fn source(cx: &App) -> Option<Arc<dyn ThumbSource>> {
    cx.try_global::<Source>().map(|s| s.0.clone())
}

impl ImageCache {
    pub fn new(source: Arc<dyn ThumbSource>, cap: usize, threads: usize, cx: &mut App) -> Entity<Self> {
        cx.new(|cx: &mut Context<Self>| {
            let (tx, mut rx) = mpsc::unbounded::<Done>();
            let pool = Pool::start(threads, source, tx);
            let task = cx.spawn(async move |this, cx| {
                while let Some(first) = rx.next().await {
                    // take everything already waiting, then wake the views once
                    let mut batch = vec![first];
                    while let Ok(more) = rx.try_recv() {
                        batch.push(more);
                    }
                    if this.update(cx, |c, cx| c.accept(batch, cx)).is_err() {
                        return;
                    }
                }
            });
            cx.on_release(|c: &mut Self, cx| {
                for (_, e) in c.entries.drain() {
                    if let Some(img) = e.image {
                        cx.drop_image(img, None);
                    }
                }
            })
            .detach();
            Self {
                cap,
                entries: HashMap::new(),
                bytes: 0,
                tick: 1,
                pool,
                waiters: Vec::new(),
                failed: Default::default(),
                stats: Stats::default(),
                _task: task,
            }
        })
    }

    fn accept(&mut self, batch: Vec<Done>, cx: &mut Context<Self>) {
        for d in batch {
            match d {
                Done::Ready(key, img, bytes) => {
                    if let Some(e) = self.entries.get_mut(&key) {
                        e.image = Some(img);
                        e.bytes = bytes;
                        e.last_used = self.tick;
                        self.bytes += bytes;
                    } else {
                        cx.drop_image(img, None);
                    }
                }
                Done::Cancelled(key) => {
                    if self.entries.get(&key).is_some_and(|e| e.image.is_none()) {
                        self.entries.remove(&key);
                    }
                }
                Done::Failed(key) => {
                    if self.entries.get(&key).is_some_and(|e| e.image.is_none()) {
                        self.entries.remove(&key);
                    }
                    self.failed.insert(key);
                }
            }
        }
        self.stats.peak_bytes = self.stats.peak_bytes.max(self.bytes);
        self.trim(None, cx);
        // what the smoke reads (QA C21: scrolling back to a tile never decodes it again)
        #[cfg(feature = "probe")]
        {
            let s = self.stats();
            crate::probe::publish("thumbs", serde_json::json!({ "decoded": s.decoded, "entries": s.entries, "evicted": s.evicted, "bytes": s.bytes }));
        }
        for id in self.waiters.drain(..) {
            let app: &mut App = cx;
            app.notify(id);
        }
    }

    /// Once per frame, before anything asks for images (the root view calls it): ages the
    /// entries and trims to the cap.
    pub fn begin_frame(&mut self, window: &mut Window, cx: &mut App) {
        self.tick += 1;
        self.pool.0.tick.store(self.tick, Relaxed);
        self.trim(Some(window), cx);
    }

    /// Evicts least recently used images that weren't drawn in the last frame until under the
    /// cap. An image on screen is never evicted.
    fn trim(&mut self, mut window: Option<&mut Window>, cx: &mut App) {
        if self.bytes <= self.cap {
            return;
        }
        let mut victims: Vec<(u64, u64)> = self
            .entries
            .iter()
            .filter(|(_, e)| e.image.is_some() && e.last_used + 1 < self.tick)
            .map(|(k, e)| (e.last_used, *k))
            .collect();
        victims.sort_unstable();
        for (_, key) in victims {
            if self.bytes <= self.cap {
                break;
            }
            if let Some(e) = self.entries.remove(&key) {
                self.bytes -= e.bytes;
                self.stats.evicted += 1;
                if let Some(img) = e.image {
                    cx.drop_image(img, window.as_deref_mut());
                }
            }
        }
    }

    /// Drops every image, from the cache and the atlas: when the window goes to the tray
    /// (OPT C7; the only way the atlas gives its VRAM back, Z6).
    pub fn clear(&mut self, mut window: Option<&mut Window>, cx: &mut App) {
        for (_, e) in self.entries.drain() {
            if let Some(img) = e.image {
                cx.drop_image(img, window.as_deref_mut());
            }
        }
        self.bytes = 0;
        self.failed.clear();
    }

    pub fn cap(&self) -> usize {
        self.cap
    }

    /// Changes the cap (tests; a future «memory» setting).
    pub fn set_cap(&mut self, cap: usize) {
        self.cap = cap;
    }

    pub fn stats(&self) -> Stats {
        let s = &self.pool.0.stats;
        Stats {
            bytes: self.bytes,
            entries: self.entries.values().filter(|e| e.image.is_some()).count(),
            pending: self.entries.values().filter(|e| e.image.is_none()).count(),
            decoded: s.decoded.load(Relaxed),
            cancelled: s.cancelled.load(Relaxed),
            ..self.stats.clone()
        }
    }
}

impl gpui::ImageCache for ImageCache {
    fn load(
        &mut self,
        resource: &Resource,
        window: &mut Window,
        _cx: &mut App,
    ) -> Option<Result<Arc<RenderImage>, ImageCacheError>> {
        let key = gpui::hash(resource);
        if self.failed.contains(&key) {
            return Some(Err(ImageCacheError::Asset("no picture".into())));
        }
        if let Some(e) = self.entries.get_mut(&key) {
            e.last_used = self.tick;
            if let Some(img) = &e.image {
                self.stats.hits += 1;
                return Some(Ok(img.clone()));
            }
            self.pool.want(key, self.tick);
        } else {
            let parsed = match resource {
                Resource::Uri(u) => parse(u.as_ref()),
                _ => None,
            };
            let Some((name, w, h)) = parsed else {
                // a path, an http URL or raw bytes: originals never reach GPUI
                self.stats.refused += 1;
                return Some(Err(ImageCacheError::Asset("Bakin draws pictures only as bk:// thumbnails".into())));
            };
            self.stats.misses += 1;
            self.entries.insert(key, Entry { image: None, bytes: 0, last_used: self.tick });
            self.pool.want(key, self.tick);
            self.pool.submit(Job { key, name, w, h });
        }
        let view = window.current_view();
        if !self.waiters.contains(&view) {
            self.waiters.push(view);
        }
        None
    }
}

/// Test helper: a name for a generated sample.
pub fn sample_key(n: usize) -> SharedString {
    format!("sample-{n}").into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uris_round_trip_and_reject_anything_else() {
        assert_eq!(parse(uri("cover/42", 54, 54).as_ref()), Some(("cover/42".into(), 54, 54)));
        assert_eq!(parse("bk://x/0x5"), None);
        assert_eq!(parse("C:\\Music\\cover.jpg"), None);
        assert_eq!(parse("https://wallhaven.cc/x.jpg"), None);
        assert_eq!(physical(36.0, 1.5), 54);
        assert_eq!(physical(36.0, 1.25), 45);
    }

    #[test]
    fn generated_thumbs_are_exactly_the_size_asked() {
        let t = GeneratedThumbs.thumbnail("sample-1", 54, 30).unwrap();
        assert_eq!((t.width(), t.height()), (54, 30));
        assert!(GeneratedThumbs.thumbnail("x", 0, 10).is_err());
    }

    /// QA C965: the top bar's mark is the user's «B», 1:1 at every scaling it ships for.
    #[test]
    fn the_mark_is_the_users_b_at_each_scaling() {
        for (scale, want) in [(1.0, 24), (1.25, 30), (1.5, 36), (1.75, 42), (2.0, 48), (2.5, 60), (3.0, 72), (1.1, 30), (4.0, 72)] {
            assert_eq!(mark_px(scale), want, "{scale}");
        }
        for (n, bytes) in MARKS {
            let i = image::load_from_memory_with_format(bytes, image::ImageFormat::Png).unwrap();
            assert_eq!((i.width(), i.height()), (*n, *n));
            // the plate's light middle and see-through corners (the icon's look, not a stroke)
            let p = i.to_rgba8();
            assert_eq!(p.get_pixel(0, 0)[3], 0, "{n}: corner");
            assert_eq!(p.get_pixel(n / 2, 1)[3], 255, "{n}: plate");
        }
        // the 100 % one is the committed 24 px icon, byte for byte
        assert_eq!(MARKS[0].1, include_bytes!("../../../assets/brand/icons/24x24.png"));
    }

    /// A7: every picture goes through `thumb` (bk:// at the drawn size): no other `img(` in
    /// the new app's sources.
    #[test]
    fn images_only_through_the_cache() {
        let desktop = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_path_buf();
        let me = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src").join("images.rs");
        let needle = ["img", "("].concat();
        for dir in ["gui", "app"] {
            for file in crate::registry::tests_support::rust_files(&desktop.join(dir)) {
                if file == me {
                    continue;
                }
                let text = std::fs::read_to_string(&file).unwrap();
                for (n, line) in text.lines().enumerate() {
                    let code = line.split("//").next().unwrap_or("");
                    let hit = code.match_indices(&needle).any(|(i, _)| {
                        // a call to gpui's img(...), not a name that ends in "img"
                        i == 0 || !code.as_bytes()[i - 1].is_ascii_alphanumeric() && code.as_bytes()[i - 1] != b'_'
                    });
                    assert!(!hit, "{}:{}: draw pictures with images::thumb", file.display(), n + 1);
                }
            }
        }
    }
}
