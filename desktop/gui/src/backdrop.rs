//! The window's background and its frost (PLAN-1.0 §3 «Vidrio» (b); approved by the user's eye in
//! Z2, desktop/proto/glass/RESULTS.md).
//!
//! Bakin's static procedural background (a port of the web app's `drawBackdrop()`, gone since β B3: four
//! soft lights and a grain) is drawn once at the window's size, and a frosted copy of it is made
//! once at half resolution: Gaussian σ = `--gm-blur-lg` / 2 and `saturate(--gm-saturation-md)`,
//! what glass-midas' frost does with `backdrop-filter` in CSS. A frost [`Surface`] then paints the
//! part of the frosted copy under itself, plus tint, rim and lift: no shader, no live blur.
//!
//! Both images are built off the UI thread when the window size has held for
//! [`SETTLE_MS`]; meanwhile the last ones stretch to the window (soft lights don't show it).
//!
//! [`Surface`]: crate::components::Surface

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui::{App, Bounds, Context, Corners, Pixels, RenderImage, Size, Task, Window, WindowId};
use image::RgbaImage;

use crate::tokens;

/// The four soft lights of the backdrop: (x, y, radius) as fractions, like app.js.
const LIGHTS: [(f32, f32, f32); 4] = [(0.1, 0.08, 0.7), (0.92, 0.22, 0.6), (0.58, 1.0, 0.75), (0.3, 0.62, 0.42)];
const HUES: [[f32; 3]; 4] = [[124.0, 92.0, 255.0], [40.0, 190.0, 170.0], [210.0, 80.0, 190.0], [90.0, 120.0, 255.0]];
/// `--c-base`, under the lights.
const BASE: [f32; 3] = [
    ((tokens::C_BASE >> 24) & 0xff) as f32,
    ((tokens::C_BASE >> 16) & 0xff) as f32,
    ((tokens::C_BASE >> 8) & 0xff) as f32,
];

/// The images are built at the window size rounded up to this (fewer rebuilds while resizing).
pub const BUCKET: u32 = 64;
/// A new size must hold this long before the images are rebuilt.
pub const SETTLE_MS: u64 = 150;

/// The backdrop at `w`×`h` logical px (the web canvas is CSS-sized too, then stretched by the
/// device pixel ratio), as straight RGBA.
pub fn draw_backdrop(w: u32, h: u32) -> RgbaImage {
    draw_backdrop_with(w, h, &HUES)
}

/// A colour in OKLCh: lightness (0–1), chroma (0–~0.37) and hue (degrees).
pub type Lch = [f32; 3];

/// A cover's colour (2026-12-09; it used to be `coverTint` in app.js, a saturation-weighted mean
/// hue that dark warm shadows pulled to orange and that always came out at one lightness and
/// saturation: «siempre los mismos 5–6 colores»). `main` is the cover's most characteristic
/// colourful cluster, `accent` a second one of another hue if the cover has it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tint {
    pub main: Lch,
    pub accent: Option<Lch>,
}

impl Tint {
    /// A tint of one colour (tests, a hue picked by hand).
    pub fn of(main: Lch) -> Tint {
        Tint { main, accent: None }
    }
}

fn to_linear(c: f32) -> f32 {
    if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}

fn to_gamma(c: f32) -> f32 {
    if c <= 0.003_130_8 { c * 12.92 } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 }
}

/// sRGB (0–255) → OKLab.
pub fn oklab(rgb: [f32; 3]) -> [f32; 3] {
    let [r, g, b] = rgb.map(|c| to_linear(c / 255.0));
    let l = (0.412_221_46 * r + 0.536_332_55 * g + 0.051_445_995 * b).cbrt();
    let m = (0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b).cbrt();
    let s = (0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b).cbrt();
    [
        0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s,
        1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s,
        0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s,
    ]
}

/// OKLab → linear sRGB (may fall outside 0–1).
fn linear_of(lab: [f32; 3]) -> [f32; 3] {
    let [l, a, b] = lab;
    let l_ = (l + 0.396_337_78 * a + 0.215_803_76 * b).powi(3);
    let m_ = (l - 0.105_561_346 * a - 0.063_854_17 * b).powi(3);
    let s_ = (l - 0.089_484_18 * a - 1.291_485_5 * b).powi(3);
    [
        4.076_741_7 * l_ - 3.307_711_6 * m_ + 0.230_969_94 * s_,
        -1.268_438 * l_ + 2.609_757_4 * m_ - 0.341_319_38 * s_,
        -0.004_196_086_3 * l_ - 0.703_418_6 * m_ + 1.707_614_7 * s_,
    ]
}

/// OKLab → (lightness, chroma, hue°).
pub fn lch_of(lab: [f32; 3]) -> Lch {
    [lab[0], (lab[1] * lab[1] + lab[2] * lab[2]).sqrt(), (lab[2].atan2(lab[1]).to_degrees() + 360.0) % 360.0]
}

/// OKLCh → sRGB 0–255, the chroma lowered until it fits (the hue and lightness stay).
pub fn rgb_of(lch: Lch) -> [f32; 3] {
    let [l, mut c, h] = lch;
    let (cos, sin) = (h.to_radians().cos(), h.to_radians().sin());
    loop {
        let lin = linear_of([l, c * cos, c * sin]);
        if lin.iter().all(|v| (-0.000_5..=1.000_5).contains(v)) || c <= 0.0 {
            return lin.map(|v| (to_gamma(v.clamp(0.0, 1.0)) * 255.0).round());
        }
        c = (c - 0.004).max(0.0);
    }
}

