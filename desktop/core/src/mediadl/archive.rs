//! `archive.txt` (yt-dlp's own format, one `<extractor> <id>` per line), «registrar lo que ya
//! tengo» (`scan_existing`, Invoke-ScanExistingFiles), the `.mp4` left in an audio folder
//! (`leftover_videos`) and forgetting ids so they download again.

use std::io::Write;
use std::path::Path;
use std::time::Duration;

use serde_json::{json, Value};

use super::{lazy_re, AUDIO_EXT, ARCHIVE};
use crate::tools;

/// A line's end as Python and yt-dlp write text files on Windows.
const NL: &str = if cfg!(windows) { "\r\n" } else { "\n" };

/// The ids an archive holds (the last word of each line).
pub fn archived_ids(folder: &Path) -> std::collections::HashSet<String> {
    std::fs::read(folder.join(ARCHIVE))
        .map(|b| String::from_utf8_lossy(&b).lines().filter(|l| !l.trim().is_empty()).filter_map(|l| l.split_whitespace().last().map(str::to_string)).collect())
        .unwrap_or_default()
}

fn append(folder: &Path, lines: &[String]) -> std::io::Result<()> {
    let mut f = std::fs::OpenOptions::new().create(true).append(true).open(folder.join(ARCHIVE))?;
    f.write_all(lines.iter().map(|l| format!("{l}{NL}")).collect::<String>().as_bytes())
}

/// Entries into the folder's archive, so they count as downloaded (only what comes later is
/// fetched). The number added.
pub fn mark_seen(folder: &Path, entries: &[(String, String)]) -> std::io::Result<usize> {
    std::fs::create_dir_all(folder)?;
    let have = archived_ids(folder);
    let new: Vec<String> = entries.iter().filter(|(_, v)| !have.contains(v)).map(|(ie, v)| format!("{ie} {v}")).collect();
    if !new.is_empty() {
        append(folder, &new)?;
    }
    Ok(new.len())
}

lazy_re!(re_id_in_name, r"\[([A-Za-z0-9_-]{11})\]");
lazy_re!(re_yt_link, r"(?:v=|youtu\.be/|embed/)([A-Za-z0-9_-]{11})");
lazy_re!(re_leftover, r"\[([A-Za-z0-9_-]{6,})\]$");

/// The YouTube id in a file's tags (`purl`, `comment`…), read with ffprobe.
pub fn id_from_tags(ffprobe: &Path, path: &Path) -> Option<String> {
    let p = path.display().to_string();
    let out = tools::run_quick(ffprobe, &["-v", "quiet", "-print_format", "json", "-show_entries", "format_tags", &p], Duration::from_secs(30))?;
    let v: Value = serde_json::from_str(&out).ok()?;
    let tags = v.get("format")?.get("tags")?.as_object()?;
    for (k, val) in tags {
        if ["purl", "purchase_url", "comment"].contains(&k.to_lowercase().as_str()) {
            if let Some(c) = re_yt_link().captures(&super::py_str(val)) {
                return Some(c[1].to_string());
            }
        }
    }
    None
}

/// Invoke-ScanExistingFiles: the YouTube ids of audio files already in a folder go into its
/// archive.txt so they aren't downloaded again. `id_from_tags` reads a file's tags (ffprobe).
pub fn scan_existing(folder: &Path, id_from_tags: &dyn Fn(&Path) -> Option<String>, progress: &dyn Fn(usize, usize)) -> Value {
    let mut known: std::collections::HashSet<String> = std::fs::read(folder.join(ARCHIVE))
        .map(|b| String::from_utf8_lossy(&b).lines().map(|l| l.trim().to_lowercase()).filter(|l| !l.is_empty()).collect())
        .unwrap_or_default();
    let mut files: Vec<std::path::PathBuf> = std::fs::read_dir(folder)
        .map(|rd| {
            rd.flatten()
                .map(|e| e.path())
                .filter(|p| p.is_file() && p.extension().is_some_and(|x| AUDIO_EXT.contains(&x.to_string_lossy().to_lowercase().as_str())))
                .collect()
        })
        .unwrap_or_default();
    files.sort();
    let (mut new, mut already, mut no_id) = (Vec::new(), 0, Vec::new());
    for (i, f) in files.iter().enumerate() {
        progress(i + 1, files.len());
        let name = f.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let vid = id_from_tags(f).or_else(|| re_id_in_name().captures(&name).map(|c| c[1].to_string()));
        let Some(vid) = vid else {
            no_id.push(name);
            continue;
        };
        let entry = format!("youtube {vid}");
        if known.contains(&entry.to_lowercase()) {
            already += 1;
        } else {
            known.insert(entry.to_lowercase());
            new.push(entry);
        }
    }
    if !new.is_empty() {
        let _ = append(folder, &new);
    }
    json!({"files": files.len(), "registered": new.len(), "already": already, "no_id": no_id})
}

/// Get-LeftoverMp4Ids: `.mp4` files with an [id] in an audio folder (any depth).
pub fn leftover_videos(folder: &Path) -> Vec<Value> {
    let mut out = Vec::new();
    let mut stack = vec![folder.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else { continue };
        let mut entries: Vec<_> = rd.flatten().map(|e| e.path()).collect();
        entries.sort();
        for p in entries {
            if p.is_dir() {
                stack.push(p);
            } else if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("mp4")) {
                let stem = p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
                if let Some(c) = re_leftover().captures(&stem) {
                    out.push(json!({"id": &c[1], "path": p.display().to_string(), "name": p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()}));
                }
            }
        }
    }
    out
}

/// Ids out of the archive (they download again). The number of lines removed.
pub fn forget_in_archive(folder: &Path, ids: &[String]) -> usize {
    let archive = folder.join(ARCHIVE);
    if !archive.is_file() || ids.is_empty() {
        return 0;
    }
    let text = String::from_utf8_lossy(&std::fs::read(&archive).unwrap_or_default()).into_owned();
    let lines: Vec<&str> = text.lines().collect();
    let res: Vec<regex::Regex> = ids.iter().filter_map(|i| regex::Regex::new(&format!(r"\b{}\b", regex::escape(i))).ok()).collect();
    let keep: Vec<&str> = lines.iter().filter(|l| !res.iter().any(|r| r.is_match(l))).copied().collect();
    let _ = std::fs::write(&archive, keep.iter().map(|l| format!("{l}{NL}")).collect::<String>());
    lines.len() - keep.len()
}
