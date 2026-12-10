//! yt-dlp's arguments for a preset and a link (`build_args`), in the engine's order.

use std::path::Path;

use super::{flag, int, lazy_re, text, MediaError, Preset, ARCHIVE};
use crate::tools::Tools;

/// `str(path)` the way pathlib prints it on Windows (separators as `\`).
fn path_str(p: &Path) -> String {
    let s = p.display().to_string();
    if cfg!(windows) {
        s.replace('/', "\\")
    } else {
        s
    }
}

/// Set-TemplateLengthCaps from the script: cap free-text fields so the whole path (plus yt-dlp's
/// .part/.temp/.webp intermediates) stays under 260 characters, leaving [id] and the extension.
pub fn cap_template(template: &str, out_dir: &Path) -> String {
    let dir = path_str(out_dir);
    let avail = 260 - (dir.trim_end_matches(['\\', '/']).chars().count() as i64 + 1) - 40;
    let tag = "%(uploader)s";
    let mut inline = false;
    let mut folder = false;
    for (i, _) in template.match_indices(tag) {
        match template[i + tag.len()..].chars().next() {
            Some('\\') | Some('/') => folder = true,
            _ => inline = true,
        }
    }
    let reserve = 20 + if inline { 50 } else { 0 };
    let avail = if folder { avail - 50 } else { avail };
    let title_cap = (avail - reserve).clamp(40, 140);
    template.replace("%(title)s", &format!("%(title).{title_cap}s")).replace("%(uploader)s", "%(uploader).50s")
}

/// Text fields a site controls that a template may put in a name (QA C137).
pub const NAME_FIELDS: [&str; 20] = [
    "title", "fulltitle", "alt_title", "uploader", "uploader_id", "channel", "creator", "artist", "album", "album_artist", "track", "playlist",
    "playlist_title", "playlist_uploader", "series", "season", "episode", "location", "extractor", "extractor_key",
];
pub const UNSAFE_NAME: &str = r"^(?:[\s.]*$|(?i:con|prn|aux|nul|com[0-9]|lpt[0-9])(?=\s*(?:\.|$)))";

lazy_re!(re_field, r"%\((\w+)");

/// A name in a «, »-separated artist list said again later (any case): yt-dlp's `re.sub` with
/// [`DEDUPE_TO`] keeps the first and drops that repeat (`mediadl.DEDUPE_ARTISTS`, QA C1027).
pub const DEDUPE_ARTISTS: &str = r"(?i)^((?:[^,]+, )*?)([^,]+)((?:, [^,]+)*?), \2(?=,|$)";
pub const DEDUPE_TO: &str = r"\1\2\3";
/// Repeats dropped at most (one per pass).
pub const DEDUPE_PASSES: usize = 4;

/// yt-dlp arguments that change a name field that would climb out of the folder or be a device
/// («..» → «.._», «CON» → «CON_»), before the name is made. Only text fields: a number would make
/// yt-dlp print a warning for every video.
pub fn safe_name_args(templates: &[&str]) -> Vec<String> {
    let mut fields: Vec<String> = templates
        .iter()
        .flat_map(|t| re_field().captures_iter(t).map(|c| c[1].to_string()).collect::<Vec<_>>())
        .filter(|f| NAME_FIELDS.contains(&f.as_str()))
        .collect();
    fields.sort();
    fields.dedup();
    if fields.is_empty() {
        return vec![];
    }
    vec!["--replace-in-metadata".into(), fields.join(","), UNSAFE_NAME.into(), r"\g<0>_".into()]
}

lazy_re!(re_hms, r"^(?:(\d+)h)?\s*(?:(\d+)m)?\s*(?:(\d+)s)?$");

