//! Size and dominant colour of the library's images (PLAN-1.0 I3; `bakin/imageinfo.py`), for
//! the «Fondos» filters: orientation, minimum resolution and colour.
//!
//! * The size comes from the file's header ([`dims`]), read while scanning.
//! * The colour needs pixels: [`measure_color`] works it out from the cached thumbnail when
//!   there is one (much quicker than the full file), else from the file decoded small, in
//!   the index's background pass. Like Python: a 24×24 copy (bicubic), each pixel to the
//!   nearest of Wallhaven's 29 colours, the colour most pixels got wins (the first one seen
//!   on a tie).
//! * `imageinfo.json` stays the engine's file (Wallhaven's API colours land there through
//!   `imageinfo.remember`): the index reads it ([`load_engine_cache`]) and never writes it.
//!   What Rust measures lives in the index's own cache.

use std::collections::HashMap;
use std::path::Path;

use fast_image_resize as fr;
use image::RgbImage;
use serde_json::Value;

/// Wallhaven's palette (`imageinfo.PALETTE`): what its colour filter accepts and what the
/// library's chips offer.
pub const PALETTE: [&str; 29] = [
    "660000", "990000", "cc0000", "cc3333", "ea4c88", "993399", "663399", "333399", "0066cc", "0099cc", "66cccc", "77cc33", "669900",
    "336600", "666600", "999900", "cccc33", "ffff00", "ffcc33", "ff9900", "ff6600", "cc6633", "996633", "663300", "000000", "999999",
    "cccccc", "ffffff", "424153",
];
/// The colour is counted over a 24×24 copy.
pub const SAMPLE: u32 = 24;

fn rgb_of(hex: &str) -> [i32; 3] {
    let p = |i: usize| i32::from_str_radix(&hex[i..i + 2], 16).unwrap_or(0);
    [p(0), p(2), p(4)]
}

/// `imageinfo.nearest`: the palette colour closest to `rgb` (the first one on a tie).
pub fn nearest(rgb: [u8; 3]) -> &'static str {
    let [r, g, b] = rgb.map(i32::from);
    let mut best = (i32::MAX, PALETTE[0]);
    for hex in PALETTE {
        let [pr, pg, pb] = rgb_of(hex);
        let d = (r - pr).pow(2) + (g - pg).pow(2) + (b - pb).pow(2);
        if d < best.0 {
            best = (d, hex);
        }
    }
    best.1
}

/// `imageinfo.orientation`: landscape / portrait / square (within 5 %).
pub fn orientation(w: u32, h: u32) -> &'static str {
    let (w, h) = (w as f64, h as f64);
    if (w - h).abs() <= w.max(h) * 0.05 {
        "square"
    } else if h > w {
        "portrait"
    } else {
        "landscape"
    }
}

/// (width, height) from the file's header, without decoding it (`Image.open(path).size`).
pub fn dims(path: &Path) -> Option<(u32, u32)> {
    let (w, h) = image::ImageReader::open(path).ok()?.with_guessed_format().ok()?.into_dimensions().ok()?;
    (w > 0 && h > 0).then_some((w, h))
}

/// `imageinfo.dominant`: the palette colour most of the picture is closest to.
pub fn dominant(img: &RgbImage) -> Option<&'static str> {
    let (w, h) = img.dimensions();
    if w == 0 || h == 0 {
        return None;
    }
    let small = if (w, h) == (SAMPLE, SAMPLE) {
        img.clone()
    } else {
        let src = fr::images::Image::from_vec_u8(w, h, img.as_raw().clone(), fr::PixelType::U8x3).ok()?;
        let mut dst = fr::images::Image::new(SAMPLE, SAMPLE, fr::PixelType::U8x3);
        let opts = fr::ResizeOptions::new().resize_alg(fr::ResizeAlg::Convolution(fr::FilterType::CatmullRom));
        fr::Resizer::new().resize(&src, &mut dst, &opts).ok()?;
        RgbImage::from_raw(SAMPLE, SAMPLE, dst.into_vec())?
    };
    // a dict keeps the order colours were first seen: max() takes the first on a tie
    let mut counts: Vec<(&'static str, u32)> = Vec::new();
    for p in small.pixels() {
        let c = nearest(p.0);
        match counts.iter_mut().find(|(k, _)| *k == c) {
            Some((_, n)) => *n += 1,
            None => counts.push((c, 1)),
        }
    }
    let mut best: Option<(&'static str, u32)> = None;
    for (c, n) in counts {
        if best.is_none_or(|(_, b)| n > b) {
            best = Some((c, n));
        }
    }
    best.map(|(c, _)| c)
}

/// `imageinfo.measure_color`: an image's dominant colour, from its thumbnail when there is one.
/// `""` when it can't be read (not tried again until the file changes, as in Python).
pub fn measure_color(path: &Path, thumb: Option<&Path>) -> String {
    let src = thumb.filter(|t| t.is_file()).unwrap_or(path);
    let Ok(bytes) = std::fs::read(src) else { return String::new() };
    // PIL's draft("RGB", (96, 96)): a JPEG is scaled while decoding
    match crate::thumbs::decode(&bytes, (SAMPLE * 4, SAMPLE * 4)) {
        Ok(img) => dominant(&img).unwrap_or("").to_string(),
        Err(_) => String::new(),
    }
}

/// What the engine's `imageinfo.json` knows, by `"path|size|mtime"`: (w, h) and the colour.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Known {
    pub dims: Option<(u32, u32)>,
    pub color: Option<String>,
}

