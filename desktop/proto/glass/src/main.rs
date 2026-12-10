//! Bakin 1.0 «paso cero», Z2: the three glass modes in one GPUI window, measured.
//! Throwaway: see desktop/proto/glass/RESULTS.md. Not product code.
//!
//!   bakin-proto-glass [--mode a|mica|b|c|c-same] [--seconds N] [--measure out.json]
//!                     [--animate] [--shot out.png] [--x X --y Y]
//!
//! (a) DWM: `Blurred` (acrylic accent) or `MicaBackdrop`; (b) frost over the pre-blurred static
//! background; (c) our own DirectComposition layer under GPUI, fed by Desktop Duplication.
//! The window never takes focus: opened with `focus: false`, never activated.

mod animator;
mod backdrop;
mod layer;

use std::{cell::Cell, rc::Rc, sync::Arc, time::Duration};

use gpui::{
    div, img, point, prelude::*, px, rgba, size, App, Bounds, BoxShadow, Context, FontWeight, Hsla, ObjectFit, RenderImage, SharedString,
    StyledImage, Window, WindowBackgroundAppearance, WindowBounds, WindowHandle, WindowOptions,
};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows::Win32::{
    Foundation::{FILETIME, HWND},
    System::{
        ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX2},
        SystemInformation::GetSystemTimePreciseAsFileTime,
        Threading::{GetCurrentProcess, GetProcessTimes},
    },
};

use layer::{Layer, LayerTarget};

const W: f32 = 960.0;
const H: f32 = 600.0;
const RADIUS: f32 = 24.0; // Bakin's .card (--r-24, radius="24")

/// The panels, as in Bakin's grid (app.css): brand, toolbar, sidebar, content. CSS px.
const PANELS: [(f32, f32, f32, f32); 4] = [(10.0, 10.0, 254.0, 52.0), (274.0, 10.0, 676.0, 52.0), (10.0, 72.0, 254.0, 518.0), (274.0, 72.0, 676.0, 518.0)];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Mode {
    Dwm,
    Mica,
    Frost,
    Desk,
    DeskSame,
}

impl Mode {
    fn parse(s: &str) -> Mode {
        match s {
            "a" => Mode::Dwm,
            "mica" => Mode::Mica,
            "c" => Mode::Desk,
            "c-same" => Mode::DeskSame,
            _ => Mode::Frost,
        }
    }
    fn key(self) -> &'static str {
        match self {
            Mode::Dwm => "a",
            Mode::Mica => "mica",
            Mode::Frost => "b",
            Mode::Desk => "c",
            Mode::DeskSame => "c-same",
        }
    }
    fn label(self) -> &'static str {
        match self {
            Mode::Dwm => "a · Desenfoque de Windows",
            Mode::Mica => "a · Mica",
            Mode::Frost => "b · Frost propio",
            Mode::Desk => "c · Refractar el escritorio",
            Mode::DeskSame => "c · misma HWND",
        }
    }
    fn background(self) -> WindowBackgroundAppearance {
        match self {
            Mode::Dwm => WindowBackgroundAppearance::Blurred,
            Mode::Mica => WindowBackgroundAppearance::MicaBackdrop,
            Mode::Frost => WindowBackgroundAppearance::Opaque,
            Mode::Desk | Mode::DeskSame => WindowBackgroundAppearance::Transparent,
        }
    }
}

struct Args {
    mode: Mode,
    seconds: u64,
    measure: Option<String>,
    animate: bool,
    /// A static window of ours behind, so «screen still» doesn't depend on the user's desktop.
    still: bool,
    /// Minimize (without activating) at 1.5 s: mode (c) must let go of the capture.
    minimized: bool,
    shot: Option<String>,
    x: f32,
    y: f32,
}