/// "1:02:10", "62:10", "3730" or "1h2m10s" → seconds.
fn secs(t: &str) -> Option<i64> {
    let t = t.trim().to_lowercase();
    if t.is_empty() {
        return None;
    }
    if let Some(c) = re_hms().captures(&t) {
        if (1..=3).any(|i| c.get(i).is_some()) {
            let g = |i| c.get(i).map(|m| m.as_str().parse::<i64>().unwrap_or(0)).unwrap_or(0);
            return Some(g(1) * 3600 + g(2) * 60 + g(3));
        }
    }
    let parts: Vec<&str> = t.split(':').collect();
    if (1..=3).contains(&parts.len()) && parts.iter().all(|x| !x.is_empty() && x.chars().all(|c| c.is_ascii_digit())) {
        return Some(parts.iter().fold(0, |n, x| n * 60 + x.parse::<i64>().unwrap_or(0)));
    }
    None
}

/// A time range "start-end" (either side may be empty) → "a-b" in seconds, or "".
pub fn parse_section(text: &str) -> String {
    let text = text.trim();
    let Some((a, b)) = text.split_once('-') else { return String::new() };
    let sa = if a.trim().is_empty() { Some(0) } else { secs(a) };
    let sb = if b.trim().is_empty() { None } else { secs(b) };
    let Some(sa) = sa else { return String::new() };
    if (!b.trim().is_empty() && sb.is_none()) || sb.is_some_and(|sb| sb <= sa) {
        return String::new();
    }
    format!("{sa}-{}", sb.map(|x| x.to_string()).unwrap_or_default())
}

fn clock(n: i64) -> String {
    let (h, rest) = (n / 3600, n % 3600);
    let (m, s) = (rest / 60, rest % 60);
    if h > 0 {
        format!("{h}h{m:02}m{s:02}s")
    } else {
        format!("{m}m{s:02}s")
    }
}

