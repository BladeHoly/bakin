//! The external tools (`bakin/tools.py`): yt-dlp, ffmpeg (+ffprobe) and Deno, Bakin's own copies
//! in `<data>/tools/<name>/` (downloaded from the projects' official releases, checked against the
//! release's SHA-256) or, when Bakin has none, one found on PATH.
//!
//! Every tool runs in a [`Job`](crate::job::Job) of its own (no window, killed with its tree), with
//! a UTF-8 environment. `PYINSTALLER_RESET_ENVIRONMENT` isn't needed any more: the parent of
//! yt-dlp.exe is Bakin itself, not a frozen Python (RYP §5).
//!
//! Installing and updating are here too ([`install`], over [`crate::net::Fetch`]: Windows' WinHTTP,
//! or saved files in tests and test copies): the release's SHA-256 first, the download hashed as
//! it comes, only the tool's own exe names taken out of a zip (at most 500 MB each, counted), a
//! staging folder swapped in by renames. The state file (`tools/state.json`) is the engine's same.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::job::{Cancel, Job};

/// (name, files installed: the first is the main one, size shown).
pub const TOOLS: [(&str, &[&str], &str); 3] = [
    ("yt-dlp", &["yt-dlp.exe"], "23 MB"),
    ("ffmpeg", &["ffmpeg.exe", "ffprobe.exe"], "200 MB"),
    ("deno", &["deno.exe"], "43 MB"),
];

/// The sums file of each tool's release and the line to look for ("" = the only hash in it).
pub const SUMS_KEY: [(&str, &str); 3] = [("yt-dlp", "yt-dlp.exe"), ("ffmpeg", "ffmpeg-master-latest-win64-gpl.zip"), ("deno", "")];

/// No member of a tool's zip is anywhere near this (ffmpeg.exe is ~130 MB): a bigger one is refused.
pub const MAX_MEMBER: u64 = 500 * 1024 * 1024;

pub fn tools_dir(app_dir: &Path) -> PathBuf {
    app_dir.join("tools")
}

fn main_exe(name: &str) -> &'static str {
    TOOLS.iter().find(|t| t.0 == name).map(|t| t.1[0]).unwrap_or("")
}

pub fn managed_path(app_dir: &Path, name: &str, exe: Option<&str>) -> PathBuf {
    tools_dir(app_dir).join(name).join(exe.unwrap_or(main_exe(name)))
}

/// A test copy's stand-ins (never outside one: `BAKIN_HOME` must be set): `BAKIN_FAKE_YTDLP` is
/// run as yt-dlp (the smoke's fake, `bakin-fake-ytdlp`), so no download ever leaves the PC.
pub fn fake(name: &str) -> Option<PathBuf> {
    std::env::var_os("BAKIN_HOME")?;
    let var = match name {
        "yt-dlp" => "BAKIN_FAKE_YTDLP",
        "ffmpeg" => "BAKIN_FAKE_FFMPEG",
        _ => return None,
    };
    std::env::var_os(var).map(PathBuf::from).filter(|p| p.is_file())
}

/// Bakin's copy first, then PATH.
pub fn find(app_dir: &Path, name: &str, exe: Option<&str>) -> Option<PathBuf> {
    if exe.is_none() {
        if let Some(f) = fake(name) {
            return Some(f);
        }
    }
    let p = managed_path(app_dir, name, exe);
    if p.is_file() {
        return Some(p);
    }
    which(exe.unwrap_or(main_exe(name)))
}

/// `shutil.which` for an `.exe` name.
pub fn which(exe: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path).map(|d| d.join(exe)).find(|p| p.is_file())
}

/// The tools a download needs that aren't anywhere (`tools.missing()`).
pub fn missing(app_dir: &Path, required: &[&str]) -> Vec<String> {
    required.iter().filter(|n| find(app_dir, n, None).is_none()).map(|n| n.to_string()).collect()
}

/// Where each tool is, resolved once per job.
#[derive(Clone, Debug, Default)]
pub struct Tools {
    pub ytdlp: Option<PathBuf>,
    pub ffmpeg: Option<PathBuf>,
    pub ffprobe: Option<PathBuf>,
    pub deno: Option<PathBuf>,
}