fn parse_args() -> Args {
    let v: Vec<String> = std::env::args().collect();
    let get = |k: &str| v.iter().position(|a| a == k).and_then(|i| v.get(i + 1)).cloned();
    Args {
        mode: Mode::parse(&get("--mode").unwrap_or_else(|| "b".into())),
        seconds: get("--seconds").and_then(|s| s.parse().ok()).unwrap_or(0),
        measure: get("--measure"),
        animate: v.iter().any(|a| a == "--animate"),
        still: v.iter().any(|a| a == "--still"),
        minimized: v.iter().any(|a| a == "--minimized"),
        shot: get("--shot"),
        x: get("--x").and_then(|s| s.parse().ok()).unwrap_or(80.0),
        y: get("--y").and_then(|s| s.parse().ok()).unwrap_or(80.0),
    }
}

fn filetime_ms(f: FILETIME) -> f64 {
    (((f.dwHighDateTime as u64) << 32) | f.dwLowDateTime as u64) as f64 / 10_000.0
}

/// Milliseconds since this process was created (so it includes loading the exe).
fn since_process_start_ms() -> f64 {
    unsafe {
        let (mut c, mut e, mut k, mut u) = Default::default();
        let _ = GetProcessTimes(GetCurrentProcess(), &mut c, &mut e, &mut k, &mut u);
        filetime_ms(GetSystemTimePreciseAsFileTime()) - filetime_ms(c)
    }
}

fn private_ws_mb() -> f64 {
    unsafe {
        let mut m = PROCESS_MEMORY_COUNTERS_EX2 { cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX2>() as u32, ..Default::default() };
        let _ = K32GetProcessMemoryInfo(GetCurrentProcess(), &mut m as *mut _ as *mut PROCESS_MEMORY_COUNTERS, m.cb);
        m.PrivateWorkingSetSize as f64 / 1_048_576.0
    }
}

fn hwnd_of(window: &Window) -> HWND {
    match HasWindowHandle::window_handle(window).unwrap().as_raw() {
        RawWindowHandle::Win32(h) => HWND(h.hwnd.get() as *mut _),
        _ => unreachable!(),
    }
}

fn c(hex: u32) -> Hsla {
    rgba(hex).into()
}

/// Mode (b)'s images: the static background and one frosted crop per panel.
struct FrostImages {
    background: Arc<RenderImage>,
    crops: Vec<Arc<RenderImage>>,
    build_ms: f64,
}

fn render_image(img: image::RgbaImage) -> Arc<RenderImage> {
    Arc::new(RenderImage::new(vec![image::Frame::new(backdrop::to_bgra(img))]))
}

fn build_frost() -> FrostImages {
    let t = std::time::Instant::now();
    let bg = backdrop::draw_backdrop(W as u32, H as u32);
    let frosted = backdrop::frost(&bg);
    let crops = PANELS.iter().map(|&(x, y, w, h)| render_image(backdrop::crop_half(&frosted, x, y, w, h))).collect();
    FrostImages { background: render_image(bg), crops, build_ms: t.elapsed().as_secs_f64() * 1000.0 }
}

struct Glass {
    mode: Mode,
    frost: Option<FrostImages>,
    layer: Option<Layer>,
    frames: Rc<Cell<u64>>,
    first_frame_ms: Rc<Cell<f64>>,
    hwnd: Option<HWND>,
}

impl Glass {
    fn set_mode(&mut self, mode: Mode, window: &mut Window, cx: &mut Context<Self>) {
        if mode == self.mode && (self.layer.is_some() || !matches!(mode, Mode::Desk | Mode::DeskSame)) {
            return;
        }
        self.layer = None; // released before anything else: the capture never outlives its mode
        self.mode = mode;
        window.set_background_appearance(mode.background());
        if mode == Mode::Frost && self.frost.is_none() {
            self.frost = Some(build_frost());
        }
        if matches!(mode, Mode::Desk | Mode::DeskSame) {
            let hwnd = hwnd_of(window);
            self.hwnd = Some(hwnd);
            self.layer = Some(Layer::start(hwnd, if mode == Mode::Desk { LayerTarget::Own } else { LayerTarget::Same }));
        }
        cx.notify();
    }