/// The shortest way around the circle between two hues (0–180).
pub fn hue_gap(a: f32, b: f32) -> f32 {
    let d = (a - b).rem_euclid(360.0);
    d.min(360.0 - d)
}

/// The four lights' colours (`backdropHues`): the fixed ones, or the cover's own colours. Each
/// keeps the cover's hue; lightness and chroma move only into the range where the backdrop stays
/// dark enough for the interface's text (≥ 4.5:1, docs/DESIGN.md) and still shows the colour.
pub fn hues_for(tint: Option<Tint>) -> [[f32; 3]; 4] {
    let Some(t) = tint else { return HUES };
    // the cover's lightness, squeezed into 0.50–0.78: a dark cover gives deeper lights
    let light = |l: f32| (0.5 + 0.4 * (l - 0.25)).clamp(0.5, 0.78);
    // its chroma, a little stronger (the lights are faint over the dark base), never neon
    let chroma = |c: f32| (c * 1.25).clamp(0.05, 0.2);
    let [l, c, h] = t.main;
    let accent = t.accent.unwrap_or([l, c, (h + 20.0) % 360.0]);
    [
        rgb_of([light(l), chroma(c), h]),
        rgb_of([light(accent[0]), chroma(accent[1]), accent[2]]),
        rgb_of([light(l) - 0.06, chroma(c), h]),
        rgb_of([(light(l) + 0.06).min(0.82), chroma(c) * 0.8, h]),
    ]
}

/// A colourful cluster must be at least this chroma, this light and this share of the cover.
const MIN_CHROMA: f32 = 0.035;
const MIN_LIGHT: f32 = 0.2;
const MIN_SHARE: f32 = 0.02;

/// The cover's colour: its pixels (at most 32×32) in OKLab, grouped by k-means (6 clusters,
/// seeded with the pixels farthest apart, so the same cover always gives the same colour);
/// the colourful clusters (chroma ≥ 0.035, not near-black, ≥ 2 % of the cover) are scored by
/// share^0.6 × chroma (what covers more of it, and what's vivid) and the best is the tint; the
/// best one at least 30° away is the accent. A grey or dark cover → None (the usual colours).
pub fn cover_tint(cover: &RgbaImage) -> Option<Tint> {
    let small;
    let img = if cover.width() > 32 || cover.height() > 32 {
        small = image::imageops::resize(cover, 32, 32, image::imageops::FilterType::Triangle);
        &small
    } else {
        cover
    };
    let px: Vec<[f32; 3]> = img.pixels().filter(|p| p[3] >= 128).map(|p| oklab([p[0] as f32, p[1] as f32, p[2] as f32])).collect();
    if px.is_empty() {
        return None;
    }
    let d2 = |a: &[f32; 3], b: &[f32; 3]| (a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2);
    // seeds: the pixel nearest the mean, then each time the one farthest from every seed
    let k = 6.min(px.len());
    let n = px.len() as f32;
    let mean = px.iter().fold([0.0; 3], |m, p| [m[0] + p[0] / n, m[1] + p[1] / n, m[2] + p[2] / n]);
    let first = px.iter().min_by(|a, b| d2(a, &mean).total_cmp(&d2(b, &mean))).copied().unwrap_or(mean);
    let mut centers = vec![first];
    while centers.len() < k {
        let far = px.iter().max_by(|a, b| {
            let da = centers.iter().map(|c| d2(a, c)).fold(f32::MAX, f32::min);
            let db = centers.iter().map(|c| d2(b, c)).fold(f32::MAX, f32::min);
            da.total_cmp(&db)
        });
        match far {
            Some(f) if centers.iter().all(|c| d2(f, c) > 1e-6) => centers.push(*f),
            _ => break,
        }
    }
    let mut counts = vec![0usize; centers.len()];
    for _ in 0..12 {
        let mut sums = vec![[0f32; 3]; centers.len()];
        counts.iter_mut().for_each(|c| *c = 0);
        for p in &px {
            let i = (0..centers.len()).min_by(|&a, &b| d2(p, &centers[a]).total_cmp(&d2(p, &centers[b]))).unwrap_or(0);
            counts[i] += 1;
            for j in 0..3 {
                sums[i][j] += p[j];
            }
        }
        let mut moved = false;
        for (i, c) in centers.iter_mut().enumerate() {
            if counts[i] > 0 {
                let m = sums[i].map(|s| s / counts[i] as f32);
                moved |= d2(&m, c) > 1e-8;
                *c = m;
            }
        }
        if !moved {
            break;
        }
    }
    let mut colourful: Vec<(f32, Lch)> = centers
        .iter()
        .zip(&counts)
        .map(|(c, &count)| (count as f32 / n, lch_of(*c)))
        .filter(|(share, lch)| *share >= MIN_SHARE && lch[1] >= MIN_CHROMA && lch[0] >= MIN_LIGHT)
        .map(|(share, lch)| (share.powf(0.6) * lch[1], lch))
        .collect();
    colourful.sort_by(|a, b| b.0.total_cmp(&a.0));
    let main = colourful.first()?.1;
    let accent = colourful.iter().skip(1).find(|(_, c)| hue_gap(c[2], main[2]) >= 30.0).map(|(_, c)| *c);
    Some(Tint { main, accent })
}

/// `retintBackdrop`'s «same»: a change under 6° of hue, 0.02 of chroma and 0.04 of lightness
/// (and the same for the accent) doesn't redraw.
pub fn same_tint(a: Option<Tint>, b: Option<Tint>) -> bool {
    let close = |x: Lch, y: Lch| hue_gap(x[2], y[2]) < 6.0 && (x[1] - y[1]).abs() < 0.02 && (x[0] - y[0]).abs() < 0.04;
    match (a, b) {
        (None, None) => true,
        (Some(a), Some(b)) => {
            close(a.main, b.main)
                && match (a.accent, b.accent) {
                    (None, None) => true,
                    (Some(x), Some(y)) => close(x, y),
                    _ => false,
                }
        }
        _ => false,
    }
}

