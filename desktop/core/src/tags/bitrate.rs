//! The bitrate as mutagen computes it, for the formats where lofty's number
//! differs (lofty rounds its own way): MP3 (Xing/Info header, else the first
//! frame's), FLAC (audio bytes after the metadata blocks over the length) and
//! MP4 (the `avgBitrate` the file declares, `esds` or the ALAC cookie).
//! Bits per second; None when the file doesn't say (then lofty's is used).

use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

fn read_all(path: &Path, limit: u64) -> Option<Vec<u8>> {
    let mut f = std::fs::File::open(path).ok()?;
    let mut buf = Vec::new();
    f.by_ref().take(limit).read_to_end(&mut buf).ok()?;
    Some(buf)
}

fn be32(b: &[u8], i: usize) -> Option<u32> {
    Some(u32::from_be_bytes(b.get(i..i + 4)?.try_into().ok()?))
}

/// Bytes taken by ID3v2 tags at the start (WMP writes several).
fn skip_id3(b: &[u8]) -> usize {
    let mut pos = 0;
    while b.len() >= pos + 10 && &b[pos..pos + 3] == b"ID3" {
        let size = b[pos + 6..pos + 10].iter().fold(0usize, |acc, &x| (acc << 7) | (x & 0x7f) as usize);
        let footer = if b[pos + 5] & 0x10 != 0 { 10 } else { 0 };
        pos += 10 + size + footer;
    }
    pos
}

const BITRATES: [[u32; 15]; 5] = [
    [0, 32, 64, 96, 128, 160, 192, 224, 256, 288, 320, 352, 384, 416, 448], // v1 L1
    [0, 32, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320, 384],    // v1 L2
    [0, 32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320],     // v1 L3
    [0, 32, 48, 56, 64, 80, 96, 112, 128, 144, 160, 176, 192, 224, 256],    // v2 L1
    [0, 8, 16, 24, 32, 40, 48, 56, 64, 80, 96, 112, 128, 144, 160],         // v2 L2/L3
];

struct Frame {
    v1: bool,
    layer: u32,
    mode: u32,
    bitrate: u32, // bps
    sample_rate: u32,
    frame_size: u32, // samples
    length: usize,   // bytes
}

fn frame_at(b: &[u8], i: usize) -> Option<Frame> {
    let h = be32(b, i)?;
    if h >> 21 != 0x7ff {
        return None;
    }
    let version = (h >> 19) & 3;
    let layer_bits = (h >> 17) & 3;
    let br = ((h >> 12) & 0xf) as usize;
    let sr = ((h >> 10) & 3) as usize;
    let padding = (h >> 9) & 1;
    let mode = (h >> 6) & 3;
    if version == 1 || layer_bits == 0 || sr == 3 || br == 0xf || br == 0 {
        return None;
    }
    let layer = 4 - layer_bits;
    let v1 = version == 3;
    let row = if v1 { layer as usize - 1 } else if layer == 1 { 3 } else { 4 };
    let bitrate = BITRATES[row][br] * 1000;
    let rates = match version {
        3 => [44100, 48000, 32000],
        2 => [22050, 24000, 16000],
        _ => [11025, 12000, 8000],
    };
    let sample_rate = rates[sr];
    let (frame_size, slot) = if layer == 1 {
        (384, 4)
    } else if !v1 && layer == 3 {
        (576, 1)
    } else {
        (1152, 1)
    };
    let length = (((frame_size / 8 * bitrate) / sample_rate + padding) * slot) as usize;
    Some(Frame { v1, layer, mode, bitrate, sample_rate, frame_size, length })
}