impl Tools {
    pub fn find(app_dir: &Path) -> Tools {
        let ffmpeg = find(app_dir, "ffmpeg", None);
        // ffprobe next to the ffmpeg in use (a fake ffmpeg has none: then Bakin's or PATH's)
        let ffprobe = ffmpeg.as_ref().map(|f| f.with_file_name("ffprobe.exe")).filter(|p| p.is_file()).or_else(|| find(app_dir, "ffmpeg", Some("ffprobe.exe")));
        Tools { ytdlp: find(app_dir, "yt-dlp", None), ffmpeg, ffprobe, deno: find(app_dir, "deno", None) }
    }
}

/// A tool's command: UTF-8 in and out, stdin closed.
pub fn command(exe: &Path) -> Command {
    let mut c = Command::new(exe);
    c.env("PYTHONIOENCODING", "utf-8").env("PYTHONUTF8", "1").env_remove("PYINSTALLER_RESET_ENVIRONMENT").stdin(Stdio::null());
    c
}

/// What a finished tool said.
#[derive(Debug, Default)]
pub struct Captured {
    pub code: Option<i32>,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
    pub timed_out: bool,
    pub cancelled: bool,
}

/// Runs a tool to its end in a job of its own; past `timeout` (or when `cancel` is set) its whole
/// tree is ended and what it said so far comes back. Never hangs.
pub fn run_capture(cmd: Command, timeout: Duration, cancel: Option<&Cancel>) -> std::io::Result<Captured> {
    run_capture_with(cmd, timeout, cancel, false)
}

/// [`run_capture`], below normal priority when `low`.
pub fn run_capture_with(mut cmd: Command, timeout: Duration, cancel: Option<&Cancel>, low: bool) -> std::io::Result<Captured> {
    let job = Job::new();
    cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = match &job {
        Some(j) => j.spawn_with(&mut cmd, low)?,
        None => {
            crate::job::guard(&cmd)?;
            cmd.spawn()?
        }
    };
    let mut out = child.stdout.take().expect("piped");
    let mut err = child.stderr.take().expect("piped");
    let t_out = std::thread::spawn(move || {
        let mut v = Vec::new();
        let _ = out.read_to_end(&mut v);
        v
    });
    let t_err = std::thread::spawn(move || {
        let mut v = Vec::new();
        let _ = err.read_to_end(&mut v);
        v
    });
    let until = Instant::now() + timeout;
    let mut cap = Captured::default();
    loop {
        if let Ok(Some(st)) = child.try_wait() {
            cap.code = st.code();
            break;
        }
        let stop = cancel.is_some_and(|c| c.wait(Duration::from_millis(100)));
        if cancel.is_none() {
            std::thread::sleep(Duration::from_millis(50));
        }
        if stop || Instant::now() >= until {
            cap.cancelled = stop;
            cap.timed_out = !stop;
            match &job {
                Some(j) => j.terminate(),
                None => {
                    let _ = child.kill();
                }
            }
            let _ = child.wait();
            break;
        }
    }
    // the job is gone, so are the pipes' other ends: the readers end
    drop(job);
    cap.stdout = t_out.join().unwrap_or_default();
    cap.stderr = t_err.join().unwrap_or_default();
    Ok(cap)
}

/// `run_quick`: a short command's output (stdout and stderr), or None if it failed to start or
/// took longer than `timeout`.
pub fn run_quick(exe: &Path, args: &[&str], timeout: Duration) -> Option<String> {
    let mut c = command(exe);
    c.args(args);
    let cap = run_capture(c, timeout, None).ok()?;
    if cap.timed_out {
        return None;
    }
    let mut s = String::from_utf8_lossy(&cap.stdout).into_owned();
    s.push_str(&String::from_utf8_lossy(&cap.stderr));
    Some(s)
}

fn state_path(app_dir: &Path) -> PathBuf {
    tools_dir(app_dir).join("state.json")
}

fn state(app_dir: &Path) -> serde_json::Map<String, Value> {
    std::fs::read_to_string(state_path(app_dir))
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default()
}