/// [`draw_backdrop`] with these four light colours ([`hues_for`]).
pub fn draw_backdrop_with(w: u32, h: u32, hues: &[[f32; 3]; 4]) -> RgbaImage {
    let (w, h) = (w.max(1), h.max(1));
    let mut px = vec![BASE; (w * h) as usize];
    let big = w.max(h) as f32;
    for (i, (lx, ly, lr)) in LIGHTS.iter().enumerate() {
        let c = hues[i % hues.len()];
        let (cx, cy, r) = (lx * w as f32, ly * h as f32, big * lr);
        for y in 0..h {
            for x in 0..w {
                // canvas samples at pixel centres
                let dx = x as f32 + 0.5 - cx;
                let dy = y as f32 + 0.5 - cy;
                let t = ((dx * dx + dy * dy).sqrt() / r).min(1.0);
                let a = 0.17 * (1.0 - t);
                let p = &mut px[(y * w + x) as usize];
                for k in 0..3 {
                    p[k] = p[k] * (1.0 - a) + c[k] * a;
                }
            }
        }
    }
    // Grain, same seed and xorshift as app.js, so the gradients don't band.
    let mut img = RgbaImage::new(w, h);
    let mut s: u32 = 0x2f6b1d3;
    for (i, p) in img.pixels_mut().enumerate() {
        s ^= s << 13;
        s ^= s >> 17;
        s ^= s << 5;
        let n = ((s >> 24) as f32 - 128.0) / 32.0;
        let q = px[i];
        let v = |c: f32| (c.round() + n).round().clamp(0.0, 255.0) as u8;
        *p = image::Rgba([v(q[0]), v(q[1]), v(q[2]), 255]);
    }
    img
}

/// Half-resolution frosted copy: 2×2 box downsample, a Gaussian of σ = blur/2 (three box passes
/// per axis) and CSS `saturate()`. GPUI scales it up linearly when a surface paints its part.
pub fn frost(src: &RgbaImage) -> RgbaImage {
    frost_with(src, Frost::default())
}

/// How the frost is made: glass-midas' `--gm-blur-*` and `--gm-saturation-*` (Apariencia ›
/// «Personalizado»; the default is what the user approved in Z2: blur lg, saturation md).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frost {
    pub blur: f32,
    pub saturation: f32,
}

impl Default for Frost {
    fn default() -> Self {
        Frost { blur: tokens::GM_BLUR_LG, saturation: tokens::GM_SATURATION_MD }
    }
}

/// [`frost`] with these parameters.
pub fn frost_with(src: &RgbaImage, params: Frost) -> RgbaImage {
    let (w, h, buf) = blurred_half(src, params.blur);
    saturated(&buf, w, h, params.saturation)
}

/// [`frost_with`], the same frost without `saturate()` (glass-midas' refraction tier is
/// `blur() url(#refraction)` with no saturation; only its blur tier, lite and dialogs, saturates)
/// and its `saturate(4)` copy (the refraction tier's lit rim).
pub fn frost_pair(src: &RgbaImage, params: Frost) -> (RgbaImage, RgbaImage, RgbaImage) {
    let (w, h, buf) = blurred_half(src, params.blur);
    (saturated(&buf, w, h, params.saturation), saturated(&buf, w, h, 1.0), saturated(&buf, w, h, 4.0))
}

/// The 2×2 downsample and the Gaussian of σ = `blur` (full-resolution px).
fn blurred_half(src: &RgbaImage, blur: f32) -> (u32, u32, Vec<[f32; 3]>) {
    let (w, h) = ((src.width() / 2).max(1), (src.height() / 2).max(1));
    let mut buf = vec![[0f32; 3]; (w * h) as usize];
    for y in 0..h {
        for x in 0..w {
            let mut acc = [0f32; 3];
            for (ox, oy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                let p = src.get_pixel((2 * x + ox).min(src.width() - 1), (2 * y + oy).min(src.height() - 1));
                for k in 0..3 {
                    acc[k] += p[k] as f32 * 0.25;
                }
            }
            buf[(y * w + x) as usize] = acc;
        }
    }
    // σ = blur / 2 half-resolution px = CSS `blur(<blur>)` (σ in full-resolution px), exactly as
    // the prototype the user approved (Z2: 0,7/255 from the web frost)
    let sigma = blur / 2.0;
    for r in box_radii(sigma) {
        box_blur_h(&mut buf, w, h, r);
        box_blur_v(&mut buf, w, h, r);
    }
    (w, h, buf)
}

/// CSS `saturate(s)` of a blurred buffer, as a picture.
fn saturated(buf: &[[f32; 3]], w: u32, h: u32, s: f32) -> RgbaImage {
    let mut out = RgbaImage::new(w, h);
    for (i, p) in out.pixels_mut().enumerate() {
        let [r, g, b] = buf[i];
        let rr = (0.213 + 0.787 * s) * r + (0.715 - 0.715 * s) * g + (0.072 - 0.072 * s) * b;
        let gg = (0.213 - 0.213 * s) * r + (0.715 + 0.285 * s) * g + (0.072 - 0.072 * s) * b;
        let bb = (0.213 - 0.213 * s) * r + (0.715 - 0.715 * s) * g + (0.072 + 0.928 * s) * b;
        let c = |v: f32| v.round().clamp(0.0, 255.0) as u8;
        *p = image::Rgba([c(rr), c(gg), c(bb), 255]);
    }
    out
}