pub fn mp3(path: &Path) -> Option<f64> {
    let b = read_all(path, 1 << 20)?;
    let start = skip_id3(&b);
    // the first frame followed by another one (mutagen wants a run of frames)
    let (at, fr) = (start..b.len().saturating_sub(4)).find_map(|i| {
        let fr = frame_at(&b, i)?;
        let next = i + fr.length;
        (fr.length > 0 && (next + 4 > b.len() || frame_at(&b, next).is_some())).then_some((i, fr))
    })?;
    if fr.layer == 3 {
        let off = match (fr.v1, fr.mode == 3) {
            (true, false) => 36,
            (true, true) => 21,
            (false, false) => 21,
            (false, true) => 13,
        };
        let x = at + off;
        if matches!(b.get(x..x + 4), Some(b"Xing") | Some(b"Info")) {
            let flags = be32(&b, x + 4)?;
            let mut p = x + 8;
            let frames = if flags & 1 != 0 {
                p += 4;
                Some(be32(&b, p - 4)?)
            } else {
                None
            };
            let bytes = if flags & 2 != 0 { Some(be32(&b, p)?) } else { None };
            return match (frames, bytes) {
                (Some(frames), Some(bytes)) if frames > 0 => {
                    let samples = fr.frame_size as f64 * frames as f64;
                    let audio = (bytes as usize).saturating_sub(fr.length) as f64;
                    Some((audio * 8.0 * fr.sample_rate as f64 / samples).round_ties_even())
                }
                _ => Some(fr.bitrate as f64),
            };
        }
    }
    Some(fr.bitrate as f64)
}

pub fn flac(path: &Path) -> Option<f64> {
    let mut f = std::fs::File::open(path).ok()?;
    let size = f.metadata().ok()?.len();
    let head = read_all(path, 1 << 16)?;
    let mut pos = skip_id3(&head) as u64;
    f.seek(SeekFrom::Start(pos)).ok()?;
    let mut magic = [0u8; 4];
    f.read_exact(&mut magic).ok()?;
    if &magic != b"fLaC" {
        return None;
    }
    pos += 4;
    let mut length = None;
    loop {
        let mut h = [0u8; 4];
        f.seek(SeekFrom::Start(pos)).ok()?;
        f.read_exact(&mut h).ok()?;
        let last = h[0] & 0x80 != 0;
        let kind = h[0] & 0x7f;
        let len = u32::from_be_bytes([0, h[1], h[2], h[3]]) as u64;
        if kind == 0 {
            let mut si = [0u8; 18];
            f.read_exact(&mut si).ok()?;
            let rate = (u32::from(si[10]) << 12) | (u32::from(si[11]) << 4) | (u32::from(si[12]) >> 4);
            let samples = (u64::from(si[13] & 0x0f) << 32) | u64::from(u32::from_be_bytes([si[14], si[15], si[16], si[17]]));
            if rate > 0 {
                length = Some(samples as f64 / rate as f64);
            }
        }
        pos += 4 + len;
        if last {
            break;
        }
    }
    let length = length.filter(|l| *l > 0.0)?;
    Some(((size.saturating_sub(pos)) as f64 * 8.0 / length).trunc())
}

