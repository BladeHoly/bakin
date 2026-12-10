//! Links from outside the window, on the native binary (PLAN-1.0 D7, PAR §24): nothing is queued
//! without the user's click (PAR §28.36) — every link opens «Descargar» on «Un enlace».
//!
//! * **One Bakin** (Zed's pattern): a named mutex per data folder; a second `bakin` hands its
//!   `bakin://download?url=…` to the first over a named pipe and exits. Test copies (`BAKIN_HOME`)
//!   have their own name, so they never meet the user's Bakin.
//! * **`bakin://`**: `HKCU\Software\Classes\bakin` is the installer's (β). Here only what a link
//!   says is read; the registration is written as a file in a test copy and never to the registry
//!   from this branch (the user's installed Bakin owns that key until 1.0).
//! * **The clipboard**, opt-in (`bakin.clipboard`): `AddClipboardFormatListener` on a message-only
//!   window (no polling); only a lone http(s) link of ≤ 2048 characters counts; nothing is kept.
//! * **The extension's cookies** (`--` the browser's native messaging): see [`nmhost`].

use std::io::{Read, Write};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

/// A copied text when it's one http(s) link and nothing else (trimmed).
pub fn single_link(text: &str) -> Option<&str> {
    let t = text.trim();
    let one = (t.starts_with("http://") || t.starts_with("https://")) && t.len() < 2048 && !t.chars().any(char::is_whitespace);
    one.then_some(t)
}

fn unhex(b: u8) -> Option<u8> {
    (b as char).to_digit(16).map(|d| d as u8)
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let (Some(h), Some(l)) = (unhex(b[i + 1]), unhex(b[i + 2])) {
                out.push(h * 16 + l);
                i += 3;
                continue;
            }
        }
        out.push(b[i]); // «+» stays: the links Bakin makes encode it
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// What a `bakin://` link asks: the http(s) link of `bakin://download?url=…`, or `"cookies"` for
/// `bakin://cookies` (the extension handed them over). Anything else: None.
pub fn parse(link: &str) -> Option<String> {
    let rest = link.trim().strip_prefix("bakin://")?;
    let (what, query) = rest.split_once('?').unwrap_or((rest, ""));
    match what.trim_end_matches('/') {
        "cookies" => Some("cookies".into()),
        "download" => {
            let url = query.split('&').find_map(|kv| kv.strip_prefix("url=")).map(percent_decode)?;
            single_link(&url).map(str::to_string)
        }
        _ => None,
    }
}

/// The links among a start's arguments.
pub fn from_args(args: &[String]) -> Vec<String> {
    args.iter().skip(1).filter(|a| a.starts_with("bakin://")).cloned().collect()
}

/// The arguments Bakin acts on (B5, QA C581). Windows hands a `bakin://` link to
/// `"bakin.exe" "%1"` without escaping it, so a link with a quote in it (from a document or an app
/// that doesn't encode it) can smuggle flags in: `bakin://x" --forget-data`. A start that carries a
/// link is a link start and nothing else: every other argument goes.
pub fn launch_args(args: Vec<String>) -> Vec<String> {
    let is_link = |a: &String| a.trim_start_matches('"').get(..8).is_some_and(|p| p.eq_ignore_ascii_case("bakin://"));
    if !args.iter().skip(1).any(is_link) {
        return args;
    }
    args.iter().take(1).cloned().chain(args.iter().skip(1).filter(|a| is_link(a)).map(|a| a.trim_matches('"').to_string())).collect()
}

/// What a second launch with no link hands the first: «show yourself» (R14).
pub const SHOW: &str = "bakin://show";

/// The name of this data folder's single instance (mutex and pipe).
pub fn instance_name(data_dir: &Path) -> String {
    let key = data_dir.display().to_string().to_lowercase();
    let h = sha1_smol::Sha1::from(key.as_bytes()).digest().to_string();
    format!("bakin-native-{}", &h[..12])
}

/// Being the only Bakin for this data folder. Hold it while Bakin runs.
pub struct Instance {
    #[cfg(windows)]
    _mutex: windows::Win32::Foundation::HANDLE,
}

// SAFETY: a mutex handle is a kernel handle, usable from any thread; never closed but at exit.
unsafe impl Send for Instance {}

