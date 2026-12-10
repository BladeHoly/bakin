//! `bakin-compare` (feature `shot`): picture tools for comparing the native window with a
//! reference (the glass comparison, `desktop/gui/reference/glass.ps1`).
//!
//!   bakin-compare qr <url>                     «En tu casa»'s QR as an SVG
//!   bakin-compare pieces | size <piece>        the pieces, and a piece's window (logical px)
//!   bakin-compare diff <native> <web> <out>    side by side (native | web | difference) and the
//!                                              numbers: share of pixels that differ, mean difference
//!   bakin-compare zoom | region …              a rectangle of both pictures, bigger or averaged
//!
//! (B3 removed the web app, and with it the reference pages of Bakin's own pieces and screens
//! that `assets`, `music-page` and `screen-page` fed.)
//!
//! Generated content only: no picture of the user's goes through here.

use std::path::Path;

use image::{Rgba, RgbaImage};

/// The largest channel difference above which a pixel counts as different (~ΔE 16 of TEST §3.3
/// on these dark greys).
const THRESHOLD: u8 = 24;

/// `zoom <a> <b> x y w h k <out>`: the same rectangle of both pictures, `k` times bigger (nearest
/// pixel), side by side: to look at a rim or a blur layer by layer (B13 (e)).
fn zoom(a: &Path, b: &Path, (x, y, w, h): (u32, u32, u32, u32), k: u32, out: &Path) {
    let (a, b) = (image::open(a).expect("a").to_rgba8(), image::open(b).expect("b").to_rgba8());
    let gap = 8;
    let mut sheet = RgbaImage::from_pixel(2 * w * k + gap, h * k, Rgba([60, 60, 70, 255]));
    for (i, img) in [&a, &b].into_iter().enumerate() {
        let ox = i as u32 * (w * k + gap);
        for yy in 0..h * k {
            for xx in 0..w * k {
                let (sx, sy) = (x + xx / k, y + yy / k);
                if sx < img.width() && sy < img.height() {
                    sheet.put_pixel(ox + xx, yy, *img.get_pixel(sx, sy));
                }
            }
        }
    }
    sheet.save(out).expect("save");
}

/// `region <a> <b> x y w h`: the mean colour of a rectangle in both pictures and their mean
/// difference per channel, as JSON.
fn region(a: &Path, b: &Path, (x, y, w, h): (u32, u32, u32, u32)) {
    let (a, b) = (image::open(a).expect("a").to_rgba8(), image::open(b).expect("b").to_rgba8());
    let (mut sa, mut sb, mut d, mut n) = ([0f64; 3], [0f64; 3], 0f64, 0f64);
    for yy in y..y + h {
        for xx in x..x + w {
            let (p, q) = (a.get_pixel(xx, yy), b.get_pixel(xx, yy));
            for k in 0..3 {
                sa[k] += p[k] as f64;
                sb[k] += q[k] as f64;
                d += (p[k] as f64 - q[k] as f64).abs() / 3.0;
            }
            n += 1.0;
        }
    }
    let m = |s: [f64; 3]| format!("[{:.1},{:.1},{:.1}]", s[0] / n, s[1] / n, s[2] / n);
    println!("{{\"a\":{},\"b\":{},\"mean_diff\":{:.2}}}", m(sa), m(sb), d / n);
}

