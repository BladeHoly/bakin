//! `--kit-shots <dir>` and `--compose <dir>` (feature `shot`, never in a build that ships): the
//! native half of the kit's comparison with the web (desktop/gui/reference).
//!
//! * `--kit-shots <dir> [--only a,b] [--at X Y]`: for each sample of `bakin_ui::kit_gallery` and
//!   each of its states, opens the stage window **off screen** (x = -8000 unless `--at`), without
//!   focus, puts it in the state (a synthetic pointer move or focus moved inside the window: the
//!   real mouse and the foreground never move), and saves `<dir>/<name>-<state>.native.png` with
//!   PrintWindow. Prints the scale factor (the web shots use the same one).
//! * `--compose <dir> [--out <dir>] [--only a,b]`: for each sample, `<dir>/<name>-<state>.native.png`
//!   next to `.web.png`, one row per state, into `<out>/<name>.png` (left native, right web), and
//!   one JSON line per sample with the pixel difference.
//! * `--kit-list`: the samples, their sizes and states, as JSON lines.
//!
//! `desktop/gui/reference/compare.py` runs the three with the headless browser in between.

use std::path::{Path, PathBuf};
use std::time::Duration;

use bakin_ui::kit_gallery::{self, ShotState};

pub fn wanted(only: &Option<Vec<String>>, name: &str) -> bool {
    only.as_ref().is_none_or(|o| o.iter().any(|n| n == name))
}

