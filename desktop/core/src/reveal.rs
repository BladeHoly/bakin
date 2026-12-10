//! «Mostrar en la carpeta» (music, pictures, downloads, conversions): Explorer on the file's folder
//! with the file selected (QA C1014).
//!
//! It used to start `explorer.exe` with one argument, `/select,<path>`. Rust quotes an argument
//! that has a space as a whole (`"/select,C:\Mi música\x.opus"`), which Explorer doesn't read as
//! `/select`: it opened its default folder (Documents / Quick access) instead of the file's. Now
//! the shell itself is asked (`SHOpenFolderAndSelectItems`, what Explorer's own «Abrir ubicación
//! del archivo» uses: no command line to quote, a reused Explorer window), on a thread of its own;
//! if that fails, Explorer with the command line it expects, written out by hand
//! ([`explorer_command_line`]: `/select,"<path>"`).
//!
//! A test copy (`BAKIN_HOME`) or `BAKIN_DRY_REVEAL=1` never opens anything (another program would
//! take the foreground): it writes what it would have done to `<data>/reveal-dry.jsonl`.

use std::path::{Path, PathBuf};

use serde_json::{json, Value};

/// A test copy's record of every «Mostrar en la carpeta», one JSON per line.
pub const DRY_FILE: &str = "reveal-dry.jsonl";
/// Set to `1`: never open Explorer, write [`DRY_FILE`] instead (a test copy always does).
pub const DRY_ENV: &str = "BAKIN_DRY_REVEAL";

/// Explorer's own limit for a path on its command line.
const MAX_PATH: usize = 260;

pub fn dry() -> bool {
    std::env::var_os("BAKIN_HOME").is_some_and(|v| !v.is_empty()) || std::env::var(DRY_ENV).is_ok_and(|v| v == "1")
}

/// The path as Explorer and the shell read it: without the `\\?\` prefix a canonical path may
/// carry (`\\?\UNC\server\share` → `\\server\share`), with backslashes.
pub fn shell_path(path: &Path) -> String {
    let s = path.to_string_lossy().replace('/', "\\");
    if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{rest}")
    } else if let Some(rest) = s.strip_prefix(r"\\?\") {
        rest.to_string()
    } else {
        s
    }
}

/// Explorer's command line for «select this file»: `/select,"<path>"`, the quotes around the path
/// only (a Windows path never has a `"`), so spaces, commas, accents and any script stay as they
/// are. Passed to Explorer verbatim (`raw_arg`), never through Rust's quoting.
pub fn explorer_command_line(path: &str) -> String {
    format!("/select,\"{path}\"")
}

/// A path Explorer's command line can take: one past [`MAX_PATH`] goes as its short (8.3) form
/// when the volume has one, else as it is (the shell call doesn't need this).
#[cfg(windows)]
fn explorer_path(path: &str) -> String {
    if path.encode_utf16().count() < MAX_PATH {
        return path.to_string();
    }
    use windows::core::HSTRING;
    use windows::Win32::Storage::FileSystem::GetShortPathNameW;
    let long = HSTRING::from(format!(r"\\?\{path}"));
    let mut buf = vec![0u16; 32_768];
    // SAFETY: a NUL-terminated path in, a buffer of its own size out
    let n = unsafe { GetShortPathNameW(&long, Some(&mut buf)) } as usize;
    if n == 0 || n >= buf.len() {
        return path.to_string();
    }
    let short = String::from_utf16_lossy(&buf[..n]);
    shell_path(Path::new(&short))
}

#[cfg(not(windows))]
fn explorer_path(path: &str) -> String {
    let _ = MAX_PATH;
    path.to_string()
}

/// Opens the file's folder with the file selected. Err in the user's words when the file is gone.
/// `data_dir`: where a dry run writes [`DRY_FILE`].
pub fn reveal(path: &Path, data_dir: &Path) -> Result<Value, String> {
    if !path.exists() {
        return Err("Ese archivo ya no está.".into());
    }
    let target = shell_path(path);
    let line = explorer_command_line(&explorer_path(&target));
    if dry() {
        let rec = json!({ "path": target, "how": "SHOpenFolderAndSelectItems", "fallback": ["explorer.exe", line] });
        let f: PathBuf = data_dir.join(DRY_FILE);
        let _ = std::fs::create_dir_all(data_dir);
        use std::io::Write;
        if let Ok(mut fh) = std::fs::OpenOptions::new().create(true).append(true).open(&f) {
            let _ = writeln!(fh, "{rec}");
        }
        return Ok(json!({ "ok": true, "dry": true, "path": target, "command_line": line }));
    }
    // off the window's thread: the shell call is COM and may take a moment with a cold Explorer
    let _ = std::thread::Builder::new().name("bakin-reveal".into()).spawn(move || {
        if !shell_select(&target) {
            spawn_explorer(&line);
        }
    });
    Ok(json!({ "ok": true }))
}

