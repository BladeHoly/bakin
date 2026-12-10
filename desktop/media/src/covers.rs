//! A song's cover for the Windows media controls and the small window,
//! without waking the engine: the engine already caches covers as JPEG in
//! `BakinData/thumbs/<key[:2]>/<key>.jpg`, with key = sha1("path|size|mtime|px")
//! (bakin/library.py `thumb`). Only if none is cached does the shell ask the
//! engine (the 0.x Tauri shell did) or read the song's tags (the native app).

use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

/// The sizes the engine caches covers at, biggest first (320: the player,
/// 420: photos, 96: list rows).
pub const SIZES: [u32; 3] = [320, 420, 96];

/// Where the engine keeps the cover of this file at `px`, as library.thumb names it.
pub fn cache_path(data_dir: &Path, path: &str, size: u64, mtime: u64, px: u32) -> PathBuf {
    let key = sha1_smol::Sha1::from(format!("{path}|{size}|{mtime}|{px}")).digest().to_string();
    data_dir.join("thumbs").join(&key[..2]).join(format!("{key}.jpg"))
}

/// The cached cover of a song file, if the engine made one.
pub fn cached(path: &str) -> Option<Vec<u8>> {
    cached_in(&crate::player::data_dir(), path)
}

/// [`cached`] in another data folder.
pub fn cached_in(dir: &Path, path: &str) -> Option<Vec<u8>> {
    let meta = std::fs::metadata(path).ok()?;
    // Python's int(st_mtime) truncates the seconds, like as_secs
    let mtime = meta.modified().ok()?.duration_since(UNIX_EPOCH).ok()?.as_secs();
    SIZES.iter().find_map(|&px| std::fs::read(cache_path(dir, path, meta.len(), mtime, px)).ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cache_name_matches_the_engines() {
        // python: hashlib.sha1(r"C:\Music\a.opus|1234|1700000000|320".encode()).hexdigest()
        let p = cache_path(std::path::Path::new("D"), r"C:\Music\a.opus", 1234, 1_700_000_000, 320);
        let want = std::path::Path::new("D").join("thumbs").join("71").join("7120e7dbe7719536f1b5af4374236ba173b1a9e4.jpg");
        assert_eq!(p, want);
    }
}