/// The yt-dlp command line for one link (`build_args`), ending in `-- <url>` so a link can never
/// be read as an option.
pub fn build_args(preset: &Preset, url: &str, out_dir: &Path, with_cookies: bool, tools: &Tools) -> Result<Vec<String>, MediaError> {
    let mut a: Vec<String> = [
        "--newline",
        "--no-simulate",
        "--progress",
        "--no-colors",
        "--progress-template",
        "download:[bakin-p]%(progress.{status,downloaded_bytes,total_bytes,total_bytes_estimate,speed,eta,fragment_index,fragment_count})j",
        "--progress-template",
        "postprocess:[bakin-pp]%(progress.{status,postprocessor})j",
        "-O",
        "before_dl:[bakin-s]%(.{id,title,uploader,duration,playlist_index,n_entries,playlist_title,extractor_key,webpage_url})j",
        "-O",
        "after_move:[bakin-d]%(.{id,title,filepath,extractor_key})j",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    let mut push = |xs: &[&str]| a.extend(xs.iter().map(|s| s.to_string()));
    if let Some(ff) = &tools.ffmpeg {
        if let Some(dir) = ff.parent() {
            push(&["--ffmpeg-location", &path_str(dir)]);
        }
    }
    if let Some(deno) = &tools.deno {
        push(&["--js-runtimes", &format!("deno:{}", path_str(deno))]);
    }
    let video = text(preset, "mode") == "video";
    if video {
        let h = int(preset, "video_max_height");
        let cap = if h > 0 { format!("[height<={h}]") } else { String::new() };
        push(&["--format", &format!("bestvideo{cap}[ext=mp4]+bestaudio[ext=m4a]/bestvideo{cap}+bestaudio/best{cap}"), "--merge-output-format", "mp4"]);
    } else {
        push(&["--extract-audio", "--audio-format", text(preset, "audio_format"), "--audio-quality", text(preset, "audio_quality")]);
    }
    if flag(preset, "embed_thumbnail") {
        push(&["--embed-thumbnail"]);
    }
    if flag(preset, "embed_metadata") {
        push(&["--embed-metadata"]);
    }
    let section = text(preset, "section").to_string();
    if flag(preset, "archive") && section.is_empty() {
        // a clip must not mark the whole video as downloaded
        push(&["--download-archive", &path_str(&out_dir.join(ARCHIVE))]);
    }
    if !section.is_empty() {
        let (s, e) = section.split_once('-').unwrap_or((&section, ""));
        push(&["--download-sections", &format!("*{s}-{}", if e.is_empty() { "inf" } else { e })]);
        if video {
            push(&["--force-keyframes-at-cuts"]); // exact cuts (re-encodes around them)
        }
    }
    if flag(preset, "split_chapters") {
        let chapter = out_dir.join("%(title).80s").join("%(section_number)03d - %(section_title).80s.%(ext)s");
        push(&["--split-chapters", "-o", &format!("chapter:{}", path_str(&chapter))]);
    }
    if video && !text(preset, "subtitles").is_empty() {
        push(&["--write-subs", "--write-auto-subs", "--sub-langs", text(preset, "subtitles"), "--embed-subs"]);
    }
    let mut template = text(preset, "template").to_string();
    if !section.is_empty() {
        // the clip gets its own name: "Title [id] (tramo 1h02m10s-1h15m00s)"
        let (s, e) = section.split_once('-').unwrap_or((&section, ""));
        let end = if e.is_empty() { "fin".to_string() } else { clock(e.parse().unwrap_or(0)) };
        template = template.replace(".%(ext)s", &format!(" (tramo {}-{end}).%(ext)s", clock(s.parse().unwrap_or(0))));
    }
    push(&["--no-overwrites", "--output", &path_str(&out_dir.join(cap_template(&template, out_dir))), "--windows-filenames"]);
    let chapters = if flag(preset, "split_chapters") { "%(title)s" } else { "" };
    a.extend(safe_name_args(&[&template, chapters]));
    let mut push = |xs: &[&str]| a.extend(xs.iter().map(|s| s.to_string()));
    if flag(preset, "embed_metadata") {
        // YouTube Music credits a name more than once («A, B, A, A»): each pass drops one repeat
        // from the artist tags written into the file (QA C1027), after the names' own guard
        for _ in 0..DEDUPE_PASSES {
            push(&["--replace-in-metadata", "artist,album_artist", DEDUPE_ARTISTS, DEDUPE_TO]);
        }
    }
    if int(preset, "sleep_max") != 0 {
        push(&["--sleep-interval", &int(preset, "sleep_min").to_string(), "--max-sleep-interval", &int(preset, "sleep_max").to_string()]);
    }
    let retries = int(preset, "retries").to_string();
    push(&["--retries", &retries, "--fragment-retries", &retries, "--no-abort-on-error", "--ignore-errors"]);
    if with_cookies {
        a.extend(super::cookies::cookie_args(preset)?);
    }
    let mut push = |xs: &[&str]| a.extend(xs.iter().map(|s| s.to_string()));
    if !text(preset, "sponsorblock").is_empty() {
        push(&["--sponsorblock-remove", text(preset, "sponsorblock")]);
    }
    if !text(preset, "rate_limit").is_empty() {
        push(&["--limit-rate", text(preset, "rate_limit")]);
    }
    if !text(preset, "playlist_items").is_empty() {
        push(&["--playlist-items", text(preset, "playlist_items")]);
    } else if !flag(preset, "_all_items") {
        // no link brings more than this without asking; an endless mix never runs unbounded (C952)
        push(&["--playlist-end", &super::PLAYLIST_CAP.to_string()]);
    }
    // a radio or mix is only its song, whoever queued it (C950)
    // (and a single YouTube video is only itself: a list stripped when it was queued stays out)
    let solo = match super::link_kind(url) {
        "radio" => true,
        "" => super::is_youtube_video(url),
        _ => false,
    };
    let url = if solo { super::without_list(url) } else { url.to_string() };
    if solo {
        push(&["--no-playlist"]);
    }
    let max = int(preset, "_max_downloads");
    if max > 0 {
        push(&["--max-downloads", &max.to_string()]); // today's remaining budget
    }
    push(&["--", &url]);
    Ok(a)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sections_and_clocks() {
        assert_eq!(parse_section("1:02:10-1:15:00"), "3730-4500");
        assert_eq!(parse_section("-30"), "0-30");
        assert_eq!(parse_section("1h2m-"), "3720-");
        assert_eq!(parse_section("30-10"), "");
        assert_eq!(parse_section("abc-1"), "");
        assert_eq!(parse_section("10"), "");
        assert_eq!(clock(3730), "1h02m10s");
        assert_eq!(clock(70), "1m10s");
    }
}