/// Box radii whose three passes approximate a Gaussian of `sigma` (Kovesi's method).
fn box_radii(sigma: f32) -> [usize; 3] {
    let n = 3.0;
    let w_ideal = (12.0 * sigma * sigma / n + 1.0).sqrt();
    let mut wl = w_ideal.floor() as i32;
    if wl % 2 == 0 {
        wl -= 1;
    }
    let wu = wl + 2;
    let m_ideal = (12.0 * sigma * sigma - n * (wl * wl) as f32 - 4.0 * n * wl as f32 - 3.0 * n) / (-4.0 * wl as f32 - 4.0);
    let m = m_ideal.round() as i32;
    let r = |i: i32| (((if i < m { wl } else { wu }) - 1) / 2).max(0) as usize;
    [r(0), r(1), r(2)]
}

fn box_blur_h(buf: &mut [[f32; 3]], w: u32, h: u32, r: usize) {
    let (w, h) = (w as usize, h as usize);
    let mut line = vec![[0f32; 3]; w];
    let norm = 1.0 / (2 * r + 1) as f32;
    for y in 0..h {
        let row = &buf[y * w..(y + 1) * w];
        let at = |i: isize| row[i.clamp(0, w as isize - 1) as usize];
        let mut acc = [0f32; 3];
        for i in -(r as isize)..=(r as isize) {
            let p = at(i);
            for k in 0..3 {
                acc[k] += p[k];
            }
        }
        for (x, out) in line.iter_mut().enumerate() {
            *out = [acc[0] * norm, acc[1] * norm, acc[2] * norm];
            let add = at(x as isize + r as isize + 1);
            let sub = at(x as isize - r as isize);
            for k in 0..3 {
                acc[k] += add[k] - sub[k];
            }
        }
        buf[y * w..(y + 1) * w].copy_from_slice(&line);
    }
}

fn box_blur_v(buf: &mut [[f32; 3]], w: u32, h: u32, r: usize) {
    let (w, h) = (w as usize, h as usize);
    let mut col = vec![[0f32; 3]; h];
    let norm = 1.0 / (2 * r + 1) as f32;
    for x in 0..w {
        let at = |buf: &[[f32; 3]], i: isize| buf[i.clamp(0, h as isize - 1) as usize * w + x];
        let mut acc = [0f32; 3];
        for i in -(r as isize)..=(r as isize) {
            let p = at(buf, i);
            for k in 0..3 {
                acc[k] += p[k];
            }
        }
        for (y, out) in col.iter_mut().enumerate() {
            *out = [acc[0] * norm, acc[1] * norm, acc[2] * norm];
            let add = at(buf, y as isize + r as isize + 1);
            let sub = at(buf, y as isize - r as isize);
            for k in 0..3 {
                acc[k] += add[k] - sub[k];
            }
        }
        for (y, v) in col.iter().enumerate() {
            buf[y * w + x] = *v;
        }
    }
}

/// GPUI's `RenderImage` wants BGRA.
pub fn render_image(mut img: RgbaImage) -> Arc<RenderImage> {
    for p in img.pixels_mut() {
        p.0.swap(0, 2);
    }
    Arc::new(RenderImage::new(vec![image::Frame::new(img)]))
}

/// The background and its frost, built for one size (and tint).
pub struct Images {
    pub size: (u32, u32),
    pub tint: Option<Tint>,
    pub frost: Frost,
    /// Pure black instead of the lights (Apariencia's Noche / OLED).
    pub black: bool,
    pub background: Arc<RenderImage>,
    pub frosted: Arc<RenderImage>,
    /// The frost without `saturate()` (glass-midas' refraction tier).
    pub frosted_plain: Arc<RenderImage>,
    /// `saturate(4)` of the plain frost: what the refraction tier lights its rim with
    /// (glass.js `specularSaturation ?? 4`, the «vividRim» of its filter).
    pub vivid: Arc<RenderImage>,
    pub build_ms: f64,
}

impl Images {
    pub fn build(w: u32, h: u32) -> Images {
        Images::build_tinted(w, h, None)
    }

    pub fn build_tinted(w: u32, h: u32, tint: Option<Tint>) -> Images {
        Images::build_with(w, h, tint, Frost::default())
    }

    /// Any picture as the background, and its frost (the glass comparison's stage, B13 (e)).
    pub fn from_picture(bg: RgbaImage, params: Frost) -> Images {
        let t = std::time::Instant::now();
        let (fr, plain, vivid) = frost_pair(&bg, params);
        Images {
            size: (bg.width(), bg.height()),
            tint: None,
            frost: params,
            black: false,
            background: render_image(bg),
            frosted: render_image(fr),
            frosted_plain: render_image(plain),
            vivid: render_image(vivid),
            build_ms: t.elapsed().as_secs_f64() * 1000.0,
        }
    }

    pub fn build_with(w: u32, h: u32, tint: Option<Tint>, params: Frost) -> Images {
        Images::build_full(w, h, tint, params, false)
    }

    /// [`Images::build_with`], on pure black when `black` (no lights, no grain: an OLED pixel
    /// stays off, and so does the frost of it).
    pub fn build_full(w: u32, h: u32, tint: Option<Tint>, params: Frost, black: bool) -> Images {
        let t = std::time::Instant::now();
        let bg = if black { RgbaImage::from_pixel(w.max(1), h.max(1), image::Rgba([0, 0, 0, 255])) } else { draw_backdrop_with(w, h, &hues_for(tint)) };
        let (fr, plain, vivid) = frost_pair(&bg, params);
        Images {
            size: (w, h),
            tint,
            frost: params,
            black,
            background: render_image(bg),
            frosted: render_image(fr),
            frosted_plain: render_image(plain),
            vivid: render_image(vivid),
            build_ms: t.elapsed().as_secs_f64() * 1000.0,
        }
    }
}

