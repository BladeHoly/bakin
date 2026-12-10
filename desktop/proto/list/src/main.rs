//! Bakin 1.0 «paso cero», Z6 + Z10 (list and image memory). Throwaway prototype.
//!
//!   bakin-proto-list gen <dir> [count]
//!   bakin-proto-list run <dir> <out.json> [key=value ...]
//!     mode=lru|retain   cap_mb=32   view=list|grid   thumb=36 (logical px of the decoded cover)
//!     step=80 (px per frame of the programmatic scroll)   idle_secs=20   items=5000
//!
//! Never takes focus: the window opens with `focus: false` (SW_SHOWNOACTIVATE) and is sent
//! to the bottom of the z-order at once (`show=0`, opening hidden and showing it ourselves
//! with SetWindowPos, makes GPUI never present a frame: the window stays black), and is driven only by code (`ListState::scroll_by`) and by wheel
//! messages posted to its own HWND (no SendInput, no cursor moves).

#![windows_subsystem = "windows"] // no console window: a console would take the foreground

mod cache;
mod covers;
mod measure;

use cache::LruImageCache;
use gpui::{
    App, Bounds, Context, Entity, ListAlignment, ListOffset, ListState, RetainAllImageCache, SharedString,
    Window, WindowBackgroundAppearance, WindowBounds, WindowOptions, canvas, div, img, list, point, prelude::*,
    px, rgb, size,
};
use measure::{Mem, Vram};
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};

#[derive(Clone)]
struct Cfg {
    dir: PathBuf,
    out: PathBuf,
    mode: String,
    cap_mb: usize,
    view: String,
    thumb: f32, // logical px the cover is decoded at (the row draws it at COVER_DRAW)
    step: f32,
    idle_secs: u64,
    items: usize,
    show: bool,
}

const COVER_DRAW: f32 = 36.0; // today's .c-cover is 2.2rem ≈ 35 px
const TILE_W: f32 = 224.0;
const TILE_H: f32 = 126.0; // 16:9
const GAP: f32 = 8.0;
const WIN_W: f32 = 1000.0;
const WIN_H: f32 = 680.0;

struct Row {
    title: SharedString,
    sub: Option<SharedString>,
    artist: SharedString,
    album: SharedString,
    added: SharedString,
    duration: SharedString,
    fmt: SharedString,
    cover: usize,
}

fn make_rows(n: usize, covers: usize) -> Vec<Row> {
    const A: [&str; 12] = ["Lumen", "Vidrio", "Norte", "Marea", "Ceniza", "Polar", "Orilla", "Neón", "Arena", "Faro", "Delta", "Brisa"];
    const B: [&str; 10] = ["de noche", "eléctrico", "en calma", "sin nombre", "del sur", "lento", "infinito", "y ruido", "dorado", "al revés"];
    const ART: [&str; 9] = ["Los Satélites", "Mara Quell", "Duna Club", "Ferro & Sal", "Ana Orbe", "Kinetica", "Bruma", "Tres Lunas", "Odo Vance"];
    const FMT: [&str; 4] = ["OPUS · 160 kbps", "M4A · 256 kbps", "FLAC · 1411 kbps", "MP3 · 320 kbps"];
    (0..n)
        .map(|i| {
            let album = i / 8; // ~8 songs per album share a cover
            let h = (i as u64).wrapping_mul(0x9E3779B97F4A7C15) >> 33;
            let secs = 90 + (h % 330) as u32;
            Row {
                title: format!("{} {} {}", A[(h % 12) as usize], B[((h >> 5) % 10) as usize], i + 1).into(),
                // one row in four has the second line (file name), so heights vary
                sub: (i % 4 == 1).then(|| SharedString::from(format!("{:05}-pista-sin-etiquetas.opus", i))),
                artist: ART[album % 9].into(),
                album: format!("{} {}", A[album % 12], B[(album / 12) % 10]).into(),
                added: format!("hace {} d", 1 + (h % 400)).into(),
                duration: format!("{}:{:02}", secs / 60, secs % 60).into(),
                fmt: FMT[album % 4].into(),
                cover: album % covers,
            }
        })
        .collect()
}

#[derive(PartialEq, Clone, Copy, Debug)]
enum Phase {
    Settle,
    Down,
    Up,
    Done,
}

