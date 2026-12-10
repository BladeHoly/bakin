//! Audio tags for the library with `lofty` (PLAN-1.0 A3): the same fields as
//! `bakin/audiotags.py` `read()` (mutagen), with the same rules:
//!
//! * title / artist / album: the first non-empty value of the tag family
//!   mutagen reads for that format (ID3v2 for MP3, with ID3v1 filling what
//!   it lacks; only ID3 in WAV/AIFF; Vorbis comments in FLAC/Opus/Ogg; the
//!   ilst atoms in MP4); the album artist when there is no artist;
//! * duration in seconds rounded to 0.1, bitrate in kbps (None when unknown);
//! * codec as audiotags names it (`mp3`, `opus`, `vorbis`, `flac`, `pcm`,
//!   `aac`, `alac`…), `lossless` for flac/alac/pcm;
//! * the YouTube id from `[id]` in the file name, else from any tag value.
//!
//! A file lofty can't read (WMA, a broken MP3) is listed with the defaults
//! (no title, codec = extension): never an error, never the engine (R42).
//! Known differences with mutagen are in docs/QA.md › R42.

use std::path::Path;

mod bitrate;

use lofty::config::ParseOptions;
use lofty::file::{AudioFile, FileType, TaggedFile, TaggedFileExt};
use lofty::prelude::ItemKey;
use lofty::probe::Probe;
use lofty::tag::{Tag, TagType};
use serde_json::{json, Value};

pub const LOSSLESS: [&str; 5] = ["flac", "alac", "pcm", "wav", "aiff"];

/// What `audiotags.read` returns.
#[derive(Clone, Debug, PartialEq)]
pub struct AudioInfo {
    pub title: String,
    pub artist: String,
    pub album: String,
    /// The album-artist tag (TPE2, ALBUMARTIST, aART), «Various Artists» on a compilation (C921).
    pub album_artist: String,
    pub duration: Option<f64>,
    pub bitrate: Option<i64>,
    pub codec: String,
    pub lossless: bool,
    pub yt_id: Option<String>,
}

impl AudioInfo {
    /// The same JSON object as Python's dict (same keys, same order).
    pub fn to_json(&self) -> Value {
        json!({
            "title": self.title, "artist": self.artist, "album": self.album, "album_artist": self.album_artist,
            "duration": self.duration, "bitrate": self.bitrate, "codec": self.codec,
            "lossless": self.lossless, "yt_id": self.yt_id,
        })
    }

    /// `audiotags.is_low_quality`.
    pub fn is_low_quality(&self) -> bool {
        if self.lossless {
            return false;
        }
        let br = self.bitrate.unwrap_or(0);
        if self.codec == "opus" {
            return 0 < br && br < 96;
        }
        self.codec == "mp3" || (0 < br && br < 160)
    }
}

/// An artist line without its repeats (QA C1027): YouTube Music credits a name more than once
/// and yt-dlp writes the list as it comes («ATLUS Sound Team, ATLUS GAME MUSIC, ATLUS Sound
/// Team, ATLUS Sound Team»). The names (split at «,» and «;») kept once, any case, in the order
/// first seen, joined with «, »; a line without repeats comes back as it was.
pub fn dedupe_artists(s: &str) -> String {
    let names: Vec<&str> = s.split([',', ';']).map(str::trim).filter(|n| !n.is_empty()).collect();
    let mut seen: Vec<String> = Vec::with_capacity(names.len());
    let mut kept: Vec<&str> = Vec::with_capacity(names.len());
    for n in &names {
        let k = n.to_lowercase();
        if !seen.contains(&k) {
            seen.push(k);
            kept.push(n);
        }
    }
    if kept.len() == names.len() {
        return s.to_string();
    }
    kept.join(", ")
}

/// `[xxxxxxxxxxx]` in the file name (yt-dlp's default template).
pub fn id_in_name(stem: &str) -> Option<String> {
    let b = stem.as_bytes();
    (0..b.len()).find_map(|i| {
        (b[i] == b'[' && i + 12 < b.len() && b[i + 12] == b']' && b[i + 1..i + 12].iter().all(|&c| id_char(c)))
            .then(|| stem[i + 1..i + 12].to_string())
    })
}

/// `(?:v=|youtu\.be/|/shorts/|embed/)([A-Za-z0-9_-]{11})`, leftmost match.
pub fn youtube_id(text: &str) -> Option<String> {
    let b = text.as_bytes();
    for i in 0..b.len() {
        for prefix in ["v=", "youtu.be/", "/shorts/", "embed/"] {
            let p = prefix.as_bytes();
            let s = i + p.len();
            if b[i..].starts_with(p) && s + 11 <= b.len() && b[s..s + 11].iter().all(|&c| id_char(c)) {
                return Some(text[s..s + 11].to_string());
            }
        }
    }
    None
}

