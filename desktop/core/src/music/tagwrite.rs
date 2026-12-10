//! Writing title / artist / album / year and the cover with `lofty` (`audiotags.snapshot`,
//! `write`, `cover`, `write_cover`; PLAN-1.0 U1c).
//!
//! The same tag families mutagen writes for each format, nothing else touched:
//! * MP3: ID3v2 (`TIT2`, `TPE1`, `TALB`, `TDRC`), saved as v2.4; an ID3v1 tag already in the
//!   file is brought in line with it (mutagen's `save(v1=1)`), never added. Cover: `APIC`,
//!   front cover, description «Cover».
//! * FLAC, Opus, Ogg Vorbis: Vorbis comments (`TITLE`, `ARTIST`, `ALBUM`, `DATE`); covers as
//!   FLAC picture blocks, or `METADATA_BLOCK_PICTURE` in Ogg.
//! * MP4/M4A: `©nam`, `©ART`, `©alb`, `©day`; cover `covr`.
//!
//! Anything else (WAV, AIFF, WMA, AAC/ADTS…) is «Este formato no admite tags», as in Python.

use std::borrow::Cow;
use std::path::Path;

use lofty::config::{ParseOptions, WriteOptions};
use lofty::file::{AudioFile, FileType};
use lofty::flac::FlacFile;
use lofty::id3::v2::{Frame, FrameId, Id3v2Tag, TextInformationFrame, TimestampFrame};
use lofty::mp4::{Atom, AtomData, AtomIdent, Ilst, Mp4File};
use lofty::mpeg::MpegFile;
use lofty::ogg::tag::VorbisComments;
use lofty::ogg::{OggPictureStorage, OpusFile, VorbisFile};
use lofty::picture::{MimeType, Picture, PictureInformation, PictureType};
use lofty::tag::items::Timestamp;
use lofty::TextEncoding;
use serde_json::{json, Map, Value};

use super::tagfix::{TagError, Tagger, FIELDS};
use super::text::strip;

fn id3_frame(field: &str) -> &'static str {
    match field {
        "title" => "TIT2",
        "artist" => "TPE1",
        "album" => "TALB",
        _ => "TDRC",
    }
}

fn vorbis_key(field: &str) -> &'static str {
    match field {
        "title" => "TITLE",
        "artist" => "ARTIST",
        "album" => "ALBUM",
        _ => "DATE",
    }
}

fn mp4_atom(field: &str) -> AtomIdent<'static> {
    AtomIdent::Fourcc(match field {
        "title" => *b"\xa9nam",
        "artist" => *b"\xa9ART",
        "album" => *b"\xa9alb",
        _ => *b"\xa9day",
    })
}

enum Kind {
    Id3(MpegFile),
    Flac(FlacFile),
    Opus(OpusFile),
    Vorbis(VorbisFile),
    Mp4(Mp4File),
}

fn open(path: &Path) -> Result<Kind, TagError> {
    let unreadable = |e: &(dyn std::error::Error + 'static)| match io_of(e) {
        Some(io) if TagError::from(clone_io(io)) == TagError::InUse => TagError::InUse,
        _ => TagError::Other(format!("No se pudo leer el archivo: {}", describe(e))),
    };
    let probe = lofty::probe::Probe::open(path).map_err(|e| unreadable(&e))?;
    let ty = probe.guess_file_type().map_err(|e| unreadable(&e))?.file_type();
    let mut f = std::fs::File::open(path).map_err(TagError::from)?;
    let opts = ParseOptions::new();
    let kind = match ty {
        Some(FileType::Mpeg) => Kind::Id3(MpegFile::read_from(&mut f, opts).map_err(|e| unreadable(&e))?),
        Some(FileType::Flac) => Kind::Flac(FlacFile::read_from(&mut f, opts).map_err(|e| unreadable(&e))?),
        Some(FileType::Opus) => Kind::Opus(OpusFile::read_from(&mut f, opts).map_err(|e| unreadable(&e))?),
        Some(FileType::Vorbis) => Kind::Vorbis(VorbisFile::read_from(&mut f, opts).map_err(|e| unreadable(&e))?),
        Some(FileType::Mp4) => Kind::Mp4(Mp4File::read_from(&mut f, opts).map_err(|e| unreadable(&e))?),
        _ => return Err(TagError::Other("Este formato no admite tags".into())),
    };
    Ok(kind)
}