/// `BakinData/imageinfo.json` (`{"schema": 1, "items": {key: {"w", "h", "c"}}}`), read only.
pub fn load_engine_cache(data_dir: &Path) -> HashMap<String, Known> {
    let Ok(bytes) = std::fs::read(data_dir.join("imageinfo.json")) else { return HashMap::new() };
    let Ok(raw) = serde_json::from_slice::<Value>(&bytes) else { return HashMap::new() };
    let Some(items) = raw.get("items").and_then(Value::as_object) else { return HashMap::new() };
    items
        .iter()
        .map(|(k, v)| {
            let n = |key: &str| v.get(key).and_then(Value::as_u64).filter(|&x| x > 0).map(|x| x as u32);
            let dims = match (n("w"), n("h")) {
                (Some(w), Some(h)) => Some((w, h)),
                _ => None,
            };
            (k.clone(), Known { dims, color: v.get("c").and_then(Value::as_str).map(str::to_string) })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nearest_and_orientation_like_python() {
        assert_eq!(nearest([0, 102, 204]), "0066cc");
        assert_eq!(nearest([255, 255, 255]), "ffffff");
        // python: imageinfo.nearest((120, 30, 200)) == "663399"
        assert_eq!(nearest([120, 30, 200]), "663399");
        assert_eq!(orientation(1000, 1030), "square");
        assert_eq!(orientation(1080, 1350), "portrait");
        assert_eq!(orientation(2560, 1440), "landscape");
    }

    #[test]
    fn dominant_counts_pixels_and_first_seen_wins_a_tie() {
        let solid = RgbImage::from_pixel(300, 200, image::Rgb([0, 102, 204]));
        assert_eq!(dominant(&solid), Some("0066cc"));
        // two halves, the same count each: the colour of the first pixel wins
        let mut half = RgbImage::from_pixel(SAMPLE, SAMPLE, image::Rgb([255, 255, 255]));
        for y in SAMPLE / 2..SAMPLE {
            for x in 0..SAMPLE {
                half.put_pixel(x, y, image::Rgb([0, 0, 0]));
            }
        }
        assert_eq!(dominant(&half), Some("ffffff"));
        // three quarters black: black
        let mut most = RgbImage::from_pixel(96, 96, image::Rgb([0, 0, 0]));
        for y in 0..24 {
            for x in 0..96 {
                most.put_pixel(x, y, image::Rgb([255, 255, 255]));
            }
        }
        assert_eq!(dominant(&most), Some("000000"));
    }

    #[test]
    fn sizes_from_the_header_and_unreadable_files() {
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("a.png");
        RgbImage::from_pixel(64, 36, image::Rgb([1, 2, 3])).save(&p).unwrap();
        assert_eq!(dims(&p), Some((64, 36)));
        let bad = t.path().join("b.jpg");
        std::fs::write(&bad, b"not a picture").unwrap();
        assert_eq!(dims(&bad), None);
        assert_eq!(measure_color(&bad, None), "");
        assert_eq!(measure_color(&p, Some(&t.path().join("missing.jpg"))), "000000");
    }

    #[test]
    fn the_engines_file_is_read() {
        let t = tempfile::tempdir().unwrap();
        std::fs::write(t.path().join("imageinfo.json"), r#"{"schema": 1, "items": {"C:\\a.jpg|10|5": {"w": 3840, "h": 2160, "c": "663399"}, "x|1|1": {"c": ""}}}"#).unwrap();
        let k = load_engine_cache(t.path());
        assert_eq!(k["C:\\a.jpg|10|5"], Known { dims: Some((3840, 2160)), color: Some("663399".into()) });
        assert_eq!(k["x|1|1"], Known { dims: None, color: Some(String::new()) });
    }
}