fn id_char(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_' || c == b'-'
}

/// Python's `round(x, ndigits)`: correctly rounded, ties to even.
fn py_round(x: f64, digits: usize) -> f64 {
    format!("{x:.digits$}").parse().unwrap_or(x)
}

fn py_strip(s: &str) -> &str {
    s.trim_matches(|c: char| c.is_whitespace() || ('\u{1c}'..='\u{1f}').contains(&c))
}

fn first_text(tags: &[&Tag], keys: &[ItemKey]) -> String {
    for key in keys {
        for tag in tags {
            if let Some(v) = tag.get_string(*key) {
                let s = py_strip(v);
                if !s.is_empty() {
                    return s.to_string();
                }
            }
        }
    }
    String::new()
}

/// The tags mutagen reads for this format, in the order it looks at them.
fn tags_like_mutagen(f: &TaggedFile) -> Vec<&Tag> {
    let only = |types: &[TagType]| types.iter().filter_map(|t| f.tag(*t)).collect::<Vec<_>>();
    match f.file_type() {
        FileType::Mpeg => only(&[TagType::Id3v2, TagType::Id3v1]),
        // WAV: ID3 first (what mutagen reads), then RIFF INFO (INAM, IART, IPRD), which mutagen
        // skips but most tools write: the file's own title instead of its name (B13)
        FileType::Wav => only(&[TagType::Id3v2, TagType::RiffInfo]),
        FileType::Aiff => only(&[TagType::Id3v2]),
        FileType::Flac | FileType::Opus | FileType::Vorbis | FileType::Speex => only(&[TagType::VorbisComments]),
        FileType::Mp4 => only(&[TagType::Mp4Ilst]),
        _ => f.primary_tag().into_iter().collect(),
    }
}

fn codec_of(f: &TaggedFile, path: &Path, ext: &str) -> String {
    match f.file_type() {
        FileType::Mpeg => "mp3".into(),
        FileType::Opus => "opus".into(),
        FileType::Vorbis => "vorbis".into(),
        FileType::Flac => "flac".into(),
        FileType::Wav | FileType::Aiff => "pcm".into(),
        FileType::Mp4 => {
            if is_alac(path) { "alac".into() } else { "aac".into() }
        }
        FileType::Aac => "aac".into(),
        FileType::Ape => "monkeysaudio".into(),
        FileType::Mpc => "musepack".into(),
        FileType::Speex => "oggspeex".into(),
        FileType::WavPack => "wavpack".into(),
        _ => ext.to_string(),
    }
}

/// An MP4 whose audio is ALAC (mutagen: the first sample entry's codec).
fn is_alac(path: &Path) -> bool {
    let Ok(mut file) = std::fs::File::open(path) else { return false };
    lofty::mp4::Mp4File::read_from(&mut file, ParseOptions::new())
        .is_ok_and(|m| matches!(m.properties().codec(), Some(lofty::mp4::Mp4Codec::ALAC)))
}

/// `audiotags.read(path)`.
pub fn read(path: &Path) -> AudioInfo {
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let ext = crate::ids::suffix(&name).to_lowercase();
    let stem = path.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let mut out = AudioInfo {
        title: String::new(),
        artist: String::new(),
        album: String::new(),
        album_artist: String::new(),
        duration: None,
        bitrate: None,
        codec: ext.clone(),
        lossless: false,
        yt_id: id_in_name(&stem),
    };
    let Some(f) = open(path) else { return out };
    let props = f.properties();
    let secs = props.duration().as_secs_f64();
    if secs > 0.0 {
        out.duration = Some(py_round(secs, 1));
    }
    // bits per second as mutagen has them, then int(round(br / 1000)) like audiotags
    let bps = match f.file_type() {
        FileType::Mpeg => bitrate::mp3(path),
        FileType::Flac => bitrate::flac(path),
        FileType::Mp4 => bitrate::mp4(path),
        _ => None,
    }
    .or_else(|| props.audio_bitrate().map(|kbps| f64::from(kbps) * 1000.0));
    if let Some(bps) = bps.filter(|&b| b > 0.0) {
        out.bitrate = Some(py_round(bps / 1000.0, 0) as i64);
    }
    out.codec = codec_of(&f, path, &ext);
    out.lossless = LOSSLESS.contains(&out.codec.as_str());
    if out.lossless && out.bitrate.is_none() {
        if let (Some(d), Ok(m)) = (out.duration, std::fs::metadata(path)) {
            out.bitrate = Some((m.len() as f64 * 8.0 / d / 1000.0) as i64);
        }
    }
    let tags = tags_like_mutagen(&f);
    out.title = first_text(&tags, &[ItemKey::TrackTitle]);
    out.artist = first_text(&tags, &[ItemKey::TrackArtist, ItemKey::AlbumArtist]);
    out.album = first_text(&tags, &[ItemKey::AlbumTitle]);
    out.album_artist = first_text(&tags, &[ItemKey::AlbumArtist]);
    if out.yt_id.is_none() {
        out.yt_id = tags
            .iter()
            .flat_map(|t| t.items())
            .filter_map(|i| i.value().text().or_else(|| i.value().locator()))
            .find_map(youtube_id);
    }
    out
}