#[derive(Default)]
struct Metrics {
    frames: u64,
    render_start: Option<Instant>,
    last_frame_at: Option<Instant>,
    recording: bool,
    work_ms: Vec<f64>,
    interval_ms: Vec<f64>,
    first_frame_ms: Option<f64>,
    peak: Mem,
    snaps: Vec<(String, Mem)>,
}

struct Proto {
    cfg: Cfg,
    rows: Rc<Vec<Row>>,
    list: ListState,
    cols: usize,
    lru: Option<Entity<LruImageCache>>,
    retain: Option<Entity<RetainAllImageCache>>,
    m: Rc<RefCell<Metrics>>,
    vram: Rc<Vram>,
    phase: Phase,
    last_top: (usize, f32),
    stuck: u32,
    scale: f32,
    extra: HashMap<&'static str, String>,
    wheel_events: u32,
    move_events: u32,
}

fn top(l: &ListState) -> (usize, f32) {
    let t = l.logical_scroll_top();
    (t.item_ix, f32::from(t.offset_in_item))
}

impl Proto {
    fn snapshot(&mut self, label: &str) -> Mem {
        let mem = measure::mem(&self.vram);
        self.m.borrow_mut().snaps.push((label.to_string(), mem));
        mem
    }

    fn sample_peak(&self) {
        let mem = measure::mem(&self.vram);
        let mut m = self.m.borrow_mut();
        m.peak.private_ws_mb = m.peak.private_ws_mb.max(mem.private_ws_mb);
        m.peak.commit_mb = m.peak.commit_mb.max(mem.commit_mb);
        m.peak.vram_mb = m.peak.vram_mb.max(mem.vram_mb);
    }

    fn cover_src(&self, cover: usize, w_logical: f32, h_logical: f32) -> gpui::ImageSource {
        let w = (w_logical * self.scale).round() as u32;
        let h = (h_logical * self.scale).round() as u32;
        if self.lru.is_some() {
            format!("bk://{cover}/{w}x{h}").into()
        } else if self.cfg.mode == "retain-full" {
            // what plain `img(path)` does: decode the whole 640 px original
            covers::cover_path(&self.cfg.dir, cover).into()
        } else {
            covers::thumb_path(&self.cfg.dir, cover, w, h).into()
        }
    }

    fn music_row(&self, ix: usize) -> gpui::AnyElement {
        let r = &self.rows[ix];
        let ink = rgb(0xEDEDF2);
        let muted = rgb(0x9A9AA6);
        let h = if r.sub.is_some() { 52.0 } else { 44.0 };
        let thumb = self.cfg.thumb;
        // one flat div per row (OPT A7): cover + 6 text cells
        div()
            .flex()
            .items_center()
            .gap_3()
            .px_3()
            .h(px(h))
            .rounded(px(8.0))
            .when(ix % 2 == 1, |d| d.bg(gpui::rgba(0xFFFFFF08)))
            .child(
                img(self.cover_src(r.cover, thumb, thumb))
                    .size(px(COVER_DRAW))
                    .flex_none()
                    .rounded(px(6.0))
                    .bg(rgb(0x2A2A31)),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .w(px(300.0))
                    .overflow_hidden()
                    .child(div().truncate().text_color(ink).font_weight(gpui::FontWeight::SEMIBOLD).child(r.title.clone()))
                    .when_some(r.sub.clone(), |d, s| d.child(div().truncate().text_xs().text_color(muted).child(s))),
            )
            .child(div().w(px(150.0)).truncate().text_color(muted).child(r.artist.clone()))
            .child(div().w(px(150.0)).truncate().text_color(muted).child(r.album.clone()))
            .child(div().w(px(70.0)).text_color(muted).child(r.added.clone()))
            .child(div().w(px(44.0)).text_color(muted).child(r.duration.clone()))
            .child(div().text_xs().text_color(muted).child(r.fmt.clone()))
            .into_any_element()
    }

    fn grid_row(&self, ix: usize) -> gpui::AnyElement {
        let first = ix * self.cols;
        let last = ((ix + 1) * self.cols).min(self.cfg.items);
        div()
            .flex()
            .gap(px(GAP))
            .px(px(GAP))
            .pb(px(GAP))
            .children((first..last).map(|i| {
                let cover = (i * 7) % 600;
                div()
                    .flex_none()
                    .w(px(TILE_W))
                    .h(px(TILE_H))
                    .rounded(px(10.0))
                    .bg(rgb(0x2A2A31))
                    .child(img(self.cover_src(cover, TILE_W, TILE_H)).size_full().rounded(px(10.0)))
            }))
            .into_any_element()
    }
}

