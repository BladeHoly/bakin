//! Songs' covers for the image cache (shared by the mini and the main window): a key per song
//! (never a path in a URI) and the thumbnail made from the library's cache or the file's tags, at
//! the size drawn. Keys the map doesn't know (the sample library's `sample-N`) are generated
//! pictures.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use bakin_ui::images::{GeneratedThumbs, ThumbSource};

// ------------------------------------------------------------------ covers

/// The image cache's keys for songs' covers (a key can't be a path: it goes in a URI).
#[derive(Default)]
pub struct CoverKeys(Mutex<HashMap<String, String>>);

impl CoverKeys {
    pub fn key_for(&self, id: &str, path: &str) -> String {
        let key = format!("song-{}", &sha1(&format!("{id}|{path}"))[..16]);
        if let Ok(mut m) = self.0.lock() {
            m.entry(key.clone()).or_insert_with(|| path.to_string());
        }
        key
    }
    pub fn path_of(&self, key: &str) -> Option<String> {
        self.0.lock().ok()?.get(key).cloned()
    }
}

pub fn sha1(s: &str) -> String {
    let mut h = sha1_smol::Sha1::new();
    h.update(s.as_bytes());
    h.digest().to_string()
}

/// A song's cover at the exact size drawn: from the library's cache (a bigger cached cover,
/// shrunk) or its tags; never the engine, never written anywhere. Generated pictures instead
/// with `BAKIN_SAMPLE_COVERS=1` in a test copy.
pub struct CoverThumbs {
    pub data_dir: PathBuf,
    pub keys: Arc<CoverKeys>,
    pub samples: bool,
}

impl ThumbSource for CoverThumbs {
    fn thumbnail(&self, key: &str, w: u32, h: u32) -> Result<image::RgbaImage, String> {
        let Some(path) = self.keys.path_of(key) else {
            // the sample library's pictures (`sample-N`): generated, no file
            return if key.starts_with("sample-") { GeneratedThumbs.thumbnail(key, w, h) } else { Err("no such song".into()) };
        };
        if self.samples {
            // seeded by the file's name: the same picture wherever the test copy lives
            let name = Path::new(&path).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            return GeneratedThumbs.thumbnail(&name, w, h);
        }
        let item = bakin_core::thumbs::Item::of(Path::new(&path)).ok_or("can't read the song")?;
        let rgb = bakin_core::thumbs::render(&self.data_dir, &item, bakin_core::thumbs::Size::Fill(w, h), &|| false).map_err(|e| e.to_string())?;
        Ok(fill(rgb, w, h))
    }
}

/// The picture filling `w`×`h` as BGRA: one smaller than that (a Wallhaven thumbnail is 300×200;
/// at 150 % a tile wants ~420 px) is enlarged to cover it and its middle kept, as the web's
/// `object-fit: cover`. It used to sit small in the middle with an empty frame around it
/// (B13 final, QA C851).
pub fn fill(rgb: image::RgbImage, w: u32, h: u32) -> image::RgbaImage {
    let (iw, ih) = rgb.dimensions();
    let rgb = if (iw < w || ih < h) && iw > 0 && ih > 0 {
        let k = (w as f32 / iw as f32).max(h as f32 / ih as f32);
        let (sw, sh) = (((iw as f32 * k).ceil() as u32).max(w), ((ih as f32 * k).ceil() as u32).max(h));
        image::imageops::resize(&rgb, sw, sh, image::imageops::FilterType::Triangle)
    } else {
        rgb
    };
    let (iw, ih) = rgb.dimensions();
    let (cx, cy) = (iw.saturating_sub(w) / 2, ih.saturating_sub(h) / 2);
    let mut out = image::RgbaImage::new(w, h);
    for (x, y, p) in out.enumerate_pixels_mut() {
        if let Some(s) = rgb.get_pixel_checked(x + cx, y + cy) {
            *p = image::Rgba([s[2], s[1], s[0], 255]); // BGRA
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_small_picture_fills_the_tile() {
        // C851: 300×200 into 420×280 (a Wallhaven thumbnail at 150 %): no empty frame
        let small = image::RgbImage::from_pixel(300, 200, image::Rgb([10, 200, 30]));
        let out = fill(small, 420, 280);
        assert_eq!(out.dimensions(), (420, 280));
        for (x, y) in [(0, 0), (419, 0), (0, 279), (419, 279), (210, 140)] {
            assert_eq!(out.get_pixel(x, y).0, [30, 200, 10, 255], "({x}, {y})");
        }
        // a bigger one is only cut to its middle: the red bands at its sides go
        let big = image::RgbImage::from_fn(400, 300, |x, _| if x < 50 || x >= 350 { image::Rgb([255, 0, 0]) } else { image::Rgb([0, 0, 255]) });
        let out = fill(big, 300, 300);
        for x in [0, 150, 299] {
            assert_eq!(out.get_pixel(x, 10).0, [255, 0, 0, 255], "blue (BGRA) at {x}");
        }
    }
}