/// The first Bakin: Some (it serves the pipe). Another one runs: None, after handing it `links`.
#[cfg(windows)]
pub fn claim(data_dir: &Path, links: &[String], on_link: impl Fn(String) + Send + 'static) -> Option<Instance> {
    use windows::core::HSTRING;
    use windows::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS};
    use windows::Win32::System::Threading::CreateMutexW;
    let name = instance_name(data_dir);
    // SAFETY: plain call; the handle lives as long as Bakin.
    let m = unsafe { CreateMutexW(None, false, &HSTRING::from(format!("Local\\{name}"))) }.ok()?;
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        for l in links {
            let _ = send(&name, l);
        }
        if links.is_empty() {
            let _ = send(&name, SHOW);
        }
        return None;
    }
    let pipe = format!(r"\\.\pipe\{name}");
    std::thread::Builder::new().name("bakin-links".into()).spawn(move || serve(&pipe, on_link)).ok();
    Some(Instance { _mutex: m })
}

#[cfg(not(windows))]
pub fn claim(_data_dir: &Path, _links: &[String], _on_link: impl Fn(String) + Send + 'static) -> Option<Instance> {
    Some(Instance {})
}

/// Hands one link to the running Bakin.
fn send(name: &str, link: &str) -> std::io::Result<()> {
    let mut o = std::fs::OpenOptions::new();
    o.write(true);
    // the pipe's server may only identify us, never act as us (a squatter can't borrow our token)
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        o.security_qos_flags(SECURITY_IDENTIFICATION);
    }
    let mut f = o.open(format!(r"\\.\pipe\{name}"))?;
    #[cfg(windows)]
    let_it_come_forward(&f);
    f.write_all(link.as_bytes())?;
    f.write_all(b"\n")
}

/// This launch was the user's (a click on a toast, the Start menu, a `bakin://` link): Windows gave
/// *it* the right to come to the front. It passes that right to the running Bakin it hands the
/// link to (the pipe's server process), so that one can show its window in front instead of
/// flashing in the taskbar. Nothing in a test copy: those never take the foreground (R40).
#[cfg(windows)]
fn let_it_come_forward(pipe: &std::fs::File) {
    use std::os::windows::io::AsRawHandle;
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::System::Pipes::GetNamedPipeServerProcessId;
    use windows::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow;
    if bakin_core::hotkeys::is_test_copy() {
        return;
    }
    let mut pid = 0u32;
    // SAFETY: the pipe's own handle, alive for the call; a pid out
    unsafe {
        if GetNamedPipeServerProcessId(HANDLE(pipe.as_raw_handle()), &mut pid).is_ok() && pid != 0 {
            let _ = AllowSetForegroundWindow(pid);
        }
    }
}

/// `SECURITY_IDENTIFICATION` (SecurityIdentification << 16) for `security_qos_flags`.
#[cfg(windows)]
const SECURITY_IDENTIFICATION: u32 = 1 << 16;

/// The pipe's server: one link per connection, one line each (≤ 4 KB).
#[cfg(windows)]
fn serve(pipe: &str, on_link: impl Fn(String)) {
    use std::os::windows::io::FromRawHandle;
    use windows::core::HSTRING;
    use windows::Win32::Storage::FileSystem::{FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_INBOUND};
    use windows::Win32::System::Pipes::{ConnectNamedPipe, CreateNamedPipeW, PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_WAIT};
    loop {
        // SAFETY: a new pipe instance; its handle goes to a File that closes it.
        // FIRST_PIPE_INSTANCE (B5, QA C582): a pipe of this name made by someone else (the previous
        // instance of ours is closed by now) is never joined; links then stop instead of going to it
        let h = unsafe { CreateNamedPipeW(&HSTRING::from(pipe), PIPE_ACCESS_INBOUND | FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS, 1, 0, 4096, 0, None) };
        if h.is_invalid() {
            tracing::warn!("links: the pipe is taken by another process; links from other launches won't arrive");
            return;
        }
        // SAFETY: the handle is ours; ConnectNamedPipe waits for the other Bakin.
        let _ = unsafe { ConnectNamedPipe(h, None) };
        let mut f = unsafe { std::fs::File::from_raw_handle(h.0) };
        let mut buf = Vec::new();
        let _ = (&mut f).take(4096).read_to_end(&mut buf);
        for line in String::from_utf8_lossy(&buf).lines() {
            if line.starts_with("bakin://") {
                on_link(line.to_string());
            }
        }
    }
}

