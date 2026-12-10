//! bakin-core: what both of Bakin's binaries share, with no UI in it
//! (PLAN-1.0 §3). Every module keeps the formats and answers of the Python
//! engine it replaces; cross-tests (tests/test_core_parity.py and the
//! fixtures in tests/fixtures/core) keep the two identical.

use std::path::Path;

#[cfg(feature = "downloads")]
pub mod convert;
#[cfg(feature = "downloads")]
pub mod downloads;
#[cfg(feature = "downloads")]
pub mod job;
#[cfg(feature = "downloads")]
pub mod net;
#[cfg(feature = "downloads")]
pub mod notify;
#[cfg(feature = "downloads")]
pub mod relocate;
#[cfg(feature = "downloads")]
pub mod mediadl;
/// MusicBrainz and the Cover Art Archive (β part 7), only with the setting on
#[cfg(feature = "downloads")]
pub mod musicbrainz;
#[cfg(feature = "downloads")]
pub mod redact;
#[cfg(feature = "downloads")]
pub mod tools;
#[cfg(feature = "downloads")]
pub mod vault;
#[cfg(feature = "downloads")]
pub mod wallhaven;
#[cfg(feature = "downloads")]
pub mod wallpaper;
#[cfg(feature = "system")]
pub mod autolaunch;
#[cfg(feature = "backup")]
pub mod backup;
#[cfg(feature = "lan")]
pub mod lan;
#[cfg(feature = "system")]
pub mod hotkeys;
pub mod i18n;
pub mod ids;
#[cfg(feature = "index")]
pub mod imageinfo;
#[cfg(feature = "index")]
pub mod index;
#[cfg(feature = "measure")]
pub mod measure;
pub mod meta;
pub mod migrate;
#[cfg(feature = "music")]
pub mod music;
pub mod paths;
/// Development Performance Telemetry: local-only timings in logs/perf.jsonl, off by default
pub mod perf;
pub mod pyjson;
#[cfg(feature = "queue")]
pub mod queue;
#[cfg(feature = "queue")]
pub mod scheduler;
pub mod settings;
#[cfg(feature = "tags")]
pub mod tags;
#[cfg(feature = "thumbs")]
pub mod thumbs;
#[cfg(feature = "index")]
pub mod trash;
/// «Mostrar en la carpeta»: Explorer on the file's folder, the file selected (QA C1014)
#[cfg(feature = "index")]
pub mod reveal;
/// the wallpaper rotation without Tauri (β part 2): per monitor, with the window closed
#[cfg(feature = "downloads")]
pub mod rotation;
pub mod ui_state;
#[cfg(feature = "system")]
pub mod update;

/// Write JSON atomically (a temporary file in the same folder, then a rename
/// over the old one), formatted like Python's `json.dump(ensure_ascii=False)`
/// into a file opened in text mode: on Windows its newlines are CRLF.
pub fn write_json_atomic(path: &Path, value: &serde_json::Value, indent: Option<usize>) -> std::io::Result<()> {
    let text = pyjson::to_string(value, indent);
    let text = if cfg!(windows) { text.replace('\n', "\r\n") } else { text };
    write_text_atomic(path, &text)
}

/// Write bytes atomically (a temporary file in the same folder, then a rename), the folder made
/// if needed, with no newline translation.
pub fn write_bytes_atomic(path: &Path, data: &[u8]) -> std::io::Result<()> {
    let dir = path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    std::fs::create_dir_all(dir)?;
    let prefix = path.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let mut tmp = tempfile::Builder::new().prefix(&prefix).suffix(".tmp").tempfile_in(dir)?;
    std::io::Write::write_all(&mut tmp, data)?;
    tmp.persist(path).map_err(|e| e.error)?;
    Ok(())
}

/// Write a text file atomically: a temporary file in the same folder, then a rename over the old one.
pub fn write_text_atomic(path: &Path, text: &str) -> std::io::Result<()> {
    let dir = path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    std::fs::create_dir_all(dir)?;
    let prefix = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let mut tmp = tempfile::Builder::new().prefix(&prefix).suffix(".tmp").tempfile_in(dir)?;
    std::io::Write::write_all(&mut tmp, text.as_bytes())?;
    tmp.persist(path).map_err(|e| e.error)?;
    Ok(())
}