/// "2026.10.22" / "ffmpeg version N-121… Copyright" / "deno 2.5.4 (stable, …)" → the version.
pub fn parse_version(out: &str) -> Option<String> {
    let first = out.trim().lines().next().unwrap_or("").trim();
    let first = first.strip_prefix("ffmpeg version").or_else(|| first.strip_prefix("deno")).map(str::trim_start).unwrap_or(first);
    first.split_whitespace().next().map(str::to_string)
}

/// A tool's version, cached in `tools/state.json` by its path and mtime (running the tools on every
/// status check is slow). `run` asks the tool (tests pass their own).
pub fn version_with(app_dir: &Path, name: &str, refresh: bool, run: &dyn Fn(&Path) -> Option<String>) -> Option<String> {
    let p = find(app_dir, name, None)?;
    let mtime = std::fs::metadata(&p).and_then(|m| m.modified()).ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_nanos()).unwrap_or(0);
    let key = format!("{}|{}", p.display(), mtime);
    let mut st = state(app_dir);
    let cached = st.get(name).cloned().unwrap_or(json!({}));
    if !refresh && cached.get("version_key").and_then(Value::as_str) == Some(key.as_str()) {
        if let Some(v) = cached.get("version").and_then(Value::as_str).filter(|v| !v.is_empty()) {
            return Some(v.to_string());
        }
    }
    let v = parse_version(&run(&p)?)?;
    let entry = st.entry(name.to_string()).or_insert_with(|| json!({}));
    if let Some(o) = entry.as_object_mut() {
        o.insert("version".into(), json!(v));
        o.insert("version_key".into(), json!(key));
    }
    let _ = std::fs::create_dir_all(tools_dir(app_dir));
    let _ = std::fs::write(state_path(app_dir), crate::pyjson::to_string(&Value::Object(st), Some(1)));
    Some(v)
}

pub fn version(app_dir: &Path, name: &str, refresh: bool) -> Option<String> {
    let arg = if name == "ffmpeg" { "-version" } else { "--version" };
    version_with(app_dir, name, refresh, &|p| run_quick(p, &[arg], Duration::from_secs(20)))
}

/// `status()`: each tool, installed where, its version, when it was last checked.
pub fn status(app_dir: &Path) -> Value {
    let st = state(app_dir);
    let mut out = serde_json::Map::new();
    for (name, _, size) in TOOLS {
        let p = find(app_dir, name, None);
        out.insert(
            name.into(),
            json!({
                "installed": p.is_some(),
                "managed": managed_path(app_dir, name, None).is_file(),
                "path": p.as_ref().map(|p| p.display().to_string()),
                "version": if p.is_some() { version(app_dir, name, false) } else { None },
                "size": size,
                "checked_at": st.get(name).and_then(|v| v.get("checked_at")).cloned().unwrap_or(Value::Null),
            }),
        );
    }
    Value::Object(out)
}

/// The SHA-256 a release's checksum file gives for the tool (`_expected_sha`).
pub fn expected_sha(name: &str, sums: &str) -> Result<String, String> {
    let key = SUMS_KEY.iter().find(|k| k.0 == name).map(|k| k.1).unwrap_or("");
    for line in sums.lines() {
        let hex = line
            .split(|c: char| !c.is_ascii_hexdigit())
            .find(|w| w.len() == 64);
        if let Some(h) = hex {
            if key.is_empty() || line.trim().ends_with(key) {
                return Ok(h.to_ascii_lowercase());
            }
        }
    }
    Err(format!("no se encontró el checksum de {name} en su release"))
}

// ------------------------------------------------------------------ installing (`tools.install`)

/// Each tool's official release: the file and its checksums.
pub const URLS: [(&str, &str, &str); 3] = [
    ("yt-dlp", "https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp.exe", "https://github.com/yt-dlp/yt-dlp/releases/latest/download/SHA2-256SUMS"),
    (
        "ffmpeg",
        "https://github.com/yt-dlp/FFmpeg-Builds/releases/download/latest/ffmpeg-master-latest-win64-gpl.zip",
        "https://github.com/yt-dlp/FFmpeg-Builds/releases/download/latest/checksums.sha256",
    ),
    (
        "deno",
        "https://github.com/denoland/deno/releases/latest/download/deno-x86_64-pc-windows-msvc.zip",
        "https://github.com/denoland/deno/releases/latest/download/deno-x86_64-pc-windows-msvc.zip.sha256sum",
    ),
];