    fn panel(&self, i: usize, children: Vec<gpui::AnyElement>) -> impl IntoElement {
        let (x, y, w, h) = PANELS[i];
        let mut p = div()
            .absolute()
            .left(px(x))
            .top(px(y))
            .w(px(w))
            .h(px(h))
            .rounded(px(RADIUS))
            // --gm-lift: 0 8px 28px rgb(0 0 0 / 0.18)
            .shadow(vec![BoxShadow { color: c(0x0000002e), offset: point(px(0.), px(8.)), blur_radius: px(28.), spread_radius: px(0.), inset: false }]);
        if let (Mode::Frost, Some(f)) = (self.mode, &self.frost) {
            p = p.child(img(f.crops[i].clone()).absolute().left_0().top_0().size_full().rounded(px(RADIUS)).object_fit(ObjectFit::Fill));
        }
        // Frost tint (--gm-tint-dark) and the hairline rim (--gm-rim: inset 0 0 0 0.5px
        // --gm-highlight-edge), then the content.
        p.child(
            div()
                .absolute()
                .left_0()
                .top_0()
                .size_full()
                .rounded(px(RADIUS))
                .bg(c(0x1414_1c52))
                // A 0.5 px inset ring at 0.55 lands on screen as one device pixel at ~0.27
                // (measured on the web reference); GPUI's inset shadow drops sub-pixel spreads,
                // so it's a 1 px border at that alpha.
                .border_1()
                .border_color(c(0xffffff46)),
        )
        .child(div().absolute().left_0().top_0().size_full().p(px(12.)).flex().flex_col().gap(px(8.)).children(children))
    }
}

fn chip(label: &str, on: bool) -> gpui::Div {
    div()
        .px(px(12.))
        .py(px(5.))
        .rounded(px(999.))
        .text_size(px(13.))
        .line_height(px(17.))
        .bg(c(if on { 0xffffff38 } else { 0xffffff1a }))
        .when(on, |d| d.border_1().border_color(c(0xffffff46)))
        .child(SharedString::from(label.to_string()))
}

impl Render for Glass {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.frames.set(self.frames.get() + 1);
        if let Some(l) = &self.layer {
            l.shared.ui_paint_ms.store(layer::qpc_ms(), std::sync::atomic::Ordering::Relaxed);
        }
        let _ = window;
        let ink = c(0xfffffff0);
        let muted = c(0xffffffa8);
        let modes = [Mode::Dwm, Mode::Mica, Mode::Frost, Mode::Desk, Mode::DeskSame];
        let switcher = div().flex().flex_wrap().gap(px(6.)).children(modes.iter().map(|&m| {
            chip(m.label(), m == self.mode).id(SharedString::from(m.key())).cursor_pointer().on_click(cx.listener(move |this, _, window, cx| this.set_mode(m, window, cx)))
        }));
        let stats = if let Some(l) = &self.layer {
            let s = &l.shared.stats;
            use std::sync::atomic::Ordering::Relaxed;
            format!(
                "capa: {} cuadros dibujados · {} sin cambios bajo la ventana · {} rects de eco · {} solo puntero · {} esperas",
                s.processed.load(Relaxed),
                s.gated.load(Relaxed),
                s.echo_rects.load(Relaxed),
                s.pointer_only.load(Relaxed),
                s.timeouts.load(Relaxed)
            )
        } else {
            String::from("sin captura")
        };
        let rows = ["Massive Attack — Teardrop", "Boards of Canada — Roygbiv", "Burial — Archangel", "Air — La femme d'argent", "Portishead — Roads", "Bonobo — Kerala"];
        let mut root = div().size_full().relative().font_family("Segoe UI").text_color(ink).text_size(px(14.)).line_height(px(19.));
        root = match (self.mode, &self.frost) {
            (Mode::Frost, Some(f)) => root.child(img(f.background.clone()).absolute().left_0().top_0().size_full().object_fit(ObjectFit::Fill)),
            // Over DWM's blur or our layer: Bakin's dark base, see-through.
            _ => root.bg(c(0x0d0c1473)),
        };
        root.child(self.panel(0, vec![div().text_size(px(18.)).font_weight(FontWeight::BOLD).child("Bakin").into_any_element()]))
            .child(self.panel(1, vec![div().flex().items_center().h_full().child(div().text_color(muted).child("Buscar en la biblioteca…")).into_any_element()]))
            .child(self.panel(
                2,
                ["Música", "Imágenes", "Descargas", "Convertir", "Configuración"]
                    .iter()
                    .enumerate()
                    .map(|(i, s)| chip(s, i == 0).into_any_element())
                    .collect(),
            ))
            .child(self.panel(
                3,
                std::iter::once(div().text_size(px(20.)).font_weight(FontWeight::SEMIBOLD).child("Vidrio: tres modos").into_any_element())
                    .chain(std::iter::once(div().text_color(muted).child("Prototipo Z2 del paso cero. Elegí un modo:").into_any_element()))
                    .chain(std::iter::once(switcher.into_any_element()))
                    .chain(rows.iter().map(|r| div().py(px(6.)).border_b_1().border_color(c(0xffffff1f)).child(*r).into_any_element()))
                    .chain(std::iter::once(div().text_size(px(12.)).text_color(muted).child(stats).into_any_element()))
                    .collect(),
            ))
    }
}