pub fn run(dir: PathBuf, only: Option<Vec<String>>, at: Option<(f32, f32)>) {
    let _ = std::fs::create_dir_all(&dir);
    gpui_platform::application().run(move |cx| {
        bakin_ui::init(cx);
        bakin_ui::images::install(std::sync::Arc::new(bakin_ui::images::GeneratedThumbs), cx);
        cx.spawn(async move |cx| {
            // GPUI quits when its last window closes: each stage closes after the next one opened
            let mut previous: Option<gpui::AnyWindowHandle> = None;
            for name in kit_gallery::NAMES.iter().copied().filter(|n| wanted(&only, n)) {
                for state in kit_gallery::states(name) {
                    let size = kit_gallery::sample_size(name);
                    let at = at.map(|(x, y)| (x as i32, y as i32)).unwrap_or((-8000, 80));
                    let opened = cx.update(|cx| kit_gallery::open_stage(name, size, cx));
                    if let Ok(h) = &opened {
                        let placed = h.update(cx, |_, window, _| (bakin_ui::window::hwnd(window), window.scale_factor()));
                        if let Ok((Some(hwnd), scale)) = placed {
                            kit_gallery::place(hwnd, at, size, scale);
                        }
                    }
                    if let Some(p) = previous.take() {
                        let _ = p.update(cx, |_, window, _| window.remove_window());
                    }
                    let Ok(handle) = opened else {
                        eprintln!("{name}: could not open the stage");
                        continue;
                    };
                    previous = Some(handle);
                    cx.background_executor().timer(Duration::from_millis(600)).await;
                    let ok = handle.update(cx, |_, window, cx| kit_gallery::apply(&state, window, cx)).unwrap_or(false);
                    if !ok {
                        eprintln!("{name}: {:?} not found", state.target());
                    }
                    cx.background_executor().timer(Duration::from_millis(500)).await;
                    let path = dir.join(format!("{name}-{}.native.png", state.slug()));
                    let _ = handle.update(cx, |_, window, _| {
                        eprintln!("{name}-{}: scale {} viewport {:?}", state.slug(), window.scale_factor(), window.viewport_size());
                        if let Some(h) = bakin_ui::window::hwnd(window) {
                            crate::capture::save(h, &path.to_string_lossy());
                        }
                    });
                }
            }
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
}

/// `--kit-list`: one JSON line per sample (name, logical size, states and their targets), for
/// `desktop/gui/reference/compare.py` to shoot the web pages the same way.
pub fn list() {
    for name in kit_gallery::NAMES {
        let (w, h) = kit_gallery::sample_size(name);
        let states: Vec<String> = kit_gallery::states(name)
            .iter()
            .map(|s| format!("[\"{}\",\"{}\"]", s.slug(), s.target().unwrap_or("")))
            .collect();
        println!("{{\"name\":\"{name}\",\"w\":{w},\"h\":{h},\"states\":[{}]}}", states.join(","));
    }
}

/// Pixels whose largest channel difference is above this count as different (anti-aliasing of
/// the same edge by two rasterizers stays under it).
pub const THRESHOLD: u8 = 40;

pub struct Diff {
    pub pixels: u64,
    pub different: u64,
    pub sum_abs: u64,
}

impl Diff {
    pub fn pct(&self) -> f64 {
        100.0 * self.different as f64 / self.pixels.max(1) as f64
    }
    pub fn mean(&self) -> f64 {
        self.sum_abs as f64 / (self.pixels.max(1) * 3) as f64
    }
}

/// The difference of two shots over the larger of both sizes (what only one has counts as
/// different).
pub fn diff(a: &image::RgbaImage, b: &image::RgbaImage) -> Diff {
    let (w, h) = (a.width().max(b.width()), a.height().max(b.height()));
    let mut d = Diff { pixels: w as u64 * h as u64, different: 0, sum_abs: 0 };
    for y in 0..h {
        for x in 0..w {
            match (a.get_pixel_checked(x, y), b.get_pixel_checked(x, y)) {
                (Some(p), Some(q)) => {
                    let mut m = 0u8;
                    for c in 0..3 {
                        let e = p[c].abs_diff(q[c]);
                        d.sum_abs += e as u64;
                        m = m.max(e);
                    }
                    if m > THRESHOLD {
                        d.different += 1;
                    }
                }
                _ => {
                    d.different += 1;
                    d.sum_abs += 255 * 3;
                }
            }
        }
    }
    d
}

pub fn compose(dir: &Path, out: &Path, only: Option<Vec<String>>) {
    let out = out.to_path_buf();
    let _ = std::fs::create_dir_all(&out);
    for name in kit_gallery::NAMES.iter().copied().filter(|n| wanted(&only, n)) {
        let mut rows = Vec::new();
        let mut total = Diff { pixels: 0, different: 0, sum_abs: 0 };
        let mut per_state = Vec::new();
        for state in kit_gallery::states(name) {
            let s = state.slug();
            let (Ok(n), Ok(w)) = (
                image::open(dir.join(format!("{name}-{s}.native.png"))),
                image::open(dir.join(format!("{name}-{s}.web.png"))),
            ) else {
                eprintln!("{name}-{s}: missing a shot");
                continue;
            };
            let (n, w) = (n.to_rgba8(), w.to_rgba8());
            let d = diff(&n, &w);
            per_state.push(format!("\"{s}\":{:.2}", d.pct()));
            total.pixels += d.pixels;
            total.different += d.different;
            total.sum_abs += d.sum_abs;
            rows.push((n, w, state));
        }
        if rows.is_empty() {
            continue;
        }
        let gap = 12u32;
        let width = rows.iter().map(|(n, w, _)| n.width() + gap + w.width()).max().unwrap_or(0);
        let height = rows.iter().map(|(n, w, _)| n.height().max(w.height())).sum::<u32>() + gap * (rows.len() as u32 - 1);
        let mut sheet = image::RgbaImage::from_pixel(width, height, image::Rgba([60, 60, 70, 255]));
        let mut y = 0;
        for (n, w, _) in &rows {
            image::imageops::replace(&mut sheet, n, 0, y as i64);
            image::imageops::replace(&mut sheet, w, (n.width() + gap) as i64, y as i64);
            y += n.height().max(w.height()) + gap;
        }
        let _ = sheet.save(out.join(format!("{name}.png")));
        println!(
            "{{\"name\":\"{name}\",\"diff_pct\":{:.2},\"mean_abs\":{:.2},\"states\":{{{}}}}}",
            total.pct(),
            total.mean(),
            per_state.join(",")
        );
        let _ = ShotState::Rest;
    }
}

/// `--glass-board <png> [--stage <png>] [--look none|original|cristal|transparente|vivido|sobrio|noche] [--backdrop-out <png>]
/// [--dialog]`: the glass comparison's native board (B13 (e), `bakin_ui::glass_board`,
/// `desktop/gui/reference/glass.ps1`) in its own window, off screen and without focus, captured
/// with PrintWindow. Without `--stage` it stands on Bakin's own backdrop at the board's size (and
/// `--backdrop-out` saves that picture, for the web board to use the same pixels).
pub fn glass_board(out: PathBuf, stage: Option<PathBuf>, look: String, backdrop_out: Option<PathBuf>, dialog: bool) {
    use bakin_ui::glass_board::{H, W};
    use bakin_ui::look::{Look, Preset};
    gpui_platform::application().run(move |cx| {
        bakin_ui::init(cx);
        // any preset key (the old «vidrio» is Bakin Original); «none»: no look, the kit as it is
        let preset = Preset::parse(&look).filter(|p| *p != Preset::Custom);
        // Cristal's window lets the desktop through: PrintWindow can't see that, so the board
        // keeps its window opaque and draws Cristal's glass (the frost at its alpha) over it
        if let Some(p) = preset {
            cx.set_global(bakin_ui::look::Current(Look::preset(p)));
        }
        let frost = preset.map(|p| Look::preset(p).frost()).unwrap_or_default();
        let bg = match &stage {
            Some(p) => match image::open(p) {
                Ok(i) => image::imageops::resize(&i.to_rgba8(), W as u32, H as u32, image::imageops::FilterType::Triangle),
                Err(e) => {
                    eprintln!("{}: {e}", p.display());
                    cx.quit();
                    return;
                }
            },
            None => bakin_ui::backdrop::draw_backdrop(W as u32, H as u32),
        };
        if let Some(o) = &backdrop_out {
            let _ = bg.save(o);
        }
        let images = bakin_ui::backdrop::Images::from_picture(bg, frost);
        let Ok(handle) = bakin_ui::glass_board::open(images, dialog, cx) else {
            eprintln!("could not open the board");
            cx.quit();
            return;
        };
        cx.spawn(async move |cx| {
            let placed = handle.update(cx, |_, window, _| (bakin_ui::window::hwnd(window), window.scale_factor()));
            if let Ok((Some(hwnd), scale)) = placed {
                kit_gallery::place(hwnd, (-8000, 80), (W, H), scale);
                eprintln!("glass board: scale {scale}");
            }
            cx.background_executor().timer(Duration::from_millis(1200)).await;
            let _ = handle.update(cx, |_, window, _| window.refresh());
            cx.background_executor().timer(Duration::from_millis(400)).await;
            let _ = handle.update(cx, |_, window, _| {
                if let Some(h) = bakin_ui::window::hwnd(window) {
                    crate::capture::save(h, &out.to_string_lossy());
                }
            });
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
}