// ------------------------------------------------------------------ the clipboard

/// On while `bakin.clipboard` is «on».
pub static CLIPBOARD_ON: AtomicBool = AtomicBool::new(false);

/// Watches the clipboard (`AddClipboardFormatListener` on a message-only window of its own
/// thread): a lone link copied while it's on goes to `on_link`. Nothing else is read or kept.
#[cfg(windows)]
pub fn watch_clipboard(on_link: Arc<dyn Fn(String) + Send + Sync>) {
    std::thread::Builder::new()
        .name("bakin-clipboard".into())
        .spawn(move || unsafe {
            use windows::core::w;
            use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
            use windows::Win32::System::DataExchange::AddClipboardFormatListener;
            use windows::Win32::UI::WindowsAndMessaging::{CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, RegisterClassW, HWND_MESSAGE, MSG, WINDOW_EX_STYLE, WINDOW_STYLE, WM_CLIPBOARDUPDATE, WNDCLASSW};
            thread_local!(static ON: std::cell::RefCell<Option<Arc<dyn Fn(String) + Send + Sync>>> = const { std::cell::RefCell::new(None) });
            ON.with(|o| *o.borrow_mut() = Some(on_link));
            unsafe extern "system" fn proc(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
                if msg == WM_CLIPBOARDUPDATE && CLIPBOARD_ON.load(Ordering::Relaxed) {
                    if let Some(t) = clipboard_text().as_deref().and_then(single_link).map(str::to_string) {
                        ON.with(|o| {
                            if let Some(f) = o.borrow().as_ref() {
                                f(t)
                            }
                        });
                    }
                    return LRESULT(0);
                }
                unsafe { DefWindowProcW(h, msg, w, l) }
            }
            let class = WNDCLASSW { lpfnWndProc: Some(proc), lpszClassName: w!("BakinClipboard"), ..Default::default() };
            RegisterClassW(&class);
            let Ok(hwnd) = CreateWindowExW(WINDOW_EX_STYLE(0), w!("BakinClipboard"), w!(""), WINDOW_STYLE(0), 0, 0, 0, 0, Some(HWND_MESSAGE), None, None, None) else { return };
            let _ = AddClipboardFormatListener(hwnd);
            let mut msg = MSG::default();
            while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                DispatchMessageW(&msg);
            }
        })
        .ok();
}

#[cfg(not(windows))]
pub fn watch_clipboard(_on_link: Arc<dyn Fn(String) + Send + Sync>) {}

#[cfg(windows)]
fn clipboard_text() -> Option<String> {
    use windows::Win32::Foundation::{HANDLE, HGLOBAL};
    use windows::Win32::System::DataExchange::{CloseClipboard, GetClipboardData, OpenClipboard};
    use windows::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
    const CF_UNICODETEXT: u32 = 13;
    // SAFETY: the clipboard is opened, read through a locked global handle within its size
    // (GlobalSize: another program's text need not end in a NUL, B5 QA C591), then unlocked and closed.
    unsafe {
        OpenClipboard(None).ok()?;
        let mut out = None;
        if let Ok(HANDLE(h)) = GetClipboardData(CF_UNICODETEXT) {
            let g = HGLOBAL(h);
            let p = GlobalLock(g) as *const u16;
            if !p.is_null() {
                let units = (GlobalSize(g) / 2).min(4096);
                out = wide_until_nul(std::slice::from_raw_parts(p, units));
                let _ = GlobalUnlock(g);
            }
        }
        let _ = CloseClipboard();
        out
    }
}

/// The text before the first NUL of `buf`, or None when there is none inside it (never read on).
pub fn wide_until_nul(buf: &[u16]) -> Option<String> {
    buf.iter().position(|&c| c == 0).map(|n| String::from_utf16_lossy(&buf[..n]))
}

// ------------------------------------------------------------------ the extension

/// The browser extension hands Bakin the YouTube cookies over native messaging (the browser starts
/// Bakin with the extension's origin as its argument): only the YouTube and Google lines are kept,
/// encrypted in the vault as `cookies-incoming` (`bakin_core::vault`, the engine's own blob); the
/// window takes them with `cookies_take_incoming`. Never logged or shown.
pub mod nmhost {
    use std::io::{Read, Write};

