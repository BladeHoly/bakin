//! Library ids and the plain facts of a file, as `bakin/library.py` makes them
//! (RYP §7 rule 2): an item is `"<collection>|<rel>"`, `rel` with `/`; a
//! user folder is `dir:` + the first 12 hex of sha1(path in lower case); a
//! Bakin folder is `md:<its name>`; `mtime` is truncated to whole seconds.
//! Also what `library.scan` skips and how it tells kinds apart, so a walk in
//! Rust lists the same files as Python's.

use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use serde_json::{json, Value};

pub const IMAGE: [&str; 12] = ["jpg", "jpeg", "png", "webp", "gif", "bmp", "tif", "tiff", "avif", "heic", "heif", "jfif"];
pub const VIDEO: [&str; 10] = ["mp4", "m4v", "mov", "webm", "mkv", "avi", "wmv", "mpg", "mpeg", "3gp"];
pub const AUDIO: [&str; 11] = ["mp3", "wav", "flac", "m4a", "aac", "ogg", "oga", "opus", "wma", "aif", "aiff"];
pub const META_FILE: &str = ".bakin-meta.json";
const SKIP_DIRS: [&str; 3] = [".partial", "$recycle.bin", "system volume information"];
const SKIP_FILES: [&str; 4] = [META_FILE, "desktop.ini", "thumbs.db", "archive.txt"];
const SKIP_SUFFIXES: [&str; 4] = [".tmp", ".part", ".ytdl", ".temp"];

/// `library.kind_of`.
pub fn kind_of(ext: &str) -> &'static str {
    let ext = ext.to_lowercase();
    let e = ext.as_str();
    if IMAGE.contains(&e) {
        "image"
    } else if VIDEO.contains(&e) {
        "video"
    } else if AUDIO.contains(&e) {
        "audio"
    } else {
        "other"
    }
}

/// `library.folder_id`: `str(path).lower()` hashed. The path is used as
/// given (Python's `str(Path)` turns `/` into `\` on Windows; so does this).
pub fn folder_id(path: &Path) -> String {
    let text = path_str(path).to_lowercase();
    let hex = sha1_smol::Sha1::from(text.as_bytes()).digest().to_string();
    format!("dir:{}", &hex[..12])
}

/// The collection of one of Bakin's own folders (presets, Wallhaven).
pub fn media_collection_id(folder_name: &str) -> String {
    format!("md:{folder_name}")
}

pub fn item_id(col: &str, rel: &str) -> String {
    format!("{col}|{rel}")
}

/// `str(Path(p))` on this platform: on Windows every `/` becomes `\`, and
/// repeated or trailing separators go (except a drive's root).
pub fn path_str(path: &Path) -> String {
    let s = path.to_string_lossy();
    if !cfg!(windows) {
        return path.components().collect::<PathBuf>().to_string_lossy().into_owned();
    }
    let s = s.replace('/', "\\");
    // keep a leading \\ (UNC), fold the rest
    let (head, body) = if let Some(rest) = s.strip_prefix(r"\\") { (r"\\", rest) } else { ("", s.as_str()) };
    let mut out = String::from(head);
    let mut prev_sep = false;
    for c in body.chars() {
        if c == '\\' {
            if !prev_sep {
                out.push(c);
            }
            prev_sep = true;
        } else {
            out.push(c);
            prev_sep = false;
        }
    }
    // a trailing separator goes, but not the root of a drive ("C:\")
    if out.ends_with('\\') && out.len() > 1 && !(out.len() == 3 && out.as_bytes()[1] == b':') && out != r"\\" {
        out.pop();
    }
    if out.is_empty() {
        ".".into()
    } else {
        out
    }
}

/// `p.relative_to(root).as_posix()`.
pub fn rel_posix(root: &Path, path: &Path) -> Option<String> {
    let rel = path.strip_prefix(root).ok()?;
    let parts: Vec<String> = rel.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect();
    Some(if parts.is_empty() { ".".into() } else { parts.join("/") })
}

/// Python's `int(st.st_mtime)`: seconds, truncated toward zero.
pub fn mtime_secs(meta: &std::fs::Metadata) -> i64 {
    match meta.modified() {
        Ok(t) => match t.duration_since(UNIX_EPOCH) {
            Ok(d) => d.as_secs() as i64,
            Err(e) => {
                // before 1970: int() truncates toward zero
                let d = e.duration();
                -(d.as_secs() as i64)
            }
        },
        Err(_) => 0,
    }
}

/// `Path(name).suffix[1:]`: the text after the last dot, if the dot isn't
/// the first character ("".git" has no suffix) and doesn't end the name.
pub fn suffix(name: &str) -> &str {
    match name.rfind('.') {
        Some(i) if i > 0 && i + 1 < name.len() => &name[i + 1..],
        _ => "",
    }
}