/// The size the images are built at for a viewport: rounded up to [`BUCKET`].
pub fn target_size(viewport: Size<Pixels>) -> (u32, u32) {
    let up = |v: f32| ((v.max(1.0).ceil() as u32).div_ceil(BUCKET)) * BUCKET;
    (up(viewport.width.into()), up(viewport.height.into()))
}

/// The new background fades in over the old one in this long (`canvas.backdrop` transition
/// 0.8 s); the old one goes when it ends (the web removes it at 900 ms).
pub const FADE_MS: u64 = 800;

/// How opaque the old and the new background are painted while the new one fades in over the old
/// (eased progress `e`, 0–1), for a window that paints `fill` of its background (Apariencia: 1
/// opaque, less lets the desktop through).
///
/// The window must stay exactly as see-through as its look the whole fade (QA C1015). The old
/// background used to be painted whole under the fading new one: with Cristal (25 %) every
/// change of song with «Con el color de la portada», and every change of look, made the window
/// opaque for the fade (Bakin Original's look) and then see-through again at once — the user's
/// «switch-back al look estándar… se pone transparente». Now the new one is `e·fill` and the old
/// one what's left so that, one over the other, they cover exactly `fill`
/// (`new + old·(1 − new) = fill`) and mix as `e` says. An opaque look (fill 1) is the same as
/// before: the old one whole under the new.
pub fn fade_opacities(fill: f32, e: f32) -> (f32, f32) {
    let (fill, e) = (fill.clamp(0.0, 1.0), e.clamp(0.0, 1.0));
    let new = e * fill;
    let old = if new >= 1.0 { 0.0 } else { (fill * (1.0 - e) / (1.0 - new)).clamp(0.0, 1.0) };
    (old, new)
}

/// What two layers cover, the second over the first (alpha compositing).
pub fn covered(under: f32, over: f32) -> f32 {
    over + under * (1.0 - over)
}

thread_local! {
    /// The images each window paints with this frame (set by its [`Backdrop`]).
    static CURRENT: RefCell<HashMap<WindowId, Rc<Images>>> = RefCell::new(HashMap::new());
    /// The frost surfaces paint while a new background fades in: the old one for the first half,
    /// then the new one (a frost can't fade: it's one picture per surface).
    static FROST: RefCell<HashMap<WindowId, Rc<Images>>> = RefCell::new(HashMap::new());
}

/// The images of this window, if its root has a [`Backdrop`].
pub fn current(window: &Window) -> Option<Rc<Images>> {
    let id = window.window_handle().window_id();
    CURRENT.with(|c| c.borrow().get(&id).cloned())
}

/// Sets the images a window paints with, for a root without a [`Backdrop`] (the glass board).
pub fn install(window: &Window, imgs: Rc<Images>) {
    let id = window.window_handle().window_id();
    CURRENT.with(|c| c.borrow_mut().insert(id, imgs));
}

fn current_frost(window: &Window) -> Option<Rc<Images>> {
    let id = window.window_handle().window_id();
    FROST.with(|c| c.borrow().get(&id).cloned()).or_else(|| current(window))
}

/// Takes a set of images out of GPUI's atlas (QA C1030). Whoever else still holds the `Rc` (the
/// window's [`CURRENT`] until the next frame, a shell's copy) only keeps the pixels' `Arc`, never
/// the atlas texture: the old way (`Rc::try_unwrap`, else nothing) left every size the window
/// had ever been in the atlas, +30 MB of committed memory per maximize and restore (2026-12-09).
fn release(imgs: &Images, window: &mut Window, cx: &mut App) {
    for i in [&imgs.background, &imgs.frosted, &imgs.frosted_plain, &imgs.vivid] {
        cx.drop_image(i.clone(), Some(window));
    }
}

/// A window's backdrop: the root view owns one and calls [`Backdrop::ensure`] in `render`.
pub struct Backdrop {
    images: Option<Rc<Images>>,
    /// The size (and tint) being built (or waiting to settle), and its task (dropping it cancels it).
    pending: Option<((u32, u32), Option<Tint>, Frost, bool, Task<()>)>,
    /// How long a new size must hold before the images are rebuilt.
    settle_ms: u64,
    /// The cover's colour, with «Con el color de la portada» on.
    tint: Option<Tint>,
    /// How the frost is made (Apariencia).
    frost: Frost,
    /// Pure black instead of the lights (Noche / OLED).
    black: bool,
    /// The images being faded out, and when the new ones came.
    previous: Option<(Rc<Images>, std::time::Instant)>,
    /// How many times the images were built (layer-1 tests: «only on size or tint»).
    pub builds: usize,
}

impl Default for Backdrop {
    fn default() -> Self {
        Backdrop { images: None, pending: None, settle_ms: SETTLE_MS, tint: None, frost: Frost::default(), black: false, previous: None, builds: 0 }
    }
}

/// Implemented by the root views that own a [`Backdrop`], so the rebuild can reach it.
pub trait HasBackdrop: 'static + Sized {
    fn backdrop(&mut self) -> &mut Backdrop;
}

impl Backdrop {
    /// A backdrop that waits `ms` after the last size change (the main window: 350 ms, the web's
    /// resize debounce).
    pub fn with_settle(ms: u64) -> Self {
        Backdrop { settle_ms: ms, ..Default::default() }
    }