    pub const HOST: &str = "dev.bakin.cookies";
    const CHROMIUM_ORIGIN: &str = "chrome-extension://mekgdfenkaoklmelenfjnjkghahpnbhp/";
    const FIREFOX_ID: &str = "bakin@bladeholy";
    const MAX_MESSAGE: u32 = 1 << 20;

    /// Bakin started by a browser to talk to the extension (not by the user).
    pub fn is_invocation(args: &[String]) -> bool {
        // only the extension the manifests allow (B5, QA C583): any other origin is a plain start
        args.iter().skip(1).any(|a| a == CHROMIUM_ORIGIN || a == FIREFOX_ID)
    }

    /// The manifest the browsers read (written by the installer in β; here for its test).
    pub fn manifest(exe: &str, firefox: bool) -> serde_json::Value {
        let mut m = serde_json::json!({"name": HOST, "description": "Bakin: cookies de YouTube desde la extensión", "path": exe, "type": "stdio"});
        if firefox {
            m["allowed_extensions"] = serde_json::json!([FIREFOX_ID]);
        } else {
            m["allowed_origins"] = serde_json::json!([CHROMIUM_ORIGIN]);
        }
        m
    }

    /// The exchange: one message in, one answer out; the exit code.
    pub fn run(data_dir: &std::path::Path) -> i32 {
        let reply = match read(&mut std::io::stdin().lock()).and_then(|m| take(data_dir, &m)) {
            Ok(n) => serde_json::json!({ "ok": true, "count": n }),
            Err(e) => serde_json::json!({ "ok": false, "error": e }),
        };
        write(&mut std::io::stdout().lock(), &reply).map(|_| 0).unwrap_or(1)
    }

    pub fn read(r: &mut impl Read) -> Result<serde_json::Value, String> {
        let mut len = [0u8; 4];
        r.read_exact(&mut len).map_err(|_| "sin mensaje".to_string())?;
        let len = u32::from_le_bytes(len);
        if len == 0 || len > MAX_MESSAGE {
            return Err("mensaje demasiado grande".into());
        }
        let mut buf = vec![0u8; len as usize];
        r.read_exact(&mut buf).map_err(|_| "mensaje incompleto".to_string())?;
        serde_json::from_slice(&buf).map_err(|_| "mensaje inválido".to_string())
    }

    pub fn write(w: &mut impl Write, v: &serde_json::Value) -> std::io::Result<()> {
        let body = v.to_string();
        w.write_all(&(body.len() as u32).to_le_bytes())?;
        w.write_all(body.as_bytes())?;
        w.flush()
    }

    /// The cookies.txt lines for youtube.com and google.com only, the header, how many, and
    /// whether a signed-in session is among them.
    pub fn youtube_only(text: &str) -> (String, usize, bool) {
        const SESSION: [&str; 6] = ["SID", "SAPISID", "__Secure-1PSID", "__Secure-3PSID", "LOGIN_INFO", "SSID"];
        let mut out = String::from("# Netscape HTTP Cookie File\n");
        let (mut n, mut session) = (0, false);
        for line in text.lines() {
            let bare = line.strip_prefix("#HttpOnly_").unwrap_or(line);
            if bare.starts_with('#') || bare.trim().is_empty() {
                continue;
            }
            let parts: Vec<&str> = bare.split('\t').collect();
            if parts.len() < 7 {
                continue;
            }
            let domain = parts[0].trim_start_matches('.').to_ascii_lowercase();
            if !["youtube.com", "google.com"].iter().any(|d| domain == *d || domain.ends_with(&format!(".{d}"))) {
                continue;
            }
            session |= SESSION.contains(&parts[5]);
            n += 1;
            out.push_str(line);
            out.push('\n');
        }
        (out, n, session)
    }

    /// Where each browser looks for the host (HKCU), and which manifest it reads.
    pub const KEYS: [(&str, bool); 5] = [
        (r"Software\Google\Chrome\NativeMessagingHosts", false),
        (r"Software\BraveSoftware\Brave-Browser\NativeMessagingHosts", false),
        (r"Software\Microsoft\Edge\NativeMessagingHosts", false),
        (r"Software\Chromium\NativeMessagingHosts", false),
        (r"Software\Mozilla\NativeMessagingHosts", true),
    ];