/// The shell's «open the folder, select this item» (a thread with COM of its own); false when it
/// couldn't.
#[cfg(windows)]
fn shell_select(path: &str) -> bool {
    use windows::core::HSTRING;
    use windows::Win32::System::Com::{CoInitializeEx, CoTaskMemFree, CoUninitialize, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE};
    use windows::Win32::UI::Shell::{SHOpenFolderAndSelectItems, SHParseDisplayName};
    // SAFETY: COM initialised on this thread and released before it ends; the item list Windows
    // allocates is freed with CoTaskMemFree after the call that reads it
    unsafe {
        let init = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE);
        let mut pidl = std::ptr::null_mut();
        let ok = SHParseDisplayName(&HSTRING::from(path), None, &mut pidl, 0, None).is_ok()
            && !pidl.is_null()
            && SHOpenFolderAndSelectItems(pidl, None, 0).is_ok();
        if !pidl.is_null() {
            CoTaskMemFree(Some(pidl as *const _));
        }
        if init.is_ok() {
            CoUninitialize();
        }
        ok
    }
}

#[cfg(not(windows))]
fn shell_select(_: &str) -> bool {
    false
}

fn spawn_explorer(line: &str) {
    let mut c = std::process::Command::new("explorer.exe");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.raw_arg(line);
    }
    #[cfg(not(windows))]
    c.arg(line);
    let _ = c.spawn();
}

#[cfg(test)]
mod tests {
    use super::*;

    /// C1014: the command line Explorer gets keeps the path whole, quoted after `/select,`,
    /// whatever it has: spaces, commas, accents, other scripts, emoji, `&`, `;`, parentheses.
    #[test]
    fn explorer_gets_the_path_quoted_after_select() {
        for p in [
            r"C:\Users\user\Music\Bakin\Soda Stereo - De música ligera.opus",
            r"D:\Fotos, 2024\café (1).jpg",
            r"C:\Música\日本語\Ünïcödé 🎵 & co; ok.flac",
            r"\\nas\share\Mis fondos\a b.png",
        ] {
            let line = explorer_command_line(p);
            assert_eq!(line, format!("/select,\"{p}\""));
            assert_eq!(line.matches('"').count(), 2, "{line}");
            assert!(line.starts_with("/select,\""), "the switch itself is never inside the quotes: {line}");
        }
        assert_eq!(shell_path(Path::new(r"\\?\C:\a b\c.mp3")), r"C:\a b\c.mp3");
        assert_eq!(shell_path(Path::new(r"\\?\UNC\nas\share\x.mp3")), r"\\nas\share\x.mp3");
        assert_eq!(shell_path(Path::new("C:/a/b.mp3")), r"C:\a\b.mp3");
    }

    /// C1014: a dry run (a test copy) writes what it would open, for files with awkward names
    /// and a path past Explorer's 260 characters; a missing file says so.
    #[test]
    fn a_dry_run_writes_what_it_would_open() {
        std::env::set_var(DRY_ENV, "1");
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("data");
        let music = dir.path().join("Mi música, 2026").join("Ünïcödé 日本 (live) & más");
        std::fs::create_dir_all(&music).unwrap();
        let mut deep = dir.path().join("largo");
        while deep.to_string_lossy().len() < 280 {
            deep = deep.join("una carpeta con un nombre largo");
        }
        let deep_ok = std::fs::create_dir_all(format!(r"\\?\{}", deep.display())).is_ok();
        let mut files = vec![music.join("tema, uno; dos.opus")];
        if deep_ok {
            files.push(deep.join("fondo.png"));
        }
        for f in &files {
            let at = format!(r"\\?\{}", f.display());
            std::fs::write(&at, b"x").unwrap();
            let r = reveal(Path::new(&at), &data).unwrap();
            assert_eq!(r["dry"], true);
            assert_eq!(r["path"].as_str().unwrap(), f.to_string_lossy());
            let line = r["command_line"].as_str().unwrap();
            assert!(line.starts_with("/select,\"") && line.ends_with('"'), "{line}");
            if f.to_string_lossy().encode_utf16().count() < 260 {
                assert_eq!(line, explorer_command_line(&f.to_string_lossy()));
            }
        }
        let rec: Vec<Value> = std::fs::read_to_string(data.join(DRY_FILE)).unwrap().lines().map(|l| serde_json::from_str(l).unwrap()).collect();
        assert_eq!(rec.len(), files.len());
        assert_eq!(rec[0]["path"].as_str().unwrap(), files[0].to_string_lossy());
        assert_eq!(rec[0]["how"], "SHOpenFolderAndSelectItems");
        assert_eq!(rec[0]["fallback"][0], "explorer.exe");
        assert_eq!(reveal(&music.join("no está.opus"), &data).unwrap_err(), "Ese archivo ya no está.");
    }
}