    pub fn images(&self) -> Option<&Rc<Images>> {
        self.images.as_ref()
    }

    pub fn tint(&self) -> Option<Tint> {
        self.tint
    }

    /// The cover's colour changed (or the option went off: None). Returns whether the
    /// background will be drawn again (`retintBackdrop`: a small change doesn't).
    pub fn set_tint(&mut self, tint: Option<Tint>) -> bool {
        if same_tint(tint, self.tint) {
            return false;
        }
        self.tint = tint;
        true
    }

    /// Apariencia changed the frost (blur, saturation): true when it will be built again.
    pub fn set_frost(&mut self, params: Frost) -> bool {
        if params == self.frost {
            return false;
        }
        self.frost = params;
        true
    }

    pub fn frost(&self) -> Frost {
        self.frost
    }

    /// Apariencia changed the ground (black or the lights): true when it will be built again.
    pub fn set_black(&mut self, black: bool) -> bool {
        if black == self.black {
            return false;
        }
        self.black = black;
        true
    }

    pub fn black(&self) -> bool {
        self.black
    }

    /// While the new background fades in: the old images and how far the fade is (0–1).
    pub fn fading(&self) -> Option<(Rc<Images>, f32)> {
        let (old, since) = self.previous.as_ref()?;
        let t = since.elapsed().as_secs_f32() * 1000.0 / FADE_MS as f32;
        (t < 1.0).then(|| (old.clone(), t.max(0.0)))
    }

    /// Makes sure this window has its images: the first time at once (so the first frame has
    /// its background), later off the UI thread once the size settles.
    pub fn ensure<V: HasBackdrop>(&mut self, window: &mut Window, cx: &mut Context<V>) {
        let target = target_size(window.viewport_size());
        let tint = self.tint;
        let params = self.frost;
        let black = self.black;
        let id = window.window_handle().window_id();
        match &self.images {
            None => {
                let imgs = Rc::new(Images::build_full(target.0, target.1, tint, params, black));
                self.builds += 1;
                self.images = Some(imgs);
            }
            Some(imgs) if imgs.size == target && same_tint(imgs.tint, tint) && imgs.frost == params && imgs.black == black => {
                self.pending = None;
            }
            Some(imgs) => {
                // a new tint redraws right away; a new size waits until it settles
                let wait = if imgs.size == target { 0 } else { self.settle_ms };
                if self.pending.as_ref().is_none_or(|(t, ti, p, b, _)| *t != target || !same_tint(*ti, tint) || *p != params || *b != black) {
                    let task = cx.spawn_in(window, async move |this, cx| {
                        if wait > 0 {
                            cx.background_executor().timer(Duration::from_millis(wait)).await;
                        }
                        let built = cx.background_executor().spawn(async move { Images::build_full(target.0, target.1, tint, params, black) }).await;
                        let _ = this.update_in(cx, |view, window, cx| {
                            let b = view.backdrop();
                            let old = b.images.replace(Rc::new(built));
                            b.builds += 1;
                            b.pending = None;
                            // the new one fades in over the old (not while resizing: it would
                            // fade on every settle; nor without animations)
                            let fade = crate::motion::enabled() && old.as_ref().is_some_and(|o| o.size == target);
                            let replaced = b.previous.take().map(|(p, _)| p);
                            // what this window paints with from now on (the old ones are let go
                            // below: nothing may paint them again, or they'd go back to the atlas)
                            if let Some(new) = &b.images {
                                let new = new.clone();
                                CURRENT.with(|c| c.borrow_mut().insert(id, new));
                            }
                            if fade {
                                b.previous = old.map(|o| (o, std::time::Instant::now()));
                            } else if let Some(old) = old {
                                FROST.with(|c| c.borrow_mut().remove(&id));
                                release(&old, window, cx);
                            }
                            if let Some(p) = replaced {
                                FROST.with(|c| c.borrow_mut().remove(&id));
                                release(&p, window, cx);
                            }
                            cx.notify();
                        });
                    });
                    self.pending = Some((target, tint, params, black, task));
                }
            }
        }
        // the fade: a frame each vsync while it lasts, then the old images go
        let frost_from = match self.fading() {
            Some((old, t)) => {
                window.request_animation_frame();
                (t < 0.5).then_some(old)
            }
            None => {
                if let Some((old, _)) = self.previous.take() {
                    FROST.with(|c| c.borrow_mut().remove(&id));
                    release(&old, window, cx);
                }
                None
            }
        };
        FROST.with(|c| match frost_from {
            Some(f) => {
                c.borrow_mut().insert(id, f);
            }
            None => {
                c.borrow_mut().remove(&id);
            }
        });
        if let Some(imgs) = &self.images {
            let imgs = imgs.clone();
            CURRENT.with(|c| c.borrow_mut().insert(id, imgs));
        }
    }

    /// Forgets the window (when it closes).
    pub fn forget(window: WindowId) {
        CURRENT.with(|c| c.borrow_mut().remove(&window));
        FROST.with(|c| c.borrow_mut().remove(&window));
    }
}

/// Paints the background over the whole window (call from a canvas at the root).
pub fn paint_background(window: &mut Window) {
    if let Some(imgs) = current(window) {
        paint_images(&imgs, window);
    } else {
        let vp = viewport(window);
        window.paint_quad(gpui::fill(vp, crate::color(tokens::C_BASE)));
    }
}

/// Paints these images' background over the whole window (the old one of a fade, under the new).
pub fn paint_images(imgs: &Images, window: &mut Window) {
    let vp = viewport(window);
    let _ = window.paint_image(vp, vp, Corners::default(), imgs.background.clone(), 0, false);
}