    /// Introduces this Bakin to the browsers: the two manifests and, only when `real` (the
    /// installed Bakin, never a test copy), the HKCU keys pointing at them. The installed Bakin
    /// keeps its manifests next to its exe (`<install>\native-host\`, where the installer writes
    /// them too and the uninstaller removes them: the data folder isn't touched); anything else
    /// writes them in `<data>/native-host/`, and a test copy adds `registered.json` with the keys
    /// it would have written.
    pub fn register(data_dir: &std::path::Path, exe: &std::path::Path, real: bool) -> Result<serde_json::Value, String> {
        let real = real && !bakin_core::hotkeys::is_test_copy();
        let dir = match exe.parent() {
            Some(install) if real => install.join("native-host"),
            _ => data_dir.join("native-host"),
        };
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let exe_s = exe.display().to_string();
        let chromium = dir.join("chromium.json");
        let firefox = dir.join("firefox.json");
        for (file, ff) in [(&chromium, false), (&firefox, true)] {
            std::fs::write(file, serde_json::to_vec_pretty(&manifest(&exe_s, ff)).unwrap()).map_err(|e| e.to_string())?;
        }
        let keys: Vec<serde_json::Value> = KEYS
            .iter()
            .map(|(k, ff)| serde_json::json!({ "key": format!(r"HKCU\{k}\{HOST}"), "manifest": if *ff { &firefox } else { &chromium } }))
            .collect();
        if real {
            #[cfg(windows)]
            for (k, ff) in KEYS {
                write_default(&format!(r"{k}\{HOST}"), &(if ff { &firefox } else { &chromium }).display().to_string())?;
            }
        } else {
            let fake = serde_json::json!({ "exe": exe_s, "keys": keys });
            std::fs::write(dir.join("registered.json"), serde_json::to_vec_pretty(&fake).unwrap()).map_err(|e| e.to_string())?;
        }
        Ok(serde_json::json!({ "real": real, "keys": keys }))
    }