/// `re.search(r"\.f\d+\.\w+$", name)`: yt-dlp's format fragments ("x.f251.webm").
fn is_format_fragment(name: &str) -> bool {
    let word = |c: char| c.is_alphanumeric() || c == '_';
    // \w+$ : the tail after the last '.' made of word chars (non-empty)
    let Some(dot) = name.rfind('.') else { return false };
    let tail = &name[dot + 1..];
    if tail.is_empty() || !tail.chars().all(word) {
        return false;
    }
    // \.f\d+ right before it
    let head = &name[..dot];
    let digits = head.chars().rev().take_while(|c| c.is_ascii_digit()).count();
    if digits == 0 {
        return false;
    }
    let cut: usize = head.chars().rev().take(digits).map(char::len_utf8).sum();
    head[..head.len() - cut].ends_with(".f")
}

/// `library._has_media`: a folder with songs or videos, finished or downloading.
pub fn has_media(names: &[String]) -> bool {
    names.iter().any(|name| {
        let lower = name.to_lowercase();
        lower.split('.').skip(1).any(|e| AUDIO.contains(&e) || VIDEO.contains(&e) || e == "part" || e == "ytdl")
    })
}

/// A file `library.scan` leaves out (Bakin's own marks, partial downloads, hidden files).
pub fn skip_file(name: &str) -> bool {
    let lower = name.to_lowercase();
    SKIP_FILES.contains(&lower.as_str())
        || name.starts_with('.')
        || SKIP_SUFFIXES.iter().any(|s| lower.ends_with(s))
        || name.contains(".part-frag")
        || is_format_fragment(name)
        || is_temp_name(&lower)
}

/// `re.search(r"\.temp\.\w+$", name, re.I)`: yt-dlp's file while it converts («Tema.temp.m4a»),
/// left behind when it stopped half way (QA C911).
fn is_temp_name(lower: &str) -> bool {
    let Some(i) = lower.rfind(".temp.") else { return false };
    let tail = &lower[i + 6..];
    !tail.is_empty() && !tail.contains('.') && tail.chars().all(|c| c.is_alphanumeric() || c == '_')
}

/// A song, video or picture of 0 bytes: a download that never got its data (QA C911). The
/// library leaves it out, like a `.part`.
pub fn is_empty_media(kind: &str, size: u64) -> bool {
    size == 0 && kind != "other"
}

/// What a folder with songs or videos keeps next to them that isn't the user's: lyrics, cue
/// sheets, playlists, rip logs (`library.MUSIC_SIDECARS`, QA C920).
const MUSIC_SIDECARS: [&str; 8] = ["lrc", "cue", "nfo", "m3u", "m3u8", "pls", "log", "sfv"];

/// A file the library leaves out of a folder because it belongs to the music there (QA C920:
/// Imágenes showed a `.lnk` and two `.lrc`): a shortcut anywhere; and, where there are songs or
/// videos, their sidecars. Pictures next to songs are a matter of the folder (QA C970, which
/// replaced C920's «covers named like a song» rule): a music folder keeps only its songs
/// (`index::Spaces`), and Bakin's own folders leave out every picture next to songs (`covers_only`).
pub fn belongs_to_music(ext: &str, music_here: bool) -> bool {
    if ext == "lnk" || ext == "url" {
        return true;
    }
    music_here && MUSIC_SIDECARS.contains(&ext)
}

pub fn skip_dir(name: &str) -> bool {
    SKIP_DIRS.contains(&name.to_lowercase().as_str()) || name.starts_with('.')
}

/// The plain facts of every file of a collection, as `library.scan` lists
/// them before tags and image sizes: id, col, rel, name, path, kind, ext,
/// size, mtime, date. `media` = one of Bakin's own folders (where pictures
/// next to songs are covers, not photos). Sorted by id.
pub fn walk(col_id: &str, media: bool, root: &Path) -> Vec<Value> {
    let mut out = Vec::new();
    if root.is_dir() {
        walk_dir(col_id, media, root, root, &mut out);
    }
    out.sort_by(|a, b| a["id"].as_str().cmp(&b["id"].as_str()));
    out
}