/// Paints the frost under a surface at `bounds`: the matching part of the frosted copy.
pub fn paint_frost(bounds: Bounds<Pixels>, radius: Pixels, window: &mut Window) -> bool {
    paint_frost_as(bounds, radius, true, window)
}

/// The `saturate(4)` frost under a surface at `bounds` (the refraction tier's lit rim: the caller
/// covers all but a ring along the edge with the plain frost again, and sets the strength with
/// the opacity around it).
pub fn paint_vivid(bounds: Bounds<Pixels>, radius: Pixels, window: &mut Window) {
    let Some(imgs) = current_frost(window) else { return };
    let vp = viewport(window);
    let _ = window.paint_image(bounds, vp, Corners::all(radius), imgs.vivid.clone(), 0, false);
}

/// [`paint_frost`], saturated (glass-midas' blur tier) or not (its refraction tier).
pub fn paint_frost_as(bounds: Bounds<Pixels>, radius: Pixels, saturate: bool, window: &mut Window) -> bool {
    let Some(imgs) = current_frost(window) else { return false };
    let vp = viewport(window);
    let img = if saturate { imgs.frosted.clone() } else { imgs.frosted_plain.clone() };
    window.paint_image(bounds, vp, Corners::all(radius), img, 0, false).is_ok()
}
fn viewport(window: &Window) -> Bounds<Pixels> {
    Bounds { origin: gpui::point(gpui::px(0.), gpui::px(0.)), size: window.viewport_size() }
}

/// For `App`-level cleanup without a window at hand.
pub fn forget_all(_cx: &mut App) {
    CURRENT.with(|c| c.borrow_mut().clear());
}

#[cfg(test)]
mod tests {
    use super::*;

    /// C1015: while a new background fades in, the window covers exactly what its look says
    /// (Cristal 25 %, Transparente 20 %, a Personalizado amount, opaque 100 %), and the two mix
    /// as the fade goes: the old one alone at the start, the new one alone at the end.
    #[test]
    fn a_fade_never_changes_how_see_through_the_window_is() {
        for fill in [1.0, 0.8, 0.5, 0.25, 0.2, 0.05, 0.0] {
            for i in 0..=20 {
                let e = i as f32 / 20.0;
                let (old, new) = fade_opacities(fill, e);
                assert!((0.0..=1.0).contains(&old) && (0.0..=1.0).contains(&new), "{fill} {e}: {old} {new}");
                assert!((covered(old, new) - fill).abs() < 1e-4, "fill {fill} at {e}: covers {}", covered(old, new));
                // what each one shows of the result: the old (1 − e), the new e
                if fill > 0.0 {
                    assert!((new / fill - e).abs() < 1e-4);
                    assert!((old * (1.0 - new) / fill - (1.0 - e)).abs() < 1e-4, "fill {fill} at {e}");
                }
            }
            assert_eq!(fade_opacities(fill, 0.0), (fill, 0.0));
            assert!(fade_opacities(fill, 1.0).0 < 1e-6);
        }
        // opaque: the old one whole under the new, as always
        for e in [0.0, 0.3, 0.9] {
            assert_eq!(fade_opacities(1.0, e).0, 1.0);
        }
        // the report: Cristal mid-fade used to cover 100 % (the old one whole), not 25 %
        assert!((covered(1.0, 0.5 * 0.25) - 0.25).abs() > 0.5);
    }

    #[test]
    fn sizes_round_up_to_the_bucket() {
        assert_eq!(target_size(gpui::size(gpui::px(960.), gpui::px(600.))), (960, 640));
        assert_eq!(target_size(gpui::size(gpui::px(961.), gpui::px(1.))), (1024, 64));
    }

    #[test]
    fn the_backdrop_is_dark_with_soft_lights_and_the_frost_is_smooth() {
        let bg = draw_backdrop(320, 200);
        let fr = frost(&bg);
        assert_eq!((fr.width(), fr.height()), (160, 100));
        // dark: every pixel well under mid-grey
        assert!(bg.pixels().all(|p| p[0] < 110 && p[1] < 110 && p[2] < 140));
        // the frost has no grain: neighbours differ by little
        let max_step = fr
            .enumerate_pixels()
            .filter(|(x, _, _)| *x + 1 < fr.width())
            .map(|(x, y, p)| (p[0] as i32 - fr.get_pixel(x + 1, y)[0] as i32).abs())
            .max()
            .unwrap();
        assert!(max_step <= 2, "{max_step}");
        // the same input gives the same picture (seeded grain)
        assert_eq!(draw_backdrop(64, 64).as_raw(), draw_backdrop(64, 64).as_raw());
    }

    /// A generated cover (never a real one): 60 % a colour of the given lightness, chroma and
    /// hue (with a little grain of lightness), 25 % a warm dark shadow, a strip of white text and
    /// a patch of the opposite hue: what album art usually has around its main colour.
    fn sample_cover(l: f32, c: f32, h: f32, seed: u32) -> RgbaImage {
        let body: Vec<[f32; 3]> = [-0.06f32, 0.0, 0.05].iter().map(|dl| rgb_of([l + dl, c, h])).collect();
        let shadow = rgb_of([0.24, 0.045, 55.0]);
        let accent = rgb_of([0.55, c, (h + 180.0) % 360.0]);
        let mut s = 0x9e37_79b9u32 ^ seed;
        RgbaImage::from_fn(64, 64, |x, y| {
            s ^= s << 13;
            s ^= s >> 17;
            s ^= s << 5;
            let p = if y < 38 { body[(s % 3) as usize] } else if y < 54 { shadow } else if x < 40 { [235.0; 3] } else { accent };
            image::Rgba([p[0] as u8, p[1] as u8, p[2] as u8, 255])
        })
    }

    /// WCAG's relative luminance of an sRGB colour (0–255).
    fn luminance(rgb: [f32; 3]) -> f32 {
        let [r, g, b] = rgb.map(|c| to_linear(c / 255.0));
        0.2126 * r + 0.7152 * g + 0.0722 * b
    }

    #[test]
    fn the_cover_tint_is_the_covers_own_colour() {
        // no tint: the usual four lights
        assert_eq!(hues_for(None), HUES);
        // a red cover: hue ~22° in OKLCh; the lights stay red
        let red = RgbaImage::from_pixel(40, 40, image::Rgba([200, 30, 40, 255]));
        let t = cover_tint(&red).unwrap();
        assert!(hue_gap(t.main[2], 22.0) < 10.0, "{t:?}");
        assert!(t.main[1] > 0.15, "{t:?}");
        let hues = hues_for(Some(t));
        assert!(hues[0][0] > hues[0][2] && hues[0][0] > hues[0][1], "{hues:?}");
        // a grey or black cover says nothing
        assert_eq!(cover_tint(&RgbaImage::from_pixel(40, 40, image::Rgba([120, 120, 120, 255]))), None);
        assert_eq!(cover_tint(&RgbaImage::from_pixel(40, 40, image::Rgba([10, 0, 30, 255]))), None);
        // a small change doesn't redraw; a new hue, chroma or lightness does
        let a = Tint::of([0.6, 0.1, 100.0]);
        assert!(same_tint(Some(a), Some(Tint::of([0.62, 0.11, 104.0]))));
        assert!(!same_tint(Some(a), Some(Tint::of([0.6, 0.1, 110.0]))));
        assert!(!same_tint(Some(a), Some(Tint::of([0.6, 0.15, 100.0]))));
        assert!(!same_tint(Some(a), Some(Tint::of([0.7, 0.1, 100.0]))));
        assert!(!same_tint(None, Some(a)));
        // the same cover always gives the same colour
        assert_eq!(cover_tint(&sample_cover(0.6, 0.1, 200.0, 1)), cover_tint(&sample_cover(0.6, 0.1, 200.0, 1)));
        // a two-colour cover: the bigger one leads, the other is the accent
        let two = RgbaImage::from_fn(40, 40, |x, _| if x < 26 { image::Rgba([30, 90, 200, 255]) } else { image::Rgba([230, 200, 40, 255]) });
        let t = cover_tint(&two).unwrap();
        assert!(hue_gap(t.main[2], 262.0) < 12.0 && hue_gap(t.accent.unwrap()[2], 100.0) < 15.0, "{t:?}");
    }

    /// QA C1026: 36 generated covers 10° apart (three lightnesses, three chromas, each with a warm
    /// shadow, white text and a patch of the opposite hue). The old `coverTint` pulled them to
    /// orange (mean hue error 26°, worst 125°; 23 colours told apart); now each light keeps its
    /// cover's hue, they are all different, and the backdrop keeps the text readable.
    #[test]
    fn every_cover_gets_its_own_colour_and_the_text_stays_readable() {
        let mut errs = vec![];
        let mut labs: Vec<[f32; 3]> = vec![];
        let mut worst_contrast = f32::MAX;
        for i in 0..36 {
            let h = i as f32 * 10.0;
            let (l, c) = ([0.42, 0.6, 0.76][i % 3], [0.06, 0.1, 0.15][(i / 3) % 3]);
            let cover = sample_cover(l, c, h, i as u32);
            let small = image::imageops::resize(&cover, 24, 24, image::imageops::FilterType::Triangle);
            let t = cover_tint(&small).unwrap_or_else(|| panic!("cover {i} gave no colour"));
            // what the cover really shows at that hue (its body after gamut mapping)
            let want = lch_of(oklab(rgb_of([l, c, h])))[2];
            let lights = hues_for(Some(t));
            let got = lch_of(oklab(lights[0]));
            errs.push(hue_gap(got[2], want));
            labs.push(oklab(lights[0]));
            // the backdrop's brightest spot under the muted ink (`--gm-ink-muted`, white at 66 %)
            let bg = draw_backdrop_with(160, 100, &lights);
            let top = bg.pixels().map(|p| [p[0] as f32, p[1] as f32, p[2] as f32]).max_by(|a, b| luminance(*a).total_cmp(&luminance(*b))).unwrap();
            let alpha = (tokens::GM_INK_MUTED & 0xff) as f32 / 255.0;
            let ink = top.map(|c| c * (1.0 - alpha) + 255.0 * alpha);
            worst_contrast = worst_contrast.min((luminance(ink) + 0.05) / (luminance(top) + 0.05));
        }
        let mean = errs.iter().sum::<f32>() / errs.len() as f32;
        let max = errs.iter().cloned().fold(0.0, f32::max);
        let mut told_apart: Vec<[f32; 3]> = vec![];
        for l in &labs {
            if told_apart.iter().all(|k| ((k[0] - l[0]).powi(2) + (k[1] - l[1]).powi(2) + (k[2] - l[2]).powi(2)).sqrt() > 0.04) {
                told_apart.push(*l);
            }
        }
        println!("tint spread: mean hue error {mean:.1}°, worst {max:.1}°, {} of 36 told apart, worst muted-text contrast {worst_contrast:.2}:1", told_apart.len());
        assert!(mean < 6.0 && max < 15.0, "mean {mean}, max {max}: {errs:?}");
        assert!(told_apart.len() >= 33, "{} of 36", told_apart.len());
        assert!(worst_contrast >= 4.5, "{worst_contrast}");
    }
}

