//! A byte-capped LRU `ImageCache` for GPUI, fed by a 2-thread thumbnail pool with
//! cancellation (OPT A1, A2, A4). Sources are `bk://<cover>/<w>x<h>` URIs: the cache
//! maps them to the 640 px original and the pool reduces them to the exact physical size.
//!
//! Eviction drops the image from every window (`App::drop_image`), which removes the
//! tile from the DirectX atlas; an atlas texture (1024x1024 BGRA = 4 MB) is released
//! once all its tiles are gone.

use crate::covers;
use futures::{StreamExt, channel::mpsc};
use gpui::{App, AppContext, Context, Entity, EntityId, ImageCache, ImageCacheError, RenderImage, Resource, Window};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Condvar, Mutex};

pub struct Job {
    key: u64,
    src: PathBuf,
    w: u32,
    h: u32,
}

enum Done {
    Ready(u64, Arc<RenderImage>, usize),
    Cancelled(u64),
    Failed(u64),
}

#[derive(Default)]
pub struct PoolStats {
    pub decoded: AtomicU64,
    pub cancelled: AtomicU64,
    pub decode_ns: AtomicU64,
}

struct PoolInner {
    queue: Mutex<Vec<Job>>,
    cv: Condvar,
    /// frame tick of the cache, and the last tick each pending key was asked for
    tick: AtomicU64,
    wanted: Mutex<HashMap<u64, u64>>,
    stats: PoolStats,
}

pub struct Pool(Arc<PoolInner>);

/// A job whose row has not asked for it in this many frames is dropped unstarted.
const STALE_FRAMES: u64 = 2;