fn walk_dir(col_id: &str, media: bool, root: &Path, dir: &Path, out: &mut Vec<Value>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    let mut files = Vec::new();
    let mut dirs = Vec::new();
    for e in entries.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        // os.walk: a link to a folder counts as a folder but isn't entered
        match e.file_type() {
            Ok(t) if t.is_dir() => dirs.push(name),
            Ok(t) if t.is_symlink() && e.path().is_dir() => {}
            Ok(_) => files.push(name),
            Err(_) => {}
        }
    }
    let music_here = has_media(&files);
    let covers_only = media && music_here;
    for name in &files {
        let ext = suffix(name).to_lowercase();
        if covers_only && IMAGE.contains(&ext.as_str()) {
            continue;
        }
        if skip_file(name) || belongs_to_music(&ext, music_here) {
            continue;
        }
        let p = dir.join(name);
        let Ok(st) = std::fs::metadata(&p) else { continue };
        if is_empty_media(kind_of(&ext), st.len()) {
            continue;
        }
        let Some(rel) = rel_posix(root, &p) else { continue };
        let mtime = mtime_secs(&st);
        out.push(json!({
            "id": item_id(col_id, &rel), "col": col_id, "rel": rel, "name": name,
            "path": path_str(&p), "kind": kind_of(&ext), "ext": ext, "size": st.len(),
            "mtime": mtime, "date": mtime,
        }));
    }
    for d in dirs {
        if !skip_dir(&d) {
            walk_dir(col_id, media, root, &dir.join(d), out);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // QA C911 / C920: half-downloaded files, shortcuts and a music folder's sidecars are not
    // library items. Its pictures are a matter of the folder (C970, index::Spaces): the walk
    // lists them all, the index keeps a music folder's songs only
    #[test]
    fn half_downloads_and_sidecars_stay_out() {
        let t = tempfile::tempdir().unwrap();
        let m = t.path().join("Music");
        std::fs::create_dir_all(m.join("fotos")).unwrap();
        let put = |n: &str, bytes: &[u8]| std::fs::write(m.join(n), bytes).unwrap();
        put("Boyeboy - Love.m4a", b"audio");
        put("Boyeboy - Love.opus", b""); // 0 bytes: never got its data
        put("Boyeboy - Love.temp.m4a", b"x"); // yt-dlp stopped while converting
        put("Heresy.temp.opus", b"");
        put("NCS - Song [abc].opus", b"audio");
        put("NCS - Song [abc].webp", b"thumb"); // the song's thumbnail
        put("cover.png", b"art");
        put("Folder.JPG", b"art");
        put("NCS - Song [abc].lrc", b"[00:01]x");
        put("Bakin.lnk", b"lnk");
        put("playa.jpg", b"photo"); // a photo the user saved here
        put("notas.txt", b"");
        std::fs::write(m.join("fotos").join("cover.png"), b"photo").unwrap(); // no songs there
        let mut names: Vec<String> = walk("dir:x", false, &m).iter().map(|v| v["rel"].as_str().unwrap().to_string()).collect();
        names.sort();
        assert_eq!(names, ["Boyeboy - Love.m4a", "Folder.JPG", "NCS - Song [abc].opus", "NCS - Song [abc].webp", "cover.png", "fotos/cover.png", "notas.txt", "playa.jpg"]);
        assert!(is_temp_name("x.temp.m4a") && !is_temp_name("temp.m4a") && !is_temp_name("x.temp.") && !is_temp_name("a.temp.b.c"));
    }

    #[test]
    fn folder_ids_match_python() {
        // python: "dir:" + hashlib.sha1(r"C:\Música".lower().encode()).hexdigest()[:12]
        assert_eq!(folder_id(Path::new(r"C:\Música")), "dir:24d8a230fe3d");
        if cfg!(windows) {
            // str(Path("C:/Música/")) is "C:\Música"
            assert_eq!(folder_id(Path::new("C:/Música/")), "dir:24d8a230fe3d");
        }
    }

    #[test]
    fn kinds_suffixes_and_skips() {
        assert_eq!(kind_of("JPG"), "image");
        assert_eq!(kind_of("opus"), "audio");
        assert_eq!(kind_of("pdf"), "other");
        assert_eq!(suffix("a.tar.gz"), "gz");
        assert_eq!(suffix(".hidden"), "");
        assert_eq!(suffix("noext"), "");
        assert!(skip_file("Tema.f251.webm"));
        assert!(skip_file("Tema.webm.part"));
        assert!(skip_file("x.part-frag12"));
        assert!(skip_file("Desktop.ini"));
        assert!(!skip_file("Tema.final.webm"));
        assert!(!skip_file("f1.mp3"));
        assert!(has_media(&["a.jpg".into(), "b.opus".into()]));
        assert!(has_media(&["Tema.f251.webm.part".into()]));
        assert!(!has_media(&["a.jpg".into()]));
    }

    #[test]
    fn rel_is_posix_and_mtime_is_truncated() {
        let t = tempfile::tempdir().unwrap();
        let f = t.path().join("sub").join("a b.jpg");
        std::fs::create_dir_all(f.parent().unwrap()).unwrap();
        std::fs::write(&f, b"x").unwrap();
        let when = UNIX_EPOCH + std::time::Duration::from_millis(1_767_225_600_750);
        std::fs::File::options().write(true).open(&f).unwrap().set_modified(when).unwrap();
        let items = walk("dir:abc", false, t.path());
        assert_eq!(items.len(), 1);
        assert_eq!(items[0]["id"], "dir:abc|sub/a b.jpg");
        assert_eq!(items[0]["mtime"], 1_767_225_600);
    }
}