fn urls(name: &str) -> Result<(&'static str, &'static str), String> {
    URLS.iter().find(|u| u.0 == name).map(|u| (u.1, u.2)).ok_or_else(|| format!("herramienta desconocida: {name}"))
}

fn files(name: &str) -> &'static [&'static str] {
    TOOLS.iter().find(|t| t.0 == name).map(|t| t.1).unwrap_or(&[])
}

/// The release's SHA-256 for the tool, asked now.
pub fn latest_sha(name: &str, fetch: &dyn crate::net::Fetch) -> Result<String, String> {
    let (_, sums) = urls(name)?;
    let text = fetch.get_bytes(sums, 1024 * 1024)?;
    expected_sha(name, &String::from_utf8_lossy(&text))
}

/// True/False against the latest release; None if Bakin doesn't manage it (`update_available`).
pub fn update_available(app_dir: &Path, name: &str, fetch: &dyn crate::net::Fetch) -> Result<Option<bool>, String> {
    let have = state(app_dir).get(name).and_then(|v| v.get("sha256")).and_then(Value::as_str).map(str::to_string);
    match have {
        Some(sha) if managed_path(app_dir, name, None).is_file() => Ok(Some(latest_sha(name, fetch)? != sha)),
        _ => Ok(None),
    }
}

fn now_iso() -> String {
    chrono::Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string()
}

/// `mark_checked`: the tool was compared with its release now.
pub fn mark_checked(app_dir: &Path, name: &str) {
    let mut st = state(app_dir);
    let e = st.entry(name.to_string()).or_insert_with(|| json!({}));
    if let Some(o) = e.as_object_mut() {
        o.insert("checked_at".into(), json!(now_iso()));
    }
    save_state(app_dir, st);
}

fn save_state(app_dir: &Path, st: serde_json::Map<String, Value>) {
    let _ = std::fs::create_dir_all(tools_dir(app_dir));
    let _ = crate::write_text_atomic(&state_path(app_dir), &crate::pyjson::to_string(&Value::Object(st), Some(1)));
}

/// The member of a tool's zip that is `exe`: only that name (any folder above it, nothing like
/// `..` anywhere), never a path of the zip's own choosing.
pub fn member_for(names: &[String], exe: &str) -> Option<usize> {
    let exe = exe.to_ascii_lowercase();
    names.iter().position(|m| {
        let l = m.replace('\\', "/").to_ascii_lowercase();
        let parts: Vec<&str> = l.split('/').collect();
        !parts.iter().any(|p| *p == "..") && !l.starts_with('/') && !l.contains(':') && parts.last() == Some(&exe.as_str())
    })
}