fn diff(native: &Path, web: &Path, out: &Path) {
    let a = image::open(native).expect("native png").to_rgba8();
    let b = image::open(web).expect("web png").to_rgba8();
    let (w, h) = (a.width().max(b.width()), a.height().max(b.height()));
    let px = |img: &RgbaImage, x: u32, y: u32| if x < img.width() && y < img.height() { *img.get_pixel(x, y) } else { Rgba([0, 0, 0, 255]) };
    let mut d = RgbaImage::new(w, h);
    // only where something is drawn (either side differs from the window colour) counts: the
    // empty margin would make any two pictures look alike
    let base = [0x0d_u8, 0x0c, 0x14];
    let drawn = |p: Rgba<u8>| (0..3).any(|k| p[k].abs_diff(base[k]) > 8);
    let (mut over, mut sum, mut region, mut shifted) = (0u64, 0f64, 0u64, 0u64);
    for y in 0..h {
        for x in 0..w {
            let (p, q) = (px(&a, x, y), px(&b, x, y));
            let m = (0..3).map(|k| p[k].abs_diff(q[k])).max().unwrap();
            if drawn(p) || drawn(q) {
                region += 1;
                // tolerant: a pixel matches if the other side has its colour within 1 px (text
                // anti-aliased half a pixel apart is the same text)
                let near = |img: &RgbaImage, c: Rgba<u8>| {
                    (-1i64..=1).any(|dy| {
                        (-1i64..=1).any(|dx| {
                            let (nx, ny) = (x as i64 + dx, y as i64 + dy);
                            nx >= 0 && ny >= 0 && { let o = px(img, nx as u32, ny as u32); (0..3).all(|k| o[k].abs_diff(c[k]) <= THRESHOLD) }
                        })
                    })
                };
                if !near(&b, p) || !near(&a, q) {
                    shifted += 1;
                }
                sum += (0..3).map(|k| p[k].abs_diff(q[k]) as f64).sum::<f64>() / 3.0;
                if m > THRESHOLD {
                    over += 1;
                }
            }
            // the difference in red over a dim copy of the native one
            let g = ((p[0] as u32 + p[1] as u32 + p[2] as u32) / 9) as u8;
            d.put_pixel(x, y, if m > THRESHOLD { Rgba([255, 60, 60, 255]) } else { Rgba([g, g, g, 255]) });
        }
    }
    let gap = 12;
    let mut sheet = RgbaImage::from_pixel(w * 3 + gap * 2, h, Rgba([40, 40, 48, 255]));
    image::imageops::overlay(&mut sheet, &a, 0, 0);
    image::imageops::overlay(&mut sheet, &b, (w + gap) as i64, 0);
    image::imageops::overlay(&mut sheet, &d, (2 * (w + gap)) as i64, 0);
    sheet.save(out).expect("save sheet");
    let region = region.max(1);
    println!(
        "{{\"different_pct\":{:.2},\"different_1px_pct\":{:.2},\"mean_diff\":{:.2},\"drawn_px\":{region},\"w\":{w},\"h\":{h}}}",
        100.0 * over as f64 / region as f64,
        100.0 * shifted as f64 / region as f64,
        sum / region as f64
    );
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    match args.get(1).map(String::as_str) {
        Some("size") => {
            let (w, h) = bakin_ui::bakin::gallery::piece_size(args.get(2).expect("piece"));
            println!("{w} {h}")
        }
        Some("pieces") => println!("{} {}", bakin_ui::bakin::gallery::PIECES.join(" "), bakin_ui::bakin::gallery_more::MORE.join(" ")),
        Some("qr") => println!("{}", bakin_ui::bakin::qr::svg(args.get(2).expect("url")).expect("qr")),
        Some("diff") => diff(Path::new(&args[2]), Path::new(&args[3]), Path::new(&args[4])),
        Some("zoom") => {
            let n: Vec<u32> = args[4..9].iter().map(|v| v.parse().expect("number")).collect();
            zoom(Path::new(&args[2]), Path::new(&args[3]), (n[0], n[1], n[2], n[3]), n[4], Path::new(&args[9]));
        }
        Some("region") => {
            let n: Vec<u32> = args[4..8].iter().map(|v| v.parse().expect("number")).collect();
            region(Path::new(&args[2]), Path::new(&args[3]), (n[0], n[1], n[2], n[3]));
        }
        _ => eprintln!("usage: bakin-compare qr <url> | pieces | size <piece> | diff <native> <web> <out> | zoom | region"),
    }
}