fn save(kind: &Kind, path: &Path) -> Result<(), TagError> {
    let opts = WriteOptions::default();
    let r = match kind {
        Kind::Id3(f) => f.save_to_path(path, opts),
        Kind::Flac(f) => f.save_to_path(path, opts),
        Kind::Opus(f) => f.save_to_path(path, opts),
        Kind::Vorbis(f) => f.save_to_path(path, opts),
        Kind::Mp4(f) => f.save_to_path(path, opts),
    };
    r.map_err(|e| match io_of(&e) {
        Some(io) if TagError::from(clone_io(io)) == TagError::InUse => TagError::InUse,
        _ => TagError::Other(describe(&e)),
    })
}

/// The `std::io::Error` behind a lofty error, if any.
fn io_of<'a>(e: &'a (dyn std::error::Error + 'static)) -> Option<&'a std::io::Error> {
    let mut cur: Option<&(dyn std::error::Error + 'static)> = Some(e);
    while let Some(x) = cur {
        if let Some(io) = x.downcast_ref::<std::io::Error>() {
            return Some(io);
        }
        cur = x.source();
    }
    None
}

fn clone_io(io: &std::io::Error) -> std::io::Error {
    match io.raw_os_error() {
        Some(code) => std::io::Error::from_raw_os_error(code),
        None => std::io::Error::from(io.kind()),
    }
}

/// An error and what caused it, in one line.
fn describe(e: &(dyn std::error::Error + 'static)) -> String {
    let mut out = e.to_string();
    let mut cur = e.source();
    while let Some(x) = cur {
        out.push_str(": ");
        out.push_str(&x.to_string());
        cur = x.source();
    }
    out
}

fn id3_text(tag: &Id3v2Tag, field: &str) -> String {
    let id = FrameId::Valid(Cow::Borrowed(id3_frame(field)));
    match tag.get(&id) {
        Some(Frame::Text(t)) => strip(t.value.split('\0').next().unwrap_or("")).to_string(),
        Some(Frame::Timestamp(t)) => strip(&t.timestamp.to_string()).to_string(),
        _ => String::new(),
    }
}

fn vorbis_text(vc: &VorbisComments, field: &str) -> String {
    vc.get(vorbis_key(field)).map(|v| strip(v).to_string()).unwrap_or_default()
}

fn mp4_text(ilst: &Ilst, field: &str) -> String {
    ilst.get(&mp4_atom(field))
        .and_then(|a| {
            a.data().find_map(|d| match d {
                AtomData::UTF8(s) | AtomData::UTF16(s) => Some(strip(s).to_string()),
                _ => None,
            })
        })
        .unwrap_or_default()
}

fn field(kind: &Kind, f: &str) -> String {
    match kind {
        Kind::Id3(m) => m.id3v2().map(|t| id3_text(t, f)).unwrap_or_default(),
        Kind::Flac(m) => m.vorbis_comments().map(|t| vorbis_text(t, f)).unwrap_or_default(),
        Kind::Opus(m) => vorbis_text(m.vorbis_comments(), f),
        Kind::Vorbis(m) => vorbis_text(m.vorbis_comments(), f),
        Kind::Mp4(m) => m.ilst().map(|t| mp4_text(t, f)).unwrap_or_default(),
    }
}

fn set_vorbis(vc: &mut VorbisComments, f: &str, value: &str) {
    let key = vorbis_key(f);
    let _ = vc.remove(key).count();
    if !value.is_empty() {
        vc.insert(key.to_string(), value.to_string());
    }
}

fn picture(image: &[u8]) -> Picture {
    let mime = if image.starts_with(b"\x89PNG\r\n\x1a\n") { MimeType::Png } else { MimeType::Jpeg };
    Picture::unchecked(image.to_vec()).pic_type(PictureType::CoverFront).mime_type(mime).build()
}

fn ogg_picture(store: &mut impl OggPictureStorage, image: Option<&[u8]>) {
    let _ = store.remove_pictures();
    if let Some(img) = image {
        let pic = picture(img);
        let info = PictureInformation::from_picture(&pic).unwrap_or_default();
        let _ = store.insert_picture(pic, Some(info));
    }
}

/// The real thing: lofty on the files.
pub struct LoftyTagger;

impl Tagger for LoftyTagger {
    fn snapshot(&self, path: &Path) -> Result<Map<String, Value>, TagError> {
        let kind = open(path)?;
        Ok(FIELDS.iter().map(|f| (f.to_string(), json!(field(&kind, f)))).collect())
    }

    fn write(&self, path: &Path, fields: &[(&str, String)]) -> Result<(), TagError> {
        let mut kind = open(path)?;
        if fields.is_empty() {
            return Ok(());
        }
        for (f, value) in fields {
            let value = strip(value);
            match &mut kind {
                Kind::Id3(m) => {
                    if m.id3v2().is_none() {
                        m.set_id3v2(Id3v2Tag::new());
                    }
                    let tag = m.id3v2_mut().ok_or_else(|| TagError::Other("ID3".into()))?;
                    let id = FrameId::Valid(Cow::Borrowed(id3_frame(f)));
                    let _ = tag.remove(&id).count();
                    if !value.is_empty() {
                        let frame = if *f == "year" {
                            let ts: Timestamp =
                                value.parse().map_err(|_| TagError::Other(format!("Fecha no válida: {value}")))?;
                            Frame::Timestamp(TimestampFrame::new(id, TextEncoding::UTF8, ts))
                        } else {
                            Frame::Text(TextInformationFrame::new(id, TextEncoding::UTF8, value.to_string()))
                        };
                        tag.insert(frame);
                    }
                }
                Kind::Flac(m) => {
                    if m.vorbis_comments().is_none() {
                        m.set_vorbis_comments(VorbisComments::default());
                    }
                    if let Some(vc) = m.vorbis_comments_mut() {
                        set_vorbis(vc, f, value);
                    }
                }
                Kind::Opus(m) => set_vorbis(m.vorbis_comments_mut(), f, value),
                Kind::Vorbis(m) => set_vorbis(m.vorbis_comments_mut(), f, value),
                Kind::Mp4(m) => {
                    if m.ilst().is_none() {
                        m.set_ilst(Ilst::default());
                    }
                    if let Some(ilst) = m.ilst_mut() {
                        let _ = ilst.remove(&mp4_atom(f)).count();
                        if !value.is_empty() {
                            ilst.replace_atom(Atom::new(mp4_atom(f), AtomData::UTF8(value.to_string())));
                        }
                    }
                }
            }
        }
        // mutagen's save(v1=1): an ID3v1 tag that's there follows the ID3v2 one
        if let Kind::Id3(m) = &mut kind {
            let v2: Vec<String> = FIELDS.iter().map(|f| m.id3v2().map(|t| id3_text(t, f)).unwrap_or_default()).collect();
            if let Some(v1) = m.id3v1_mut() {
                let some = |s: &String| (!s.is_empty()).then(|| s.clone());
                v1.title = some(&v2[0]);
                v1.artist = some(&v2[1]);
                v1.album = some(&v2[2]);
                v1.year = v2[3].get(..4).and_then(|y| y.parse().ok());
            }
        }
        save(&kind, path)
    }

    fn cover(&self, path: &Path) -> Option<Vec<u8>> {
        match open(path).ok()? {
            Kind::Flac(m) => m
                .pictures()
                .first()
                .map(|(p, _)| p.data().to_vec())
                .or_else(|| m.vorbis_comments().and_then(|vc| vc.pictures().first()).map(|(p, _)| p.data().to_vec())),
            Kind::Id3(m) => {
                let tag = m.id3v2()?;
                let pics: Vec<&Picture> = tag
                    .iter()
                    .filter_map(|f| match f {
                        Frame::Picture(p) => Some(&*p.picture),
                        _ => None,
                    })
                    .collect();
                let front = pics.iter().find(|p| p.pic_type() == PictureType::CoverFront);
                front.or(pics.first()).map(|p| p.data().to_vec())
            }
            Kind::Mp4(m) => m.ilst()?.pictures()?.next().map(|p| p.data().to_vec()),
            Kind::Opus(m) => m.vorbis_comments().pictures().first().map(|(p, _)| p.data().to_vec()),
            Kind::Vorbis(m) => m.vorbis_comments().pictures().first().map(|(p, _)| p.data().to_vec()),
        }
    }

    fn write_cover(&self, path: &Path, image: Option<&[u8]>) -> Result<(), TagError> {
        let image = image.filter(|i| !i.is_empty());
        let mut kind = open(path)?;
        match &mut kind {
            Kind::Flac(m) => {
                // lofty writes nothing for a FLAC without comments or pictures, so the last
                // picture would stay: an (empty) comment block makes it rewrite the blocks
                if m.vorbis_comments().is_none() {
                    m.set_vorbis_comments(VorbisComments::default());
                }
                ogg_picture(m, image)
            }
            Kind::Opus(m) => ogg_picture(m.vorbis_comments_mut(), image),
            Kind::Vorbis(m) => ogg_picture(m.vorbis_comments_mut(), image),
            Kind::Id3(m) => {
                if m.id3v2().is_none() {
                    m.set_id3v2(Id3v2Tag::new());
                }
                if let Some(tag) = m.id3v2_mut() {
                    let _ = tag.remove(&FrameId::Valid(Cow::Borrowed("APIC"))).count();
                    if let Some(img) = image {
                        let mut pic = picture(img);
                        pic.set_description(Some("Cover".into()));
                        tag.insert_picture(pic);
                    }
                }
            }
            Kind::Mp4(m) => {
                if m.ilst().is_none() {
                    m.set_ilst(Ilst::default());
                }
                if let Some(ilst) = m.ilst_mut() {
                    ilst.remove_pictures();
                    if let Some(img) = image {
                        ilst.insert_picture(picture(img));
                    }
                }
            }
        }
        save(&kind, path)
    }
}

#[cfg(test)]
mod tests {
    //! test_tagclean.py's tag-writing tests on the fixtures of tests/fixtures/core/audio
    //! (made by make_fixtures.py with ffmpeg; copies, never the originals).
    use super::*;
    use crate::music::tagfix::Tagger;

    fn fixture(name: &str) -> Option<(tempfile::TempDir, std::path::PathBuf)> {
        let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/core/audio").join(name);
        if !src.is_file() {
            return None;
        }
        let t = tempfile::tempdir().unwrap();
        let dst = t.path().join(name);
        std::fs::copy(&src, &dst).unwrap();
        Some((t, dst))
    }

    fn dir_of() -> std::path::PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/core/audio")
    }

    fn fixtures() -> Vec<String> {
        let dir = dir_of();
        let mut out: Vec<String> = std::fs::read_dir(dir)
            .map(|d| d.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect())
            .unwrap_or_default();
        out.retain(|n| [".mp3", ".opus", ".flac", ".m4a", ".ogg"].iter().any(|e| n.to_lowercase().ends_with(e)));
        // real audio only («notas.mp3» is text with an audio name)
        out.retain(|n| crate::tags::read(&dir_of().join(n)).duration.is_some());
        out.sort();
        out
    }

    fn snap(t: &str, a: &str, al: &str, y: &str) -> Map<String, Value> {
        json!({"title": t, "artist": a, "album": al, "year": y}).as_object().unwrap().clone()
    }

    // test_tagclean.py::test_write_and_undo (mp3, opus, flac, m4a)
    #[test]
    fn write_and_undo() {
        let names = fixtures();
        assert!(names.len() >= 4, "{names:?}");
        for name in names {
            let (_t, f) = fixture(&name).unwrap();
            let tags = LoftyTagger;
            let before = crate::tags::read(&f);
            let snap0 = tags.snapshot(&f).unwrap();
            tags.write(&f, &[("title", "Tití Me Preguntó".into()), ("artist", "米津玄師".into()), ("album", "Un Verano".into())])
                .unwrap();
            let now = crate::tags::read(&f);
            assert_eq!((now.title.as_str(), now.artist.as_str(), now.album.as_str()), ("Tití Me Preguntó", "米津玄師", "Un Verano"), "{name}");
            assert_eq!(now.duration, before.duration, "{name}");
            // only the fields given are written
            tags.write(&f, &[("title", "Other".into())]).unwrap();
            assert_eq!(tags.snapshot(&f).unwrap(), snap("Other", "米津玄師", "Un Verano", &snap0["year"].as_str().unwrap().to_string()), "{name}");
            // undo
            let fields: Vec<(&str, String)> = FIELDS.iter().map(|k| (*k, snap0[*k].as_str().unwrap().to_string())).collect();
            tags.write(&f, &fields).unwrap();
            // the bitrate is the file's size over its length: a rewritten comment header may
            // move it by a kbps (docs/QA.md › C213); everything else is as it was
            let after = crate::tags::read(&f);
            assert!(after.bitrate.zip(before.bitrate).is_none_or(|(a, b)| (a - b).abs() <= 2), "{name}");
            assert_eq!(crate::tags::AudioInfo { bitrate: before.bitrate, ..after }, before, "{name}");
            assert_eq!(tags.snapshot(&f).unwrap(), snap0, "{name}");
        }
    }

    // test_tagclean.py::test_cover_write_and_undo + test_write_keeps_cover
    #[test]
    fn cover_write_undo_and_kept_by_tag_writes() {
        for name in fixtures() {
            let (_t, f) = fixture(&name).unwrap();
            let tags = LoftyTagger;
            let title = tags.snapshot(&f).unwrap()["title"].clone();
            let before = tags.cover(&f);
            let mut jpeg = vec![0xFF, 0xD8, 0xFF, 0xE0];
            jpeg.extend(b"fake jpeg".repeat(20));
            tags.write_cover(&f, Some(&jpeg)).unwrap();
            assert_eq!(tags.cover(&f).as_deref(), Some(&jpeg[..]), "{name}");
            tags.write(&f, &[("title", "New".into())]).unwrap();
            assert_eq!(tags.cover(&f).as_deref(), Some(&jpeg[..]), "{name}: writing tags keeps the cover");
            tags.write(&f, &[("title", title.as_str().unwrap().to_string())]).unwrap();
            tags.write_cover(&f, before.as_deref()).unwrap(); // undo
            assert_eq!(tags.cover(&f), before, "{name}");
            assert_eq!(tags.snapshot(&f).unwrap()["title"], title, "{name}: tags untouched");
        }
    }

    // test_tagclean.py::test_wav_not_supported + test_not_audio
    #[test]
    fn wav_and_non_audio_are_refused() {
        let t = tempfile::tempdir().unwrap();
        let f = t.path().join("x.opus");
        std::fs::write(&f, b"not audio at all").unwrap();
        assert!(LoftyTagger.write(&f, &[("title", "x".into())]).is_err());
        if let Some(name) = std::fs::read_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/core/audio"))
            .ok()
            .and_then(|d| d.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).find(|n| n.ends_with(".wav")))
        {
            let (_t, wav) = fixture(&name).unwrap();
            let err = LoftyTagger.write(&wav, &[("title", "x".into())]).unwrap_err();
            assert_eq!(err, TagError::Other("Este formato no admite tags".into()));
        }
    }
}