/// Installs (or updates) a tool from its official release: the checksum first, the file streamed
/// to a temporary one in `tools/` while it's hashed, compared, the exes taken from it (only their
/// names, each at most `max_member` bytes, counted as they come out) into a staging folder, and
/// that folder swapped in with renames (the old one as `<name>.old` until the new one is in).
/// Nothing of a failed or cancelled install is left. The tool's version comes back.
pub fn install_with(app_dir: &Path, name: &str, fetch: &dyn crate::net::Fetch, progress: &dyn Fn(u64, Option<u64>), cancel: Option<&Cancel>, max_member: u64) -> Result<String, String> {
    use sha2::Digest;
    use std::io::Write;
    let (url, _) = urls(name)?;
    let dir = tools_dir(app_dir);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let expected = latest_sha(name, fetch)?;
    let mut tmp = tempfile::Builder::new().prefix(&format!("{name}-")).suffix(".download").tempfile_in(&dir).map_err(|e| e.to_string())?;
    let mut h = sha2::Sha256::new();
    let mut done: u64 = 0;
    // the download itself has a cap (B5, QA C593): an endless or huge answer can't fill the disk
    // before the checksum says no (1 GB with the usual member cap)
    let max_download = max_member.saturating_mul(2).max(1 << 20);
    fetch.get(url, &mut |chunk, total| {
        if cancel.is_some_and(|c| c.is_set()) {
            return Err("cancelado".into());
        }
        if done + chunk.len() as u64 > max_download || total.is_some_and(|t| t > max_download) {
            return Err(format!("la descarga de {name} es demasiado grande; no se instaló"));
        }
        tmp.write_all(chunk).map_err(|e| e.to_string())?;
        h.update(chunk);
        done += chunk.len() as u64;
        progress(done, total);
        Ok(())
    })?;
    tmp.flush().map_err(|e| e.to_string())?;
    let got: String = h.finalize().iter().map(|b| format!("{b:02x}")).collect();
    if got != expected {
        return Err(format!("el archivo descargado de {name} no coincide con su checksum oficial; no se instaló"));
    }
    let staging = tempfile::Builder::new().prefix(&format!("{name}-")).tempdir_in(&dir).map_err(|e| e.to_string())?;
    if url.ends_with(".zip") {
        let f = std::fs::File::open(tmp.path()).map_err(|e| e.to_string())?;
        let mut z = zip::ZipArchive::new(f).map_err(|_| format!("el paquete de {name} está dañado; no se instaló"))?;
        let names: Vec<String> = (0..z.len()).map(|i| z.by_index_raw(i).ok().and_then(|m| m.name().ok().map(|n| n.into_owned())).unwrap_or_default()).collect();
        for exe in files(name) {
            let i = member_for(&names, exe).ok_or_else(|| format!("{exe} no está en el paquete de {name}"))?;
            let mut m = z.by_index(i).map_err(|e| e.to_string())?;
            if m.size() > max_member {
                return Err(format!("{exe} es demasiado grande; no se instaló"));
            }
            let mut out = std::fs::File::create(staging.path().join(exe)).map_err(|e| e.to_string())?;
            let mut buf = vec![0u8; 1 << 20];
            let mut n: u64 = 0;
            loop {
                let r = m.read(&mut buf).map_err(|_| format!("el paquete de {name} está dañado; no se instaló"))?;
                if r == 0 {
                    break;
                }
                n += r as u64;
                if n > max_member {
                    return Err(format!("{exe} es demasiado grande; no se instaló"));
                }
                out.write_all(&buf[..r]).map_err(|e| e.to_string())?;
            }
        }
    } else {
        std::fs::copy(tmp.path(), staging.path().join(files(name)[0])).map_err(|e| e.to_string())?;
    }
    drop(tmp);
    let dest = dir.join(name);
    let old = dir.join(format!("{name}.old"));
    let _ = std::fs::remove_dir_all(&old);
    if dest.exists() {
        std::fs::rename(&dest, &old).map_err(|_| format!("{name} está en uso; ciérralo y vuelve a intentar"))?;
    }
    let staged = staging.keep();
    if let Err(e) = std::fs::rename(&staged, &dest) {
        // put the old one back: never without a tool that was there
        let _ = std::fs::remove_dir_all(&staged);
        if old.exists() {
            let _ = std::fs::rename(&old, &dest);
        }
        return Err(e.to_string());
    }
    let _ = std::fs::remove_dir_all(&old);
    let mut st = state(app_dir);
    st.insert(name.into(), json!({"sha256": expected, "installed_at": now_iso(), "checked_at": now_iso()}));
    save_state(app_dir, st);
    Ok(version(app_dir, name, true).unwrap_or_else(|| "?".into()))
}

/// [`install_with`] with the 500 MB cap per member.
pub fn install(app_dir: &Path, name: &str, fetch: &dyn crate::net::Fetch, progress: &dyn Fn(u64, Option<u64>), cancel: Option<&Cancel>) -> Result<String, String> {
    install_with(app_dir, name, fetch, progress, cancel, MAX_MEMBER)
}