/// MP4: the first sound track's first sample entry (what mutagen reads).
pub fn mp4(path: &Path) -> Option<f64> {
    let mut f = std::fs::File::open(path).ok()?;
    let size = f.metadata().ok()?.len();
    let moov = find_box(&mut f, 0, size, b"moov")?;
    let mut pos = moov.0;
    while let Some((start, end)) = find_box(&mut f, pos, moov.1, b"trak") {
        pos = end;
        let Some(mdia) = find_box(&mut f, start, end, b"mdia") else { continue };
        let Some(hdlr) = find_box(&mut f, mdia.0, mdia.1, b"hdlr") else { continue };
        let h = read_at(&mut f, hdlr.0, 12)?;
        if &h[8..12] != b"soun" {
            continue;
        }
        let minf = find_box(&mut f, mdia.0, mdia.1, b"minf")?;
        let stbl = find_box(&mut f, minf.0, minf.1, b"stbl")?;
        let stsd = find_box(&mut f, stbl.0, stbl.1, b"stsd")?;
        let data = read_at(&mut f, stsd.0, (stsd.1 - stsd.0).min(1 << 16) as usize)?;
        // version/flags (4), entry count (4), then the first entry atom
        let entry = data.get(8..)?;
        let esize = be32(entry, 0)? as usize;
        let kind = entry.get(4..8)?;
        let body = entry.get(8..esize.min(entry.len()))?;
        let children = body.get(28..)?; // AudioSampleEntry fields
        return match kind {
            b"mp4a" => esds_bitrate(child(children, b"esds")?).map(f64::from),
            b"alac" => {
                let c = child(children, b"alac")?;
                // full atom (4), frameLength (4), compatibleVersion, sampleSize, 3 rice, channels,
                // maxRun (2), maxFrameBytes (4), avgBitRate (4)
                (c.get(8) == Some(&0)).then(|| be32(c, 4 + 4 + 1 + 1 + 3 + 1 + 2 + 4)).flatten().map(f64::from)
            }
            _ => None,
        };
    }
    None
}

fn read_at(f: &mut std::fs::File, at: u64, n: usize) -> Option<Vec<u8>> {
    f.seek(SeekFrom::Start(at)).ok()?;
    let mut buf = vec![0u8; n];
    f.read_exact(&mut buf).ok()?;
    Some(buf)
}

/// The first box `name` between `from` and `to`: (start of its body, its end).
fn find_box(f: &mut std::fs::File, from: u64, to: u64, name: &[u8; 4]) -> Option<(u64, u64)> {
    let mut pos = from;
    while pos + 8 <= to {
        let h = read_at(f, pos, 8)?;
        let mut size = u64::from(u32::from_be_bytes(h[0..4].try_into().ok()?));
        let mut header = 8;
        if size == 1 {
            let big = read_at(f, pos + 8, 8)?;
            size = u64::from_be_bytes(big.try_into().ok()?);
            header = 16;
        } else if size == 0 {
            size = to - pos;
        }
        if size < header {
            return None;
        }
        if &h[4..8] == name {
            return Some((pos + header, (pos + size).min(to)));
        }
        pos += size;
    }
    None
}

/// The body of the child atom `name` in a run of atoms.
fn child<'a>(mut b: &'a [u8], name: &[u8; 4]) -> Option<&'a [u8]> {
    while b.len() >= 8 {
        let size = be32(b, 0)? as usize;
        if size < 8 {
            return None;
        }
        if &b[4..8] == name {
            return b.get(8..size.min(b.len()));
        }
        b = b.get(size..)?;
    }
    None
}

/// esds (full atom) → ES_Descriptor (3) → DecoderConfigDescriptor (4) → avgBitrate.
fn esds_bitrate(esds: &[u8]) -> Option<u32> {
    if esds.first() != Some(&0) {
        return None;
    }
    let mut b = esds.get(4..)?;
    let desc_len = |b: &mut &[u8]| -> Option<()> {
        for _ in 0..4 {
            let (&x, rest) = b.split_first()?;
            *b = rest;
            if x & 0x80 == 0 {
                break;
            }
        }
        Some(())
    };
    if *b.first()? != 3 {
        return None;
    }
    b = &b[1..];
    desc_len(&mut b)?;
    let flags = *b.get(2)?;
    let mut skip = 3;
    if flags & 0x80 != 0 {
        skip += 2;
    }
    if flags & 0x40 != 0 {
        skip += 1 + *b.get(skip)? as usize;
    }
    if flags & 0x20 != 0 {
        skip += 2;
    }
    b = b.get(skip..)?;
    if *b.first()? != 4 {
        return None;
    }
    b = &b[1..];
    desc_len(&mut b)?;
    // objectTypeIndication, streamType, bufferSizeDB (3), maxBitrate (4), avgBitrate (4)
    be32(b, 1 + 1 + 3 + 4)
}