fn write_measure(path: &str, view: &Glass, extra: &str) {
    use std::sync::atomic::Ordering::Relaxed;
    let mut layer = String::from("null");
    if let Some(l) = &view.layer {
        let s = &l.shared.stats;
        let mut lag = s.lag_us.lock().unwrap().clone();
        lag.sort_unstable();
        let pct = |p: f64| if lag.is_empty() { 0.0 } else { lag[((lag.len() - 1) as f64 * p) as usize] as f64 / 1000.0 };
        layer = format!(
            "{{\"rects_near\":{},\"rects_whole_window\":{},\"rect_samples\":{:?},\"acquired\":{},\"timeouts\":{},\"pointer_only\":{},\"gated\":{},\"echo_rects\":{},\"processed\":{},\"releases\":{},\"access_lost\":{},\"fullscreen_pauses\":{},\"init_ms\":{},\"lag_ms_p50\":{:.2},\"lag_ms_p95\":{:.2},\"error\":{:?}}}",
            s.rects_near.load(Relaxed),
            s.rects_whole_window.load(Relaxed),
            s.rect_samples.lock().unwrap().clone(),
            s.acquired.load(Relaxed),
            s.timeouts.load(Relaxed),
            s.pointer_only.load(Relaxed),
            s.gated.load(Relaxed),
            s.echo_rects.load(Relaxed),
            s.processed.load(Relaxed),
            s.releases.load(Relaxed),
            s.access_lost.load(Relaxed),
            s.fullscreen_pauses.load(Relaxed),
            s.init_ms.load(Relaxed),
            pct(0.5),
            pct(0.95),
            s.error.lock().unwrap().clone().unwrap_or_default()
        );
    }
    let json = format!(
        "{{\"mode\":\"{}\",\"first_frame_ms\":{:.1},\"frames_drawn\":{},\"private_ws_mb\":{:.1},\"frost_build_ms\":{:.1},\"dcomp_disabled\":{},\"layer\":{}{}}}\n",
        view.mode.key(),
        view.first_frame_ms.get(),
        view.frames.get(),
        private_ws_mb(),
        view.frost.as_ref().map(|f| f.build_ms).unwrap_or(0.0),
        std::env::var("GPUI_DISABLE_DIRECT_COMPOSITION").is_ok(),
        layer,
        extra
    );
    let _ = std::fs::write(path, json);
}