/// Leftovers of an install that didn't end (Bakin closed mid-way): temporary files and staging
/// folders in `tools/`, and a `.old` whose new copy is in place.
pub fn sweep(app_dir: &Path) {
    let dir = tools_dir(app_dir);
    let Ok(rd) = std::fs::read_dir(&dir) else { return };
    for e in rd.flatten() {
        let n = e.file_name().to_string_lossy().into_owned();
        let p = e.path();
        if n.ends_with(".download") {
            let _ = std::fs::remove_file(&p);
        } else if let Some(base) = n.strip_suffix(".old") {
            if dir.join(base).is_dir() {
                let _ = std::fs::remove_dir_all(&p);
            } else {
                let _ = std::fs::rename(&p, dir.join(base));
            }
        } else if p.is_dir() && TOOLS.iter().any(|t| n.starts_with(&format!("{}-", t.0))) {
            let _ = std::fs::remove_dir_all(&p);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tools_checksum_lookup() {
        // test_mediadl.py::test_tools_checksum_lookup
        let sums = format!("{}  yt-dlp_linux\n{}  yt-dlp.exe\n", "aa".repeat(32), "bb".repeat(32));
        assert_eq!(expected_sha("yt-dlp", &sums).unwrap(), "bb".repeat(32));
        let ps = format!("\nAlgorithm : SHA256\nHash      : {}\n", "CC".repeat(32));
        assert_eq!(expected_sha("deno", &ps).unwrap(), "cc".repeat(32));
        assert!(expected_sha("yt-dlp", "nothing here").is_err());
    }

    #[test]
    fn versions_are_parsed_and_cached() {
        // test_mediadl.py::test_tool_versions_are_cached
        let t = tempfile::tempdir().unwrap();
        let exe = managed_path(t.path(), "yt-dlp", None);
        std::fs::create_dir_all(exe.parent().unwrap()).unwrap();
        std::fs::write(&exe, b"x").unwrap();
        let calls = std::cell::Cell::new(0);
        let run = |_: &Path| {
            calls.set(calls.get() + 1);
            Some("2026.10.26\n".to_string())
        };
        if fake("yt-dlp").is_none() {
            assert_eq!(version_with(t.path(), "yt-dlp", false, &run).as_deref(), Some("2026.10.26"));
            assert_eq!(version_with(t.path(), "yt-dlp", false, &run).as_deref(), Some("2026.10.26"));
            assert_eq!(calls.get(), 1);
            assert!(version_with(t.path(), "yt-dlp", true, &run).is_some());
            assert_eq!(calls.get(), 2);
        }
        assert_eq!(parse_version("ffmpeg version N-121 Copyright").as_deref(), Some("N-121"));
        assert_eq!(parse_version("deno 2.5.4 (stable, release)").as_deref(), Some("2.5.4"));
        assert_eq!(parse_version("  "), None);
    }

    #[test]
    fn run_quick_never_hangs_and_kills_the_whole_tree() {
        // test_mediadl.py::test_run_quick_never_hangs_and_kills_the_whole_tree
        let cmd = which("cmd.exe").unwrap_or_else(|| PathBuf::from(r"C:\Windows\System32\cmd.exe"));
        let t = Instant::now();
        assert!(run_quick(&cmd, &["/c", "ping -n 30 127.0.0.1 >nul & echo late"], Duration::from_secs(1)).is_none());
        assert!(t.elapsed() < Duration::from_secs(10));
        assert!(run_quick(&cmd, &["/c", "echo hola"], Duration::from_secs(20)).unwrap().contains("hola"));
    }

    #[test]
    fn the_environment_is_utf8_and_not_pyinstallers() {
        // test_mediadl.py::test_tools_get_a_clean_pyinstaller_environment, inverted on purpose:
        // the parent is Bakin now, so nothing of PyInstaller's leaks into yt-dlp
        let c = command(Path::new("x.exe"));
        let envs: Vec<_> = c.get_envs().map(|(k, v)| (k.to_string_lossy().into_owned(), v.map(|v| v.to_string_lossy().into_owned()))).collect();
        assert!(envs.contains(&("PYTHONIOENCODING".into(), Some("utf-8".into()))));
        assert!(envs.contains(&("PYINSTALLER_RESET_ENVIRONMENT".into(), None)));
    }
}