impl Render for Proto {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let now = Instant::now();
        {
            let mut m = self.m.borrow_mut();
            m.frames += 1;
            if m.recording {
                if let Some(prev) = m.last_frame_at {
                    let d = now.duration_since(prev).as_secs_f64() * 1000.0;
                    m.interval_ms.push(d);
                }
            }
            m.last_frame_at = Some(now);
            m.render_start = Some(now);
        }
        if let Some(c) = &self.lru {
            c.update(cx, |c, cx| c.begin_frame(window, cx));
        }

        match self.phase {
            Phase::Down | Phase::Up => {
                let t = top(&self.list);
                let at_top = t.0 == 0 && t.1 <= 0.0;
                if self.phase == Phase::Up && at_top {
                    self.phase = Phase::Done;
                    self.m.borrow_mut().recording = false;
                } else {
                    if t == self.last_top {
                        self.stuck += 1;
                    } else {
                        self.stuck = 0;
                    }
                    self.last_top = t;
                    if self.phase == Phase::Down && self.stuck >= 3 {
                        self.phase = Phase::Up;
                        self.extra.insert("bottom_item", t.0.to_string());
                        self.sample_peak();
                        self.snapshot("bottom");
                    }
                    let step = if self.phase == Phase::Down { self.cfg.step } else { -self.cfg.step };
                    self.list.scroll_by(px(step));
                    if self.m.borrow().frames % 10 == 0 {
                        self.sample_peak();
                    }
                    window.request_animation_frame();
                }
            }
            _ => {}
        }

        let (title, stats) = match &self.lru {
            Some(c) => {
                let s = c.read(cx).stats();
                ("LRU", format!("{:.1} MB · {} imágenes · {} pendientes", s.bytes as f64 / 1048576.0, s.entries, s.pending))
            }
            None => ("RetainAll", String::new()),
        };
        let header = div()
            .flex()
            .justify_between()
            .px_4()
            .py_2()
            .text_sm()
            .text_color(rgb(0x9A9AA6))
            .child(format!("Música · {} temas · caché {title}", self.cfg.items))
            .child(stats);

        let m = self.m.clone();
        let rows_list = {
            let this = cx.entity().downgrade();
            list(self.list.clone(), move |ix, _window, cx| {
                this.upgrade()
                    .map(|v| {
                        let v = v.read(cx);
                        if v.cfg.view == "grid" { v.grid_row(ix) } else { v.music_row(ix) }
                    })
                    .unwrap_or_else(|| div().into_any_element())
            })
            .size_full()
        };
        let body = div().flex_1().min_h_0().px_2();
        let body = match (&self.lru, &self.retain) {
            (Some(c), _) => body.image_cache(c.clone()),
            (_, Some(c)) => body.image_cache(c.clone()),
            _ => body,
        };

        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(0x111114))
            .id("root")
            .on_scroll_wheel(cx.listener(|this, _: &gpui::ScrollWheelEvent, _, _| this.wheel_events += 1))
            .on_mouse_move(cx.listener(|this, _: &gpui::MouseMoveEvent, _, _| this.move_events += 1))
            .font_family("Segoe UI")
            .text_sm()
            .child(header)
            .child(body.child(rows_list))
            // last child: its paint marks the end of this frame's CPU work
            .child(
                canvas(
                    |_, _, _| (),
                    move |_, _, _, _| {
                        let mut m = m.borrow_mut();
                        if m.first_frame_ms.is_none() {
                            m.first_frame_ms = Some(measure::since_launch_ms());
                        }
                        if m.recording {
                            if let Some(s) = m.render_start {
                                let d = s.elapsed().as_secs_f64() * 1000.0;
                                m.work_ms.push(d);
                            }
                        }
                    },
                )
                .absolute()
                .size_0(),
            )
    }
}

fn hwnd_of(window: &Window) -> windows::Win32::Foundation::HWND {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    match HasWindowHandle::window_handle(window).map(|h| h.as_raw()) {
        Ok(RawWindowHandle::Win32(h)) => windows::Win32::Foundation::HWND(h.hwnd.get() as *mut _),
        _ => panic!("no hwnd"),
    }
}