/// The file, read only; None if lofty can't make sense of it (or it panics on it).
fn open(path: &Path) -> Option<TaggedFile> {
    let path = path.to_path_buf();
    std::panic::catch_unwind(move || {
        Probe::open(&path).ok()?.options(ParseOptions::new()).guess_file_type().ok()?.read().ok()
    })
    .ok()
    .flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repeated_artists_show_once() {
        // QA C1027: the user's player bar
        assert_eq!(dedupe_artists("ATLUS Sound Team, ATLUS GAME MUSIC, ATLUS Sound Team, ATLUS Sound Team"), "ATLUS Sound Team, ATLUS GAME MUSIC");
        assert_eq!(dedupe_artists("Daft Punk; daft punk"), "Daft Punk");
        assert_eq!(dedupe_artists("A, B,  a , C, b"), "A, B, C");
        // nothing repeated: untouched, separators and all
        assert_eq!(dedupe_artists("Simon & Garfunkel"), "Simon & Garfunkel");
        assert_eq!(dedupe_artists("A;B"), "A;B");
        assert_eq!(dedupe_artists("Mr. A, Mr. AB"), "Mr. A, Mr. AB");
        assert_eq!(dedupe_artists(""), "");
    }

    #[test]
    fn youtube_ids() {
        assert_eq!(id_in_name("Zeta - Viejo [aaaaaaaaaaa]").as_deref(), Some("aaaaaaaaaaa"));
        assert_eq!(id_in_name("[short] x [bbbbbbbbbbb]").as_deref(), Some("bbbbbbbbbbb"));
        assert_eq!(id_in_name("sin id"), None);
        assert_eq!(youtube_id("https://www.youtube.com/watch?v=bbbbbbbbbbb&t=1").as_deref(), Some("bbbbbbbbbbb"));
        assert_eq!(youtube_id("https://youtu.be/ccccccccccc").as_deref(), Some("ccccccccccc"));
        assert_eq!(youtube_id("v=short"), None);
    }

    /// A WAV with only a RIFF LIST/INFO chunk (what `tools/genmusic` writes): its title, artist
    /// and album, not the file's name (B13, QA C635).
    #[test]
    fn a_wav_reads_its_riff_info() {
        let mut info = b"INFO".to_vec();
        for (k, v) in [(b"INAM", "Alba sin nombre"), (b"IART", "Banda Sintética"), (b"IPRD", "En vivo")] {
            let mut v = v.as_bytes().to_vec();
            v.push(0);
            if v.len() % 2 == 1 {
                v.push(0);
            }
            info.extend_from_slice(k);
            info.extend_from_slice(&(v.len() as u32).to_le_bytes());
            info.extend_from_slice(&v);
        }
        let data = vec![0u8; 1600];
        let mut b = b"RIFF".to_vec();
        b.extend_from_slice(&((4 + 24 + 8 + info.len() + 8 + data.len()) as u32).to_le_bytes());
        b.extend_from_slice(b"WAVEfmt ");
        b.extend_from_slice(&16u32.to_le_bytes());
        for v in [1u16, 1] {
            b.extend_from_slice(&v.to_le_bytes());
        }
        b.extend_from_slice(&8000u32.to_le_bytes());
        b.extend_from_slice(&16000u32.to_le_bytes());
        for v in [2u16, 16] {
            b.extend_from_slice(&v.to_le_bytes());
        }
        b.extend_from_slice(b"LIST");
        b.extend_from_slice(&(info.len() as u32).to_le_bytes());
        b.extend_from_slice(&info);
        b.extend_from_slice(b"data");
        b.extend_from_slice(&(data.len() as u32).to_le_bytes());
        b.extend_from_slice(&data);
        let dir = std::env::temp_dir().join(format!("bakin-riff-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("Banda Sintética - Alba sin nombre.wav");
        std::fs::write(&path, &b).unwrap();
        let a = read(&path);
        std::fs::remove_dir_all(&dir).ok();
        assert_eq!((a.title.as_str(), a.artist.as_str(), a.album.as_str()), ("Alba sin nombre", "Banda Sintética", "En vivo"));
    }

    #[test]
    fn rounding_like_python() {
        assert_eq!(py_round(0.25, 1), 0.2);
        assert_eq!(py_round(1.04999, 1), 1.0);
        assert_eq!(py_round(203.5, 0), 204.0);
        assert_eq!(py_round(202.5, 0), 202.0);
    }
}