impl Pool {
    fn start(threads: usize, tx: mpsc::UnboundedSender<Done>) -> Self {
        let inner = Arc::new(PoolInner {
            queue: Mutex::new(Vec::new()),
            cv: Condvar::new(),
            tick: AtomicU64::new(0),
            wanted: Mutex::new(HashMap::new()),
            stats: PoolStats::default(),
        });
        for i in 0..threads {
            let inner = inner.clone();
            let tx = tx.clone();
            std::thread::Builder::new()
                .name(format!("thumb-{i}"))
                .spawn(move || {
                    // below normal: a game in the foreground keeps its CPU
                    unsafe {
                        use windows::Win32::System::Threading::*;
                        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL);
                    }
                    loop {
                        let job = {
                            let mut q = inner.queue.lock().unwrap();
                            loop {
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
                        let t0 = std::time::Instant::now();
                        let res = covers::thumbnail_bgra(&job.src, job.w, job.h);
                        inner.stats.decode_ns.fetch_add(t0.elapsed().as_nanos() as u64, Relaxed);
                        inner.wanted.lock().unwrap().remove(&job.key);
                        let msg = match res {
                            Ok(buf) => {
                                inner.stats.decoded.fetch_add(1, Relaxed);
                                let bytes = buf.as_raw().len();
                                let img = RenderImage::new(vec![image::Frame::new(buf)]);
                                Done::Ready(job.key, Arc::new(img), bytes)
                            }
                            Err(_) => Done::Failed(job.key),
                        };
                        if tx.unbounded_send(msg).is_err() {
                            return;
                        }
                    }
                })
                .expect("spawn thumb worker");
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

struct Entry {
    image: Option<Arc<RenderImage>>, // None while the pool works on it
    bytes: usize,
    last_used: u64,
}

#[derive(Default, Clone, Debug)]
pub struct CacheStats {
    pub hits: u64,
    pub misses: u64,
    pub evicted: u64,
    pub peak_bytes: usize,
    pub bytes: usize,
    pub entries: usize,
    pub decoded: u64,
    pub cancelled: u64,
    pub decode_ms_avg: f64,
    pub pending: usize,
}

pub struct LruImageCache {
    covers_dir: PathBuf,
    cap: usize,
    entries: HashMap<u64, Entry>,
    bytes: usize,
    tick: u64,
    pool: Pool,
    waiters: Vec<EntityId>,
    stats: CacheStats,
    _task: gpui::Task<()>,
}

impl LruImageCache {
    pub fn new(covers_dir: PathBuf, cap: usize, threads: usize, cx: &mut App) -> Entity<Self> {
        cx.new(|cx: &mut Context<Self>| {
            let (tx, mut rx) = mpsc::unbounded::<Done>();
            let pool = Pool::start(threads, tx);
            let task = cx.spawn(async move |this, cx| {
                while let Some(first) = rx.next().await {
                    // take everything that is already waiting, then notify the views once
                    let mut batch = vec![first];
                    while let Ok(Some(more)) = rx.try_recv().map(Some) {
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
                covers_dir,
                cap,
                entries: HashMap::new(),
                bytes: 0,
                tick: 1,
                pool,
                waiters: Vec::new(),
                stats: CacheStats::default(),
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
                Done::Cancelled(key) | Done::Failed(key) => {
                    if self.entries.get(&key).is_some_and(|e| e.image.is_none()) {
                        self.entries.remove(&key);
                    }
                }
            }
        }
        self.stats.peak_bytes = self.stats.peak_bytes.max(self.bytes);
        self.trim(None, cx);
        for id in self.waiters.drain(..) {
            let app: &mut App = cx;
            app.notify(id);
        }
    }

    /// Called once per frame by the root view, before the rows ask for images.
    pub fn begin_frame(&mut self, window: &mut Window, cx: &mut App) {
        self.tick += 1;
        self.pool.0.tick.store(self.tick, Relaxed);
        self.trim(Some(window), cx);
    }

    /// Evict least-recently-used images that were not drawn in the last frame until
    /// the cache is under its cap. Images on screen are never evicted.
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

    /// Drop every image (what closing the window to the tray would do, OPT C7).
    pub fn clear(&mut self, window: &mut Window, cx: &mut App) {
        for (_, e) in self.entries.drain() {
            if let Some(img) = e.image {
                cx.drop_image(img, Some(window));
            }
        }
        self.bytes = 0;
    }

    pub fn stats(&self) -> CacheStats {
        let s = &self.pool.0.stats;
        let decoded = s.decoded.load(Relaxed);
        CacheStats {
            bytes: self.bytes,
            entries: self.entries.values().filter(|e| e.image.is_some()).count(),
            pending: self.entries.values().filter(|e| e.image.is_none()).count(),
            decoded,
            cancelled: s.cancelled.load(Relaxed),
            decode_ms_avg: if decoded > 0 { s.decode_ns.load(Relaxed) as f64 / decoded as f64 / 1e6 } else { 0.0 },
            ..self.stats.clone()
        }
    }

    fn parse(&self, resource: &Resource) -> Option<(PathBuf, u32, u32)> {
        let Resource::Uri(uri) = resource else { return None };
        let rest = uri.as_ref().strip_prefix("bk://")?;
        let (n, size) = rest.split_once('/')?;
        let (w, h) = size.split_once('x')?;
        Some((covers::cover_path(&self.covers_dir, n.parse().ok()?), w.parse().ok()?, h.parse().ok()?))
    }
}

impl ImageCache for LruImageCache {
    fn load(
        &mut self,
        resource: &Resource,
        window: &mut Window,
        _cx: &mut App,
    ) -> Option<Result<Arc<RenderImage>, ImageCacheError>> {
        let key = gpui::hash(resource);
        if let Some(e) = self.entries.get_mut(&key) {
            e.last_used = self.tick;
            if let Some(img) = &e.image {
                self.stats.hits += 1;
                return Some(Ok(img.clone()));
            }
            self.pool.want(key, self.tick);
        } else {
            let (src, w, h) = self.parse(resource)?;
            self.stats.misses += 1;
            self.entries.insert(key, Entry { image: None, bytes: 0, last_used: self.tick });
            self.pool.want(key, self.tick);
            self.pool.submit(Job { key, src, w, h });
        }
        let view = window.current_view();
        if !self.waiters.contains(&view) {
            self.waiters.push(view);
        }
        None
    }
}