/// Wheel notches posted to our own window (WM_MOUSEWHEEL with coordinates inside it):
/// exercises GPUI's wheel path without SendInput and without touching the cursor.
fn post_wheel(hwnd: windows::Win32::Foundation::HWND, notches: i32) {
    use windows::Win32::Foundation::{LPARAM, RECT, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::*;
    let mut r = RECT::default();
    unsafe {
        let _ = GetWindowRect(hwnd, &mut r);
    }
    let (x, y) = ((r.left + r.right) / 2, (r.top + r.bottom) / 2);
    // a mouse-move message first (client coords) so GPUI knows the list is hovered; the real cursor never moves
    let (cx_, cy_) = ((r.right - r.left) / 2, (r.bottom - r.top) / 2);
    unsafe {
        let _ = PostMessageW(Some(hwnd), WM_MOUSEMOVE, WPARAM(0), LPARAM((((cy_ as u16 as u32) << 16) | (cx_ as u16 as u32)) as isize));
    }
    let lp = LPARAM((((y as u16 as u32) << 16) | (x as u16 as u32)) as isize);
    let delta = if notches < 0 { 120i16 } else { -120i16 };
    for _ in 0..notches.abs() {
        let wp = WPARAM(((delta as u16 as usize) << 16) as usize);
        unsafe {
            let _ = PostMessageW(Some(hwnd), WM_MOUSEWHEEL, wp, lp);
        }
    }
}

fn arg(args: &[String], key: &str, default: &str) -> String {
    args.iter()
        .find_map(|a| a.strip_prefix(&format!("{key}=")).map(str::to_string))
        .unwrap_or_else(|| default.to_string())
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    match args.get(1).map(String::as_str) {
        Some("gen") => {
            let dir = PathBuf::from(&args[2]);
            let count: usize = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(600);
            let sizes: Vec<(u32, u32)> = args
                .get(4)
                .map(|s| {
                    s.split(',')
                        .filter_map(|p| p.split_once('x'))
                        .map(|(w, h)| (w.parse().unwrap(), h.parse().unwrap()))
                        .collect()
                })
                .unwrap_or_default();
            let t = Instant::now();
            covers::generate(&dir, count, &sizes).unwrap();
            println!("generated {count} covers (+{} thumb sizes) in {:?}", sizes.len(), t.elapsed());
        }
        Some("run") => run(Cfg {
            dir: PathBuf::from(&args[2]),
            out: PathBuf::from(&args[3]),
            mode: arg(&args, "mode", "lru"),
            cap_mb: arg(&args, "cap_mb", "32").parse().unwrap(),
            view: arg(&args, "view", "list"),
            thumb: arg(&args, "thumb", "36").parse().unwrap(),
            step: arg(&args, "step", "80").parse().unwrap(),
            idle_secs: arg(&args, "idle_secs", "20").parse().unwrap(),
            items: arg(&args, "items", "5000").parse().unwrap(),
            show: arg(&args, "show", "1") == "1",
        }),
        _ => eprintln!("usage: gen <dir> [count] [WxH,...] | run <dir> <out.json> [mode=lru|retain cap_mb= view=list|grid thumb= step= idle_secs= items=]"),
    }
}

fn run(cfg: Cfg) {
    gpui_platform::application().run(move |cx: &mut App| {
        let bounds = Bounds::new(point(px(60.0), px(60.0)), size(px(WIN_W), px(WIN_H)));
        let cfg2 = cfg.clone();
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                focus: false,
                show: cfg.show,
                is_resizable: false,
                window_background: WindowBackgroundAppearance::Opaque,
                // never active (we don't take focus), so lift the 30 fps inactive cap for the measurement
                inactive_frame_interval: None,
                titlebar: Some(gpui::TitlebarOptions { title: Some("Bakin proto · lista".into()), ..Default::default() }),
                ..Default::default()
            },
            move |window, cx| {
                let cfg = cfg2;
                // show without activating, at the bottom of the z-order: never above the user's game
                unsafe {
                    use windows::Win32::UI::WindowsAndMessaging::*;
                    let _ = SetWindowPos(
                        hwnd_of(window),
                        Some(HWND_BOTTOM),
                        0,
                        0,
                        0,
                        0,
                        SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
                    );
                }
                let scale = window.scale_factor();
                let dpi = unsafe { windows::Win32::UI::HiDpi::GetDpiForWindow(hwnd_of(window)) };
                let grid = cfg.view == "grid";
                let cols = (((WIN_W - 4.0 * GAP) / (TILE_W + GAP)).floor() as usize).max(1);
                let count = if grid { cfg.items.div_ceil(cols) } else { cfg.items };
                let est = if grid { TILE_H + GAP } else { 46.0 };
                let list = ListState::new(count, ListAlignment::Top, px(WIN_H)).with_uniform_item_height(px(est));
                let (lru, retain) = if cfg.mode == "lru" {
                    (Some(LruImageCache::new(cfg.dir.clone(), cfg.cap_mb * 1048576, 2, cx)), None)
                } else {
                    (None, Some(RetainAllImageCache::new(cx)))
                };
                let view = cx.new(|_| Proto {
                    rows: Rc::new(make_rows(cfg.items, 600)),
                    cfg: cfg.clone(),
                    list,
                    cols,
                    lru,
                    retain,
                    m: Rc::new(RefCell::new(Metrics::default())),
                    vram: Rc::new(Vram::new()),
                    phase: Phase::Settle,
                    last_top: (usize::MAX, 0.0),
                    stuck: 0,
                    scale,
                    extra: HashMap::from([("window_dpi", dpi.to_string())]),
                    wheel_events: 0,
                    move_events: 0,
                });
                drive(view.clone(), window, cx);
                view
            },
        )
        .unwrap();
    });
}