    /// The exe a manifest starts. The installer writes it relative to the manifest («..\bakin.exe»:
    /// the browsers allow it on Windows, and it needs no escaping for a user name with accents);
    /// Bakin itself writes it whole.
    pub fn manifest_exe(m: &std::path::Path) -> Option<String> {
        let v: serde_json::Value = serde_json::from_slice(&std::fs::read(m).ok()?).ok()?;
        let p = std::path::PathBuf::from(v.get("path")?.as_str()?);
        let p = if p.is_relative() { m.parent()?.join(p) } else { p };
        Some(std::fs::canonicalize(&p).map(|c| c.display().to_string().trim_start_matches(r"\\?\").to_string()).unwrap_or_else(|_| p.display().to_string()))
    }

    /// Which Bakin the browsers would start for the extension: `ok` (this one), `other` (another
    /// exe, with its path), `none`. Reads the keys (never writes); a test copy reads its fake.
    pub fn status(data_dir: &std::path::Path, exe: &std::path::Path) -> serde_json::Value {
        let found: Option<String> = if bakin_core::hotkeys::is_test_copy() {
            std::fs::read(data_dir.join("native-host").join("registered.json")).ok().and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok()).and_then(|v| v.get("exe")?.as_str().map(str::to_string))
        } else {
            KEYS.iter().find_map(|(k, _)| read_default(&format!(r"{k}\{HOST}")).and_then(|m| manifest_exe(std::path::Path::new(&m))))
        };
        let same = |p: &str| std::path::Path::new(p).eq(exe) || p.eq_ignore_ascii_case(&exe.display().to_string());
        match found {
            Some(p) if same(&p) => serde_json::json!({ "state": "ok" }),
            Some(p) => serde_json::json!({ "state": "other", "path": p }),
            None => serde_json::json!({ "state": "none" }),
        }
    }

    #[cfg(windows)]
    fn write_default(key: &str, value: &str) -> Result<(), String> {
        use windows::core::HSTRING;
        use windows::Win32::System::Registry::{RegCloseKey, RegCreateKeyExW, RegSetValueExW, HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE, REG_OPTION_NON_VOLATILE, REG_SZ};
        let wide: Vec<u16> = value.encode_utf16().chain(std::iter::once(0)).collect();
        // SAFETY: a key of the user's own hive, closed right after
        unsafe {
            let mut h = HKEY::default();
            RegCreateKeyExW(HKEY_CURRENT_USER, &HSTRING::from(key), None, None, REG_OPTION_NON_VOLATILE, KEY_SET_VALUE, None, &mut h, None).ok().map_err(|e| e.to_string())?;
            let bytes = std::slice::from_raw_parts(wide.as_ptr() as *const u8, wide.len() * 2);
            let r = RegSetValueExW(h, None, None, REG_SZ, Some(bytes)).ok().map_err(|e| e.to_string());
            let _ = RegCloseKey(h);
            r
        }
    }

    fn read_default(key: &str) -> Option<String> {
        #[cfg(windows)]
        {
            use windows::core::HSTRING;
            use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_SZ};
            let mut buf = vec![0u16; 1024];
            let mut len = (buf.len() * 2) as u32;
            // SAFETY: a read into our own buffer
            let r = unsafe { RegGetValueW(HKEY_CURRENT_USER, &HSTRING::from(key), None, RRF_RT_REG_SZ, None, Some(buf.as_mut_ptr() as *mut _), Some(&mut len)) };
            if r.is_err() {
                return None;
            }
            let n = (len as usize / 2).saturating_sub(1);
            return Some(String::from_utf16_lossy(&buf[..n]));
        }
        #[allow(unreachable_code)]
        {
            let _ = key;
            None
        }
    }

    pub fn take(data_dir: &std::path::Path, msg: &serde_json::Value) -> Result<usize, String> {
        let text = msg.get("cookies").and_then(|c| c.as_str()).ok_or("sin cookies")?;
        let (kept, count, session) = youtube_only(text);
        if !session {
            return Err("No hay una sesión de YouTube en este navegador: inicia sesión en youtube.com y vuelve a probar.".into());
        }
        bakin_core::vault::put(data_dir, bakin_core::mediadl::cookies::INCOMING, kept.as_bytes()).map_err(|e| e.to_string())?;
        Ok(count)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_lone_web_link_counts() {
        assert_eq!(single_link("  https://youtu.be/abc?t=1 \r\n"), Some("https://youtu.be/abc?t=1"));
        assert_eq!(single_link("mira esto https://youtu.be/abc"), None);
        assert_eq!(single_link("ftp://example.com/x"), None);
        assert_eq!(single_link(&format!("https://example.com/{}", "a".repeat(2048))), None);
    }

    #[test]
    fn bakin_links_say_what_they_ask() {
        assert_eq!(parse("bakin://download?url=https%3A%2F%2Fyoutu.be%2Fx").as_deref(), Some("https://youtu.be/x"));
        assert_eq!(parse("bakin://download/?url=https%3A%2F%2Fx.com%2Fa%3Fb%3D1%26c%3Dd").as_deref(), Some("https://x.com/a?b=1&c=d"));
        assert_eq!(parse("bakin://cookies").as_deref(), Some("cookies"));
        assert_eq!(parse("bakin://download?url=file%3A%2F%2F%2FC%3A%2Fx"), None, "never a file");
        assert_eq!(parse("bakin://delete?all=1"), None);
        assert_eq!(parse("https://youtu.be/x"), None);
        assert_eq!(from_args(&["bakin.exe".into(), "--mini".into(), "bakin://cookies".into()]), ["bakin://cookies"]);
    }

    #[test]
    fn clipboard_text_is_read_only_within_its_buffer() {
        // QA C591: text without a NUL is skipped, never read past
        assert_eq!(wide_until_nul(&[104, 116, 112]), None);
        assert_eq!(wide_until_nul(&[104, 0, 99]).as_deref(), Some("h"));
        assert_eq!(wide_until_nul(&[]), None);
    }

    #[test]
    fn a_link_start_never_carries_flags() {
        // QA C581: `"bakin.exe" "%1"` with a quote in the link, as Windows passes it unescaped
        let v = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let got = launch_args(v(&["bakin.exe", "bakin://x", "--apply-update", r"\\host\share\plan.json"]));
        assert_eq!(got, v(&["bakin.exe", "bakin://x"]));
        let got = launch_args(v(&["bakin.exe", "BAKIN://x\"", "--forget-data"]));
        assert_eq!(got, v(&["bakin.exe", "BAKIN://x"]));
        assert_eq!(launch_args(v(&["bakin.exe", "--forget-data", "--test-only"])), v(&["bakin.exe", "--forget-data", "--test-only"]));
        assert_eq!(launch_args(v(&["bakin.exe", "--mini"])), v(&["bakin.exe", "--mini"]));
        assert!(!nmhost::is_invocation(&v(&["bakin.exe", "chrome-extension://aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa/"])), "QA C583: only Bakin's extension");
    }

    #[test]
    fn each_data_folder_is_its_own_bakin() {
        let a = instance_name(Path::new(r"D:\BakinData"));
        assert_eq!(a, instance_name(Path::new(r"d:\bakindata")));
        assert_ne!(a, instance_name(Path::new(r"C:\Temp\smoke\home-main")));
    }

    #[test]
    fn the_second_bakin_hands_its_link_to_the_first() {
        let t = tempfile::tempdir().unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        let first = claim(t.path(), &[], move |l| {
            let _ = tx.send(l);
        });
        assert!(first.is_some());
        std::thread::sleep(std::time::Duration::from_millis(200));
        assert!(claim(t.path(), &["bakin://download?url=https%3A%2F%2Fyoutu.be%2Fx".into()], |_| {}).is_none());
        let got = rx.recv_timeout(std::time::Duration::from_secs(5)).unwrap();
        assert_eq!(parse(&got).as_deref(), Some("https://youtu.be/x"));
    }

    #[test]
    fn the_extension_keeps_only_youtube_and_encrypts_it() {
        let t = tempfile::tempdir().unwrap();
        let text = "# Netscape HTTP Cookie File\n.youtube.com\tTRUE\t/\tTRUE\t0\tSID\tfake\n.example.com\tTRUE\t/\tTRUE\t0\tSID\tother\n";
        let mut msg = Vec::new();
        nmhost::write(&mut msg, &serde_json::json!({"cookies": text})).unwrap();
        let m = nmhost::read(&mut msg.as_slice()).unwrap();
        assert_eq!(nmhost::take(t.path(), &m), Ok(1));
        let kept = String::from_utf8(bakin_core::vault::get(t.path(), bakin_core::mediadl::cookies::INCOMING).unwrap().unwrap()).unwrap();
        assert!(kept.contains("youtube.com") && !kept.contains("example.com"));
        assert!(nmhost::take(t.path(), &serde_json::json!({"cookies": ".example.com\tTRUE\t/\tTRUE\t0\tSID\tx\n"})).is_err());
        assert!(nmhost::is_invocation(&["bakin.exe".into(), "chrome-extension://mekgdfenkaoklmelenfjnjkghahpnbhp/".into()]));
        assert_eq!(nmhost::manifest("C:\\b.exe", true)["allowed_extensions"][0], "bakin@bladeholy");
    }

    #[test]
    fn the_installers_manifest_names_the_exe_next_to_it() {
        // QA C499: packaging/installer/bakin.nsi writes «..\\bakin.exe» (relative, ASCII only)
        let t = tempfile::tempdir().unwrap();
        let install = t.path().join("Bakín").join("Programs");
        std::fs::create_dir_all(install.join("native-host")).unwrap();
        std::fs::write(install.join("bakin.exe"), b"MZ").unwrap();
        let m = install.join("native-host").join("chromium.json");
        std::fs::write(&m, br#"{"name": "dev.bakin.cookies", "path": "..\\bakin.exe", "type": "stdio"}"#).unwrap();
        let got = nmhost::manifest_exe(&m).unwrap();
        let want = std::fs::canonicalize(install.join("bakin.exe")).unwrap().display().to_string();
        assert_eq!(got, want.trim_start_matches(r"\\?\"));
        // the installed Bakin keeps its manifests next to its exe, never in the data folder
        if !bakin_core::hotkeys::is_test_copy() {
            let r = nmhost::register(&t.path().join("data"), &install.join("bakin.exe"), false).unwrap();
            assert_eq!(r["real"], false);
            assert!(t.path().join("data").join("native-host").join("chromium.json").is_file());
        }
    }
}