/// `--compare gpui.png web.png out.png`: side by side (GPUI left, web right), plus a few pixel
/// samples and the mean difference inside the panels, away from text.
fn compare(a: &str, b: &str, out: &str) {
    let a = image::open(a).unwrap().to_rgb8();
    let b = image::open(b).unwrap().to_rgb8();
    let (w, h) = (a.width().min(b.width()), a.height().min(b.height()));
    let mut sbs = image::RgbImage::new(w * 2 + 8, h);
    image::imageops::replace(&mut sbs, &a, 0, 0);
    image::imageops::replace(&mut sbs, &b, (w + 8) as i64, 0);
    sbs.save(out).unwrap();
    for (x, y, what) in [(600, 71, "rim top-1"), (600, 72, "rim top"), (600, 73, "rim top+1"), (268, 300, "between panels"), (137, 560, "sidebar glass"), (600, 560, "content glass"), (5, 5, "corner bg"), (900, 120, "content top-right")] {
        println!("{what:>18} ({x},{y}): gpui {:?}  web {:?}", a.get_pixel(x, y).0, b.get_pixel(x, y).0);
    }
    // Mean absolute difference over text-free glass (bottom of the sidebar and the content).
    let mut sum = 0u64;
    let mut n = 0u64;
    for (x0, y0, x1, y1) in [(30, 300, 240, 570), (300, 500, 930, 570)] {
        for y in y0..y1 {
            for x in x0..x1 {
                for k in 0..3 {
                    sum += (a.get_pixel(x, y)[k] as i32 - b.get_pixel(x, y)[k] as i32).unsigned_abs() as u64;
                    n += 1;
                }
            }
        }
    }
    println!("mean |diff| on plain glass: {:.2} / 255", sum as f64 / n as f64);
}

fn main() {
    let argv: Vec<String> = std::env::args().collect();
    if argv.get(1).map(String::as_str) == Some("--animator") {
        let n = |i: usize| argv[i].parse::<i64>().unwrap();
        animator::run(n(2) as isize, n(3) as i32, n(4) as i32, n(5) as i32, n(6) as i32, n(7) as u64, argv.get(8).map(String::as_str) == Some("still"));
        return;
    }
    if argv.get(1).map(String::as_str) == Some("--compare") {
        compare(&argv[2], &argv[3], &argv[4]);
        return;
    }
    let args = parse_args();
    gpui_platform::application().run(move |cx: &mut App| {
        let mode = args.mode;
        let bounds = Bounds { origin: point(px(args.x), px(args.y)), size: size(px(W), px(H)) };
        let frames = Rc::new(Cell::new(0u64));
        let first = Rc::new(Cell::new(0.0f64));
        let handle: WindowHandle<Glass> = cx
            .open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    titlebar: None,
                    focus: false,
                    show: true,
                    is_resizable: false,
                    window_background: mode.background(),
                    ..Default::default()
                },
                {
                    let (frames, first) = (frames.clone(), first.clone());
                    move |window, cx| {
                        let first2 = first.clone();
                        window.on_next_frame(move |_, _| first2.set(since_process_start_ms()));
                        cx.new(|cx| {
                            let mut g = Glass { mode, frost: None, layer: None, frames, first_frame_ms: first, hwnd: None };
                            if mode == Mode::Frost {
                                g.frost = Some(build_frost());
                            }
                            if matches!(mode, Mode::Desk | Mode::DeskSame) {
                                let hwnd = hwnd_of(window);
                                g.hwnd = Some(hwnd);
                                g.layer = Some(Layer::start(hwnd, if mode == Mode::Desk { LayerTarget::Own } else { LayerTarget::Same }));
                            }
                            let _ = cx;
                            g
                        })
                    }
                },
            )
            .unwrap();

        let animate = args.animate;
        let still = args.still;
        let minimized = args.minimized;
        let seconds = args.seconds;
        let measure = args.measure.clone();
        let shot = args.shot.clone();
        cx.spawn(async move |cx| {
            cx.background_executor().timer(Duration::from_millis(1500)).await;
            let mut child = None;
            if animate || still {
                let _ = handle.update(cx, |view, window, _| {
                    let gpui = hwnd_of(window);
                    // Right under our bottom-most window: the layer window in mode (c), else GPUI's.
                    let below = unsafe { windows::Win32::UI::WindowsAndMessaging::GetWindow(gpui, windows::Win32::UI::WindowsAndMessaging::GW_OWNER) }
                        .ok()
                        .filter(|h| !h.is_invalid() && view.layer.is_some())
                        .unwrap_or(gpui);
                    let r = layer::client_rect_screen(gpui).unwrap_or_default();
                    let m = 80; // wider than the layer's blur margin
                    child = std::process::Command::new(std::env::current_exe().unwrap())
                        .args([
                            "--animator".to_string(),
                            (below.0 as isize).to_string(),
                            (r.left - m).to_string(),
                            (r.top - m).to_string(),
                            (r.right - r.left + 2 * m).to_string(),
                            (r.bottom - r.top + 2 * m).to_string(),
                            (seconds.max(5) + 5).to_string(),
                            (if still { "still" } else { "anim" }).to_string(),
                        ])
                        .spawn()
                        .ok();
                });
            }
            if minimized {
                let _ = handle.update(cx, |_, window, _| unsafe {
                    let _ = windows::Win32::UI::WindowsAndMessaging::ShowWindow(hwnd_of(window), windows::Win32::UI::WindowsAndMessaging::SW_SHOWMINNOACTIVE);
                });
            }
            #[cfg(feature = "shot")]
            if let Some(path) = &shot {
                let _ = handle.update(cx, |_, window, _| match window.render_to_image() {
                    Ok(img) => {
                        let _ = img.save(path);
                    }
                    Err(e) => eprintln!("render_to_image: {e:?}"),
                });
            }
            #[cfg(not(feature = "shot"))]
            let _ = &shot;
            if seconds > 0 {
                // Steady state: counters between 5 s and the end (what the harness samples).
                let warm = 5u64.min(seconds.saturating_sub(1)).max(2);
                cx.background_executor().timer(Duration::from_millis(warm * 1000 - 1500)).await;
                let snap = handle
                    .update(cx, |view, _, _| {
                        use std::sync::atomic::Ordering::Relaxed;
                        let l = view.layer.as_ref().map(|l| (l.shared.stats.processed.load(Relaxed), l.shared.stats.acquired.load(Relaxed), l.shared.stats.gated.load(Relaxed)));
                        (view.frames.get(), l.unwrap_or_default(), std::time::Instant::now())
                    })
                    .unwrap();
                cx.background_executor().timer(Duration::from_secs(seconds - warm)).await;
                let _ = handle.update(cx, |view, _, _| {
                    use std::sync::atomic::Ordering::Relaxed;
                    let secs = snap.2.elapsed().as_secs_f64();
                    let (p, a, g) = view.layer.as_ref().map(|l| (l.shared.stats.processed.load(Relaxed), l.shared.stats.acquired.load(Relaxed), l.shared.stats.gated.load(Relaxed))).unwrap_or_default();
                    let extra = format!(
                        ",\"animated\":{animate},\"still_backing\":{still},\"minimized\":{minimized},\"steady\":{{\"secs\":{secs:.1},\"ui_frames_per_s\":{:.2},\"layer_draws_per_s\":{:.2},\"layer_acquired_per_s\":{:.2},\"layer_gated_per_s\":{:.2}}}",
                        (view.frames.get() - snap.0) as f64 / secs,
                        (p - snap.1 .0) as f64 / secs,
                        (a - snap.1 .1) as f64 / secs,
                        (g - snap.1 .2) as f64 / secs
                    );
                    if let Some(p) = &measure {
                        write_measure(p, view, &extra);
                    }
                    view.layer = None;
                });
                if let Some(mut ch) = child {
                    let _ = ch.kill();
                    let _ = ch.wait();
                }
                let _ = cx.update(|cx| cx.quit());
            }
        })
        .detach();
    });
}