fn drive(view: Entity<Proto>, window: &mut Window, cx: &mut App) {
    let hwnd = hwnd_of(window);
    let handle = window.window_handle();
    cx.spawn(async move |cx| {
        let bg = cx.background_executor().clone();
        let timer = |ms: u64| bg.timer(Duration::from_millis(ms));
        // let the first screen of covers arrive
        timer(2500).await;
        let before = cx.update(|cx| view.update(cx, |v, _| v.snapshot("before")));
        snap(&handle, cx, &view, "before");

        // idle: no input, nothing animating → frames and CPU should stay ~0
        let idle_secs = view.read_with(cx, |v, _| v.cfg.idle_secs);
        let (f0, c0) = (view.read_with(cx, |v, _| v.m.borrow().frames), measure::cpu_ms());
        timer(idle_secs * 1000).await;
        let (f1, c1) = (view.read_with(cx, |v, _| v.m.borrow().frames), measure::cpu_ms());
        let idle_fpm = (f1 - f0) as f64 * 60.0 / idle_secs as f64;
        let idle_cpu_pct = (c1 - c0) / (idle_secs as f64 * 1000.0) * 100.0;

        // wheel: 10 notches down posted to our own HWND, then back to the top in code
        let t0 = view.read_with(cx, |v, _| top(&v.list));
        post_wheel(hwnd, 10);
        timer(800).await;
        let t1 = view.read_with(cx, |v, _| top(&v.list));
        let _ = handle.update(cx, |_, _, cx| {
            view.update(cx, |v, cx| {
                v.extra.insert("wheel_10_notches_moved_rows", format!("{}", t1.0 as i64 - t0.0 as i64));
                v.extra.insert("wheel_events_seen", v.wheel_events.to_string());
                v.extra.insert("move_events_seen", v.move_events.to_string());
                v.list.scroll_to(ListOffset { item_ix: 0, offset_in_item: px(0.0) });
                cx.notify();
            })
        });
        timer(1500).await;

        // the scroll: whole list down and back up, one step per frame
        let t_scroll = Instant::now();
        let _ = cx.update(|cx| {
            view.update(cx, |v, cx| {
                v.phase = Phase::Down;
                v.m.borrow_mut().recording = true;
                cx.notify();
            })
        });
        let mut snapped_mid = false;
        loop {
            timer(250).await;
            if !snapped_mid && view.read_with(cx, |v, _| v.phase == Phase::Up) {
                snapped_mid = true;
                snap(&handle, cx, &view, "bottom");
            }
            if view.read_with(cx, |v, _| v.phase == Phase::Done) {
                break;
            }
        }
        let scroll_secs = t_scroll.elapsed().as_secs_f64();
        let at_top_now = cx.update(|cx| view.update(cx, |v, _| v.snapshot("back_at_top")));
        // left alone for a while: nothing should keep growing; LRU already trimmed
        timer(3000).await;
        let after = cx.update(|cx| view.update(cx, |v, _| v.snapshot("after_3s")));
        // drop the whole cache (closing to the tray would): does the atlas give VRAM back?
        let _ = handle.update(cx, |_, window, cx| {
            if let Some(c) = view.read(cx).lru.clone() {
                c.update(cx, |c, cx| c.clear(window, cx));
            }
            view.update(cx, |_, cx| cx.notify());
        });
        timer(3000).await;
        cx.update(|cx| view.update(cx, |v, _| v.snapshot("after_clear_3s")));

        let json = view
            .read_with(cx, |v, cx| {
                let m = v.m.borrow();
                let mut work = m.work_ms.clone();
                let mut iv = m.interval_ms.clone();
                let vsync = measure::percentile(&mut iv.clone(), 0.5);
                let long = iv.iter().filter(|d| **d > vsync * 1.5).count();
                let lru = v.lru.as_ref().map(|c| format!("{:?}", c.read(cx).stats())).unwrap_or_default();
                let snaps: Vec<String> = m
                    .snaps
                    .iter()
                    .map(|(l, s)| format!("\"{l}\": {{\"private_ws_mb\": {:.1}, \"commit_mb\": {:.1}, \"vram_mb\": {:.1}}}", s.private_ws_mb, s.commit_mb, s.vram_mb))
                    .collect();
                let extra: Vec<String> = v.extra.iter().map(|(k, x)| format!("\"{k}\": \"{x}\"")).collect();
                format!(
                    "{{\"mode\": \"{}\", \"view\": \"{}\", \"cap_mb\": {}, \"thumb_logical\": {}, \"scale\": {}, \"items\": {}, \"step_px\": {},\n \"first_frame_ms\": {:.0},\n \"idle_frames_per_min\": {:.1}, \"idle_cpu_pct\": {:.3},\n \"frames_scrolled\": {}, \"scroll_secs\": {:.1},\n \"work_ms_p50\": {:.2}, \"work_ms_p95\": {:.2}, \"work_ms_p99\": {:.2}, \"work_ms_max\": {:.2},\n \"interval_ms_p50\": {:.2}, \"interval_ms_p95\": {:.2}, \"interval_ms_p99\": {:.2}, \"frames_over_1_5_vsync\": {},\n \"peak\": {{\"private_ws_mb\": {:.1}, \"commit_mb\": {:.1}, \"vram_mb\": {:.1}}},\n {},\n {},\n \"lru\": \"{}\"}}\n",
                    v.cfg.mode, v.cfg.view, v.cfg.cap_mb, v.cfg.thumb, v.scale, v.cfg.items, v.cfg.step,
                    m.first_frame_ms.unwrap_or(-1.0),
                    idle_fpm, idle_cpu_pct,
                    work.len(), scroll_secs,
                    measure::percentile(&mut work, 0.5), measure::percentile(&mut work, 0.95), measure::percentile(&mut work, 0.99), measure::percentile(&mut work, 1.0),
                    vsync, measure::percentile(&mut iv, 0.95), measure::percentile(&mut iv, 0.99), long,
                    m.peak.private_ws_mb.max(after.private_ws_mb).max(before.private_ws_mb), m.peak.commit_mb, m.peak.vram_mb,
                    snaps.join(",\n "),
                    if extra.is_empty() { "\"_\": 0".to_string() } else { extra.join(", ") },
                    lru.replace('"', "'"),
                )
            });
        let _ = at_top_now;
        std::fs::write(&view.read_with(cx, |v, _| v.cfg.out.clone()), json).unwrap();
        let _ = cx.update(|cx| cx.quit());
    })
    .detach();
}


/// With `--features snap`: save what GPUI rendered (its own scene through the DirectX
/// renderer), the way the window looks, without screen capture.
#[allow(unused_variables)]
fn snap(handle: &gpui::AnyWindowHandle, cx: &mut gpui::AsyncApp, view: &Entity<Proto>, label: &str) {
    #[cfg(feature = "snap")]
    {
        let out = view.read_with(cx, |v, _| v.cfg.out.clone());
        let r = handle.update(cx, |_, window, _| match window.render_to_image() {
            Ok(img) => {
                let _ = img.save(out.with_extension(format!("{label}.png")));
            }
            Err(e) => {
                let _ = std::fs::write(out.with_extension(format!("{label}.err.txt")), format!("{e:?}"));
            }
        });
        if let Err(e) = r {
            let _ = std::fs::write(out.with_extension(format!("{label}.upd.txt")), format!("{e:?}"));
        }
    }
}