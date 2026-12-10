//! Mode (b): Bakin's static procedural background (a port of `drawBackdrop()` in
//! desktop/ui/app.js) drawn once to an image, and its frosted copy: blurred once at half
//! resolution on the CPU and saturated, the way glass-midas' frost does it in CSS
//! (`backdrop-filter: blur(28px) saturate(160%)`). Each glass panel is then a crop of the
//! frosted copy + tint + rim + lift, drawn by GPUI as plain sprites and quads.

use image::RgbaImage;

/// The four soft lights of the backdrop: (x, y, radius) as fractions, like app.js.
const LIGHTS: [(f32, f32, f32); 4] = [(0.1, 0.08, 0.7), (0.92, 0.22, 0.6), (0.58, 1.0, 0.75), (0.3, 0.62, 0.42)];
const HUES: [[f32; 3]; 4] = [[124.0, 92.0, 255.0], [40.0, 190.0, 170.0], [210.0, 80.0, 190.0], [90.0, 120.0, 255.0]];

/// glass-midas `--gm-blur-lg` (the frost material), in CSS px.
pub const FROST_BLUR_PX: f32 = 28.0;
/// glass-midas `--gm-saturation-md`.
pub const FROST_SATURATION: f32 = 1.6;

/// The backdrop at `w`×`h` CSS pixels (the web canvas is also CSS-sized, then stretched by
/// the device pixel ratio), as straight RGBA.
pub fn draw_backdrop(w: u32, h: u32) -> RgbaImage {
    let mut px = vec![[13.0f32, 12.0, 20.0]; (w * h) as usize]; // #0d0c14
    let big = w.max(h) as f32;
    for (i, (lx, ly, lr)) in LIGHTS.iter().enumerate() {
        let c = HUES[i % HUES.len()];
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

/// Half-resolution frosted copy: 2×2 box downsample, a Gaussian of σ = blur/2 (three box
/// passes per axis) and CSS saturate(). Returned at half size; GPUI scales it up linearly
/// when it draws a crop, which a blurred image doesn't show.
pub fn frost(src: &RgbaImage) -> RgbaImage {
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
    let sigma = FROST_BLUR_PX / 2.0;
    for r in box_radii(sigma) {
        box_blur_h(&mut buf, w, h, r);
        box_blur_v(&mut buf, w, h, r);
    }
    let s = FROST_SATURATION;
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
    let r = |i: i32| (((if i < m { wl } else { wu }) - 1) / 2) as usize;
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
        for x in 0..w {
            line[x] = [acc[0] * norm, acc[1] * norm, acc[2] * norm];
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
        for y in 0..h {
            col[y] = [acc[0] * norm, acc[1] * norm, acc[2] * norm];
            let add = at(buf, y as isize + r as isize + 1);
            let sub = at(buf, y as isize - r as isize);
            for k in 0..3 {
                acc[k] += add[k] - sub[k];
            }
        }
        for y in 0..h {
            buf[y * w + x] = col[y];
        }
    }
}

/// The crop of the half-res frosted image under a panel at (x, y, w, h) CSS px.
pub fn crop_half(frosted: &RgbaImage, x: f32, y: f32, w: f32, h: f32) -> RgbaImage {
    let (x0, y0) = ((x / 2.0).floor() as u32, (y / 2.0).floor() as u32);
    let cw = ((w / 2.0).ceil() as u32).min(frosted.width() - x0);
    let ch = ((h / 2.0).ceil() as u32).min(frosted.height() - y0);
    image::imageops::crop_imm(frosted, x0, y0, cw, ch).to_image()
}

/// GPUI's `RenderImage` wants BGRA.
pub fn to_bgra(mut img: RgbaImage) -> RgbaImage {
    for p in img.pixels_mut() {
        p.0.swap(0, 2);
    }
    img
}
