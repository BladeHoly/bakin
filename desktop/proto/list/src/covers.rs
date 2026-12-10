//! Synthetic covers (procedural gradients and shapes, never real art) and the
//! thumbnail step: decode a 640x640 JPEG and reduce it to the exact physical size.

use fast_image_resize::{self as fr, images::Image as FrImage};
use image::{ImageBuffer, Rgb, RgbImage, RgbaImage};
use std::path::{Path, PathBuf};

pub const COVER_PX: u32 = 640;

pub fn cover_path(dir: &Path, n: usize) -> PathBuf {
    dir.join(format!("cover_{n:04}.jpg"))
}

pub fn thumb_path(dir: &Path, n: usize, w: u32, h: u32) -> PathBuf {
    dir.join(format!("thumbs_{w}x{h}")).join(format!("cover_{n:04}.jpg"))
}

/// Small deterministic PRNG (xorshift) so every run draws the same covers.
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn f(&mut self) -> f32 {
        (self.next() % 10_000) as f32 / 10_000.0
    }
}

fn hsv(h: f32, s: f32, v: f32) -> [f32; 3] {
    let i = (h * 6.0).floor();
    let f = h * 6.0 - i;
    let (p, q, t) = (v * (1.0 - s), v * (1.0 - f * s), v * (1.0 - (1.0 - f) * s));
    match i as i32 % 6 {
        0 => [v, t, p],
        1 => [q, v, p],
        2 => [p, v, t],
        3 => [p, q, v],
        4 => [t, p, v],
        _ => [v, p, q],
    }
}

/// One procedural cover: a two-colour gradient, a few soft circles and stripes.
pub fn make_cover(n: usize) -> RgbImage {
    let mut r = Rng(0x9E37_79B9_7F4A_7C15 ^ ((n as u64 + 1) * 0x1000_0000_01B3));
    for _ in 0..4 {
        r.next();
    }
    let a = hsv(r.f(), 0.5 + r.f() * 0.5, 0.35 + r.f() * 0.6);
    let b = hsv(r.f(), 0.4 + r.f() * 0.6, 0.15 + r.f() * 0.6);
    let angle = r.f() * std::f32::consts::TAU;
    let (dx, dy) = (angle.cos(), angle.sin());
    let circles: Vec<(f32, f32, f32, [f32; 3])> = (0..(2 + r.next() % 5))
        .map(|_| (r.f(), r.f(), 0.05 + r.f() * 0.3, hsv(r.f(), 0.3 + r.f() * 0.7, 0.4 + r.f() * 0.6)))
        .collect();
    let stripes = r.next() % 3 == 0;
    let freq = 4.0 + r.f() * 20.0;
    ImageBuffer::from_fn(COVER_PX, COVER_PX, |x, y| {
        let u = x as f32 / COVER_PX as f32;
        let v = y as f32 / COVER_PX as f32;
        let t = ((u - 0.5) * dx + (v - 0.5) * dy + 0.5).clamp(0.0, 1.0);
        let mut c = [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t];
        for (cx, cy, rad, col) in &circles {
            let d = ((u - cx).powi(2) + (v - cy).powi(2)).sqrt();
            let k = (1.0 - (d / rad)).clamp(0.0, 1.0).powf(0.6) * 0.8;
            for i in 0..3 {
                c[i] = c[i] * (1.0 - k) + col[i] * k;
            }
        }
        if stripes && ((u + v) * freq).fract() < 0.18 {
            for ch in &mut c {
                *ch *= 0.75;
            }
        }
        Rgb([(c[0] * 255.0) as u8, (c[1] * 255.0) as u8, (c[2] * 255.0) as u8])
    })
}

pub fn generate(dir: &Path, count: usize, thumb_sizes: &[(u32, u32)]) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    for (w, h) in thumb_sizes {
        std::fs::create_dir_all(dir.join(format!("thumbs_{w}x{h}")))?;
    }
    let threads = 4;
    std::thread::scope(|s| {
        for t in 0..threads {
            s.spawn(move || {
                for n in (t..count).step_by(threads) {
                    let p = cover_path(dir, n);
                    if !p.exists() {
                        make_cover(n).save(&p).expect("save cover");
                    }
                    for &(w, h) in thumb_sizes {
                        let tp = thumb_path(dir, n, w, h);
                        if !tp.exists() {
                            let bgra = thumbnail_bgra(&p, w, h).expect("thumb");
                            // back to RGB for the on-disk JPEG (as a disk thumbnail cache would hold it)
                            let rgb: RgbImage = ImageBuffer::from_fn(w, h, |x, y| {
                                let px = bgra.get_pixel(x, y).0;
                                Rgb([px[2], px[1], px[0]])
                            });
                            rgb.save(&tp).expect("save thumb");
                        }
                    }
                }
            });
        }
    });
    Ok(())
}

/// Decode `src` and reduce it to exactly `w`x`h` physical pixels (centre crop to the
/// aspect ratio), returned in BGRA as GPUI's `RenderImage` expects.
pub fn thumbnail_bgra(src: &Path, w: u32, h: u32) -> Result<RgbaImage, String> {
    let decoded = image::open(src).map_err(|e| e.to_string())?.into_rgb8();
    let src_img = FrImage::from_vec_u8(decoded.width(), decoded.height(), decoded.into_raw(), fr::PixelType::U8x3)
        .map_err(|e| e.to_string())?;
    let mut dst = FrImage::new(w, h, fr::PixelType::U8x3);
    let opts = fr::ResizeOptions::new()
        .resize_alg(fr::ResizeAlg::Convolution(fr::FilterType::CatmullRom))
        .fit_into_destination(Some((0.5, 0.5)));
    fr::Resizer::new().resize(&src_img, &mut dst, &opts).map_err(|e| e.to_string())?;
    let rgb = dst.into_vec();
    let mut out = Vec::with_capacity((w * h * 4) as usize);
    for px in rgb.chunks_exact(3) {
        out.extend_from_slice(&[px[2], px[1], px[0], 255]);
    }
    RgbaImage::from_raw(w, h, out).ok_or_else(|| "buffer".into())
}
