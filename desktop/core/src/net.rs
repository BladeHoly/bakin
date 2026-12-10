//! The little HTTP the shell does by itself (PLAN-1.0 α6): the tools' releases from GitHub and the
//! catalogue's / Wallhaven's thumbnails. One trait, [`Fetch`], so nothing in the tests ever leaves
//! the PC: [`DirFetch`] answers from a folder of saved files (by the URL's last segment), and
//! [`WinHttp`] is Windows' own client (system TLS and proxy, redirects followed, HTTPS only).
//!
//! [`for_copy`] picks the folder in a test copy: `BAKIN_NET_FIXTURES` is honoured only with
//! `BAKIN_HOME` set, and then nothing else is ever used (a copy never goes online).

use std::path::{Path, PathBuf};

/// What came back: its bytes arrive in pieces through `sink` (`total` when the server said).
pub trait Fetch: Send + Sync {
    fn get(&self, url: &str, sink: &mut dyn FnMut(&[u8], Option<u64>) -> Result<(), String>) -> Result<(), String>;

    /// The whole answer, at most `cap` bytes.
    fn get_bytes(&self, url: &str, cap: usize) -> Result<Vec<u8>, String> {
        let mut out = Vec::new();
        self.get(url, &mut |b, _| {
            if out.len() + b.len() > cap {
                return Err("la respuesta es demasiado grande".into());
            }
            out.extend_from_slice(b);
            Ok(())
        })?;
        Ok(out)
    }

    /// The same with request headers (Wallhaven's `X-API-Key`). A fetcher that can't send them
    /// (the fixtures' folder) ignores them; the headers are never part of an error or a log.
    fn get_with(&self, url: &str, headers: &[(&str, &str)], sink: &mut dyn FnMut(&[u8], Option<u64>) -> Result<(), String>) -> Result<(), String> {
        let _ = headers;
        self.get(url, sink)
    }

    fn get_bytes_with(&self, url: &str, headers: &[(&str, &str)], cap: usize) -> Result<Vec<u8>, String> {
        let mut out = Vec::new();
        self.get_with(url, headers, &mut |b, _| {
            if out.len() + b.len() > cap {
                return Err("la respuesta es demasiado grande".into());
            }
            out.extend_from_slice(b);
            Ok(())
        })?;
        Ok(out)
    }

    /// An online lookup (MusicBrainz, Cover Art Archive, LRCLIB): every status comes back as an
    /// [`Answer`] (a 404, a 429 with its Retry-After), only a missing connection is an error. The
    /// default answers from [`Fetch::get_bytes`] (fetchers written for other tests).
    fn request(&self, req: &Request) -> Result<Answer, NetError> {
        match self.get_bytes(&req.url, req.cap) {
            Ok(body) => Ok(Answer { status: 200, content_type: String::new(), retry_after: None, body }),
            Err(e) if e == "la respuesta es demasiado grande" => Err(NetError::TooBig),
            Err(e) if e == "404" => Ok(Answer { status: 404, ..Answer::default() }),
            Err(e) => match e.strip_prefix("HTTP ").and_then(|c| c.parse().ok()).or_else(|| e.starts_with("429").then_some(429)) {
                Some(status) => Ok(Answer { status, ..Answer::default() }),
                None => Err(NetError::Offline),
            },
        }
    }
}

/// One lookup's GET: its URL (query included), who's asking (the service's own User-Agent rules),
/// what it accepts, how long it may take and how big the answer may be.
#[derive(Clone, Debug)]
pub struct Request {
    pub url: String,
    pub user_agent: String,
    pub accept: &'static str,
    pub timeout_ms: u32,
    pub cap: usize,
}

/// What a server said: its status, Content-Type (lowercase, no parameters), Retry-After in seconds
/// (when it sent one), and the body.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Answer {
    pub status: u16,
    pub content_type: String,
    pub retry_after: Option<u64>,
    pub body: Vec<u8>,
}

/// Why there's no answer at all.
#[derive(Clone, Debug, PartialEq)]
pub enum NetError {
    /// No connection (no internet, the site down, DNS).
    Offline,
    /// It took longer than the request's `timeout_ms`.
    Timeout,
    /// The answer is bigger than the request's `cap` (said so, or grew past it).
    TooBig,
    /// Not an allowed `https://` address.
    NotAllowed,
}

/// `k=v&…` with every value percent-encoded (RFC 3986: only letters, digits and `-._~` stay).
pub fn query(pairs: &[(&str, &str)]) -> String {
    let enc = |s: &str| {
        let mut o = String::new();
        for b in s.bytes() {
            if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
                o.push(b as char);
            } else {
                o.push_str(&format!("%{b:02X}"));
            }
        }
        o
    };
    pairs.iter().map(|(k, v)| format!("{}={}", enc(k), enc(v))).collect::<Vec<_>>().join("&")
}

/// The reverse (`+` is a space too), for the fixtures' matching.
pub fn unquery(q: &str) -> String {
    let b = q.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'+' => out.push(b' '),
            b'%' if i + 2 < b.len() => {
                match u8::from_str_radix(std::str::from_utf8(&b[i + 1..i + 3]).unwrap_or("zz"), 16) {
                    Ok(v) => {
                        out.push(v);
                        i += 2;
                    }
                    Err(_) => out.push(b'%'),
                }
            }
            c => out.push(c),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Only these hosts, only HTTPS (the tools' releases, the catalogue's and Wallhaven's pictures).
pub const HOSTS: [&str; 11] = [
    "github.com",
    "objects.githubusercontent.com",
    "release-assets.githubusercontent.com",
    "i.ytimg.com",
    "lh3.googleusercontent.com",
    "yt3.ggpht.com",
    "yt3.googleusercontent.com",
    "wallhaven.cc",
    "th.wallhaven.cc",
    "w.wallhaven.cc",
    "i.scdn.co",
];

/// The online lookups the user turns on (β part 7): MusicBrainz and its Cover Art Archive (tags and
/// covers, setting `musicbrainz`), LRCLIB (synced lyrics, setting `lyrics_online`). Only through
/// [`Fetch::request`], each with its own User-Agent.
pub const LOOKUP_HOSTS: [&str; 3] = ["musicbrainz.org", "coverartarchive.org", "lrclib.net"];

/// `https://host/path` with an allowed host → (host, path-and-query).
pub fn split_url(url: &str) -> Option<(&str, &str)> {
    let rest = url.strip_prefix("https://")?;
    let (host, path) = match rest.find('/') {
        Some(i) => (&rest[..i], &rest[i..]),
        None => (rest, "/"),
    };
    let lower = host.to_ascii_lowercase();
    if host.contains('@') || host.contains(':') || !(HOSTS.contains(&lower.as_str()) || LOOKUP_HOSTS.contains(&lower.as_str())) {
        return None;
    }
    Some((host, path))
}

/// Saved answers in a folder, by the URL's last segment (`…/download/yt-dlp.exe` → `yt-dlp.exe`).
pub struct DirFetch {
    pub root: PathBuf,
}

impl DirFetch {
    pub fn file_for(&self, url: &str) -> Option<PathBuf> {
        let (_, path) = split_url(url)?;
        let path = path.split(['?', '#']).next().unwrap_or("");
        let name = path.rsplit('/').next().filter(|n| !n.is_empty() && *n != "." && *n != "..")?;
        Some(self.root.join(name))
    }
}

impl Fetch for DirFetch {
    fn get(&self, url: &str, sink: &mut dyn FnMut(&[u8], Option<u64>) -> Result<(), String>) -> Result<(), String> {
        let p = self.file_for(url).ok_or_else(|| format!("dirección no permitida: {url}"))?;
        // what was asked and when (`gets.jsonl`: the smoke's C49 sees which thumbnail left)
        {
            use std::io::Write;
            let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0);
            if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(self.root.join("gets.jsonl")) {
                let _ = f.write_all((serde_json::json!({"url": url, "t": t}).to_string() + "\n").as_bytes());
            }
        }
        let data = std::fs::read(&p).map_err(|_| "404".to_string())?;
        let total = Some(data.len() as u64);
        for chunk in data.chunks(64 * 1024) {
            sink(chunk, total)?;
        }
        Ok(())
    }

    /// The lookups' recorded answers: `lookups.json` in the folder, a list of
    /// `{"url": "https://host/path", "has": ["text in the decoded query", …], "status": 200,
    /// "content_type": "application/json", "retry_after": 60, "body": <JSON or text> | "file": "name",
    /// "error": "offline" | "timeout"}`; the first that matches answers, none is a 404. Every request
    /// is written to `requests.jsonl` beside it (`url`, decoded `query`, `user_agent`, `t` in unix
    /// seconds), so a test sees what left, when and as whom. Never the network.
    fn request(&self, req: &Request) -> Result<Answer, NetError> {
        let (host, path_q) = split_url(&req.url).ok_or(NetError::NotAllowed)?;
        let (path, q) = path_q.split_once('?').unwrap_or((path_q, ""));
        let base = format!("https://{}{path}", host.to_ascii_lowercase());
        let decoded = unquery(q);
        let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0);
        let line = serde_json::json!({"url": base, "query": decoded, "user_agent": req.user_agent, "t": t}).to_string() + "\n";
        {
            use std::io::Write;
            if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(self.root.join("requests.jsonl")) {
                let _ = f.write_all(line.as_bytes());
            }
        }
        let routes: Vec<serde_json::Value> = std::fs::read(self.root.join("lookups.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        let found = routes.iter().find(|r| {
            r.get("url").and_then(|u| u.as_str()) == Some(base.as_str())
                && r.get("has").and_then(|h| h.as_array()).is_none_or(|h| h.iter().all(|x| x.as_str().is_some_and(|x| decoded.contains(x))))
        });
        let Some(r) = found else { return Ok(Answer { status: 404, ..Answer::default() }) };
        match r.get("error").and_then(|e| e.as_str()) {
            Some("timeout") => return Err(NetError::Timeout),
            Some(_) => return Err(NetError::Offline),
            None => {}
        }
        let body = match (r.get("file").and_then(|f| f.as_str()), r.get("body")) {
            (Some(f), _) => {
                let name = Path::new(f).file_name().map(|n| n.to_owned()).unwrap_or_default();
                std::fs::read(self.root.join(name)).map_err(|_| NetError::Offline)?
            }
            (None, Some(serde_json::Value::String(s))) => s.clone().into_bytes(),
            (None, Some(v)) => v.to_string().into_bytes(),
            (None, None) => Vec::new(),
        };
        if body.len() > req.cap {
            return Err(NetError::TooBig);
        }
        Ok(Answer {
            status: r.get("status").and_then(|s| s.as_u64()).unwrap_or(200) as u16,
            content_type: r.get("content_type").and_then(|s| s.as_str()).unwrap_or("application/json").to_ascii_lowercase(),
            retry_after: r.get("retry_after").and_then(|s| s.as_u64()),
            body,
        })
    }
}

/// A test copy's fixtures (`BAKIN_NET_FIXTURES`, only with `BAKIN_HOME`).
pub fn fixtures() -> Option<PathBuf> {
    std::env::var_os("BAKIN_HOME")?;
    std::env::var_os("BAKIN_NET_FIXTURES").map(PathBuf::from).filter(|p| p.is_dir())
}

/// The fetcher to use: a copy's fixtures; in a copy without them, one that always fails (a copy
/// never goes online); otherwise Windows' client.
pub fn for_copy() -> Box<dyn Fetch> {
    if let Some(root) = fixtures() {
        return Box::new(DirFetch { root });
    }
    if std::env::var_os("BAKIN_HOME").is_some() {
        return Box::new(Offline);
    }
    Box::new(WinHttp)
}

/// Never online (a test copy without fixtures).
pub struct Offline;

impl Fetch for Offline {
    fn get(&self, _: &str, _: &mut dyn FnMut(&[u8], Option<u64>) -> Result<(), String>) -> Result<(), String> {
        Err("sin conexión (copia de prueba)".into())
    }
}

/// Windows' HTTP client (WinHTTP): system proxy and certificates, redirects followed (GitHub's
/// releases go to objects.githubusercontent.com), HTTPS only.
pub struct WinHttp;

#[cfg(windows)]
impl Fetch for WinHttp {
    fn get(&self, url: &str, sink: &mut dyn FnMut(&[u8], Option<u64>) -> Result<(), String>) -> Result<(), String> {
        self.get_with(url, &[], sink)
    }

    fn get_with(&self, url: &str, headers: &[(&str, &str)], sink: &mut dyn FnMut(&[u8], Option<u64>) -> Result<(), String>) -> Result<(), String> {
        use windows::core::{HSTRING, PCWSTR};
        use windows::Win32::Networking::WinHttp::*;
        let (host, path) = split_url(url).ok_or_else(|| format!("dirección no permitida: {url}"))?;
        struct H(*mut core::ffi::c_void);
        impl Drop for H {
            fn drop(&mut self) {
                if !self.0.is_null() {
                    unsafe {
                        let _ = WinHttpCloseHandle(self.0);
                    }
                }
            }
        }
        let err = |what: &str| format!("{what}: {}", std::io::Error::last_os_error());
        unsafe {
            let ua = HSTRING::from(concat!("Bakin/", env!("CARGO_PKG_VERSION"), " (tools updater)"));
            let session = H(WinHttpOpen(PCWSTR(ua.as_ptr()), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, PCWSTR::null(), PCWSTR::null(), 0));
            if session.0.is_null() {
                return Err(err("WinHttpOpen"));
            }
            let _ = WinHttpSetTimeouts(session.0, 30_000, 30_000, 60_000, 60_000);
            let h = HSTRING::from(host);
            let conn = H(WinHttpConnect(session.0, PCWSTR(h.as_ptr()), INTERNET_DEFAULT_HTTPS_PORT, 0));
            if conn.0.is_null() {
                return Err(err("WinHttpConnect"));
            }
            let p = HSTRING::from(path);
            let verb = HSTRING::from("GET");
            let req = H(WinHttpOpenRequest(conn.0, PCWSTR(verb.as_ptr()), PCWSTR(p.as_ptr()), PCWSTR::null(), PCWSTR::null(), std::ptr::null(), WINHTTP_FLAG_SECURE));
            if req.0.is_null() {
                return Err(err("WinHttpOpenRequest"));
            }
            // never from https to http on a redirect
            // and with a key, never anywhere: the key goes to the API's own address only
            let policy: u32 = if headers.is_empty() { WINHTTP_OPTION_REDIRECT_POLICY_DISALLOW_HTTPS_TO_HTTP } else { WINHTTP_OPTION_REDIRECT_POLICY_NEVER };
            let _ = WinHttpSetOption(Some(req.0), WINHTTP_OPTION_REDIRECT_POLICY, Some(&policy.to_ne_bytes()));
            // extra headers (an API key): only what the caller gives, never logged
            let extra: Vec<u16> = headers.iter().filter(|(k, v)| !k.contains(['\r', '\n', ':']) && !v.contains(['\r', '\n'])).map(|(k, v)| format!("{k}: {v}\r\n")).collect::<String>().encode_utf16().collect();
            let sent = if extra.is_empty() { WinHttpSendRequest(req.0, None, None, 0, 0, 0) } else { WinHttpSendRequest(req.0, Some(&extra), None, 0, 0, 0) };
            sent.map_err(|e| format!("sin conexión: {e}"))?;
            WinHttpReceiveResponse(req.0, std::ptr::null_mut()).map_err(|e| format!("sin respuesta: {e}"))?;
            let mut code: u32 = 0;
            let mut len = 4u32;
            WinHttpQueryHeaders(req.0, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, PCWSTR::null(), Some(&mut code as *mut u32 as *mut _), &mut len, std::ptr::null_mut()).map_err(|e| e.to_string())?;
            if code == 429 {
                return Err("429: demasiados pedidos".into());
            }
            if !(200..300).contains(&code) {
                return Err(format!("HTTP {code}"));
            }
            let mut total: Option<u64> = None;
            let mut buf16 = [0u16; 32];
            let mut blen = (buf16.len() * 2) as u32;
            if WinHttpQueryHeaders(req.0, WINHTTP_QUERY_CONTENT_LENGTH, PCWSTR::null(), Some(buf16.as_mut_ptr() as *mut _), &mut blen, std::ptr::null_mut()).is_ok() {
                total = String::from_utf16_lossy(&buf16[..(blen as usize / 2)]).trim().parse().ok();
            }
            let mut buf = vec![0u8; 256 * 1024];
            loop {
                let mut read = 0u32;
                WinHttpReadData(req.0, buf.as_mut_ptr() as *mut _, buf.len() as u32, &mut read).map_err(|e| format!("se cortó la descarga: {e}"))?;
                if read == 0 {
                    break;
                }
                sink(&buf[..read as usize], total)?;
            }
        }
        Ok(())
    }

    /// A lookup: the request's own User-Agent and Accept and nothing else about the user, every
    /// timeout (name lookup included) at `timeout_ms`, never from https to http on a redirect
    /// (the Cover Art Archive sends its pictures from archive.org).
    fn request(&self, req: &Request) -> Result<Answer, NetError> {
        use windows::core::{HSTRING, PCWSTR};
        use windows::Win32::Networking::WinHttp::*;
        let (host, path) = split_url(&req.url).ok_or(NetError::NotAllowed)?;
        struct H(*mut core::ffi::c_void);
        impl Drop for H {
            fn drop(&mut self) {
                if !self.0.is_null() {
                    unsafe {
                        let _ = WinHttpCloseHandle(self.0);
                    }
                }
            }
        }
        // ERROR_WINHTTP_TIMEOUT
        let why = |e: windows::core::Error| if e.code() == windows::core::HRESULT::from_win32(12002) { NetError::Timeout } else { NetError::Offline };
        let header = |req: *mut core::ffi::c_void, what: u32| -> Option<String> {
            let mut buf = [0u16; 256];
            let mut len = (buf.len() * 2) as u32;
            unsafe { WinHttpQueryHeaders(req, what, PCWSTR::null(), Some(buf.as_mut_ptr() as *mut _), &mut len, std::ptr::null_mut()) }.ok()?;
            Some(String::from_utf16_lossy(&buf[..(len as usize / 2)]).trim().to_string())
        };
        unsafe {
            let ua = HSTRING::from(req.user_agent.as_str());
            let session = H(WinHttpOpen(PCWSTR(ua.as_ptr()), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, PCWSTR::null(), PCWSTR::null(), 0));
            if session.0.is_null() {
                return Err(NetError::Offline);
            }
            let t = req.timeout_ms.max(1000) as i32;
            let _ = WinHttpSetTimeouts(session.0, t, t, t, t);
            let h = HSTRING::from(host);
            let conn = H(WinHttpConnect(session.0, PCWSTR(h.as_ptr()), INTERNET_DEFAULT_HTTPS_PORT, 0));
            if conn.0.is_null() {
                return Err(NetError::Offline);
            }
            let p = HSTRING::from(path);
            let verb = HSTRING::from("GET");
            let r = H(WinHttpOpenRequest(conn.0, PCWSTR(verb.as_ptr()), PCWSTR(p.as_ptr()), PCWSTR::null(), PCWSTR::null(), std::ptr::null(), WINHTTP_FLAG_SECURE));
            if r.0.is_null() {
                return Err(NetError::Offline);
            }
            let policy: u32 = WINHTTP_OPTION_REDIRECT_POLICY_DISALLOW_HTTPS_TO_HTTP;
            let _ = WinHttpSetOption(Some(r.0), WINHTTP_OPTION_REDIRECT_POLICY, Some(&policy.to_ne_bytes()));
            let extra: Vec<u16> = format!("Accept: {}\r\n", req.accept.replace(['\r', '\n'], "")).encode_utf16().collect();
            WinHttpSendRequest(r.0, Some(&extra), None, 0, 0, 0).map_err(why)?;
            WinHttpReceiveResponse(r.0, std::ptr::null_mut()).map_err(why)?;
            let mut code: u32 = 0;
            let mut len = 4u32;
            WinHttpQueryHeaders(r.0, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, PCWSTR::null(), Some(&mut code as *mut u32 as *mut _), &mut len, std::ptr::null_mut()).map_err(|_| NetError::Offline)?;
            let content_type = header(r.0, WINHTTP_QUERY_CONTENT_TYPE).map(|c| c.split(';').next().unwrap_or("").trim().to_ascii_lowercase()).unwrap_or_default();
            let retry_after = header(r.0, WINHTTP_QUERY_RETRY_AFTER).and_then(|v| v.parse().ok());
            let mut out = Answer { status: code as u16, content_type, retry_after, body: Vec::new() };
            // a busy or failed answer's body isn't needed
            if !(200..300).contains(&code) {
                return Ok(out);
            }
            if header(r.0, WINHTTP_QUERY_CONTENT_LENGTH).and_then(|v| v.parse::<u64>().ok()).is_some_and(|n| n > req.cap as u64) {
                return Err(NetError::TooBig);
            }
            let mut buf = vec![0u8; 64 * 1024];
            loop {
                let mut read = 0u32;
                WinHttpReadData(r.0, buf.as_mut_ptr() as *mut _, buf.len() as u32, &mut read).map_err(why)?;
                if read == 0 {
                    break;
                }
                if out.body.len() + read as usize > req.cap {
                    return Err(NetError::TooBig);
                }
                out.body.extend_from_slice(&buf[..read as usize]);
            }
            Ok(out)
        }
    }
}

#[cfg(not(windows))]
impl Fetch for WinHttp {
    fn get(&self, _: &str, _: &mut dyn FnMut(&[u8], Option<u64>) -> Result<(), String>) -> Result<(), String> {
        Err("solo en Windows".into())
    }
}

/// A URL's name in a cache folder (its SHA-1; the extension comes from the picture's own bytes).
pub fn cache_name(url: &str) -> String {
    sha1_smol::Sha1::from(url.as_bytes()).digest().to_string()
}

/// What's cached for a URL, if anything.
pub fn cached(dir: &Path, url: &str) -> Option<PathBuf> {
    let stem = cache_name(url);
    ["jpg", "png", "webp"].iter().map(|e| dir.join(format!("{stem}.{e}"))).find(|p| p.is_file())
}

/// JPEG, PNG or WebP by their first bytes → the extension.
pub fn picture_ext(b: &[u8]) -> Option<&'static str> {
    if b.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some("jpg")
    } else if b.starts_with(b"\x89PNG") {
        Some("png")
    } else if b.len() > 12 && &b[..4] == b"RIFF" && &b[8..12] == b"WEBP" {
        Some("webp")
    } else {
        None
    }
}

/// The largest picture the cache takes (a thumbnail is ~30 KB).
pub const THUMB_CAP: usize = 4 * 1024 * 1024;
/// At most this many downloads at a time (OPT I2).
pub const PARALLEL: usize = 4;

/// Thumbnails into `dir` (a disk cache: what's there is not asked again), at most [`PARALLEL`] at
/// a time; url → the file, for each one that's there now. Written to `.part` and renamed.
pub fn thumbs(dir: &Path, urls: &[String], fetch: &dyn Fetch) -> Vec<(String, PathBuf)> {
    let _ = std::fs::create_dir_all(dir);
    let mut seen = std::collections::BTreeSet::new();
    let todo: Vec<&String> = urls.iter().filter(|u| seen.insert(u.as_str())).collect();
    let next = std::sync::atomic::AtomicUsize::new(0);
    let out = std::sync::Mutex::new(Vec::new());
    let worker = || loop {
        let i = next.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let Some(url) = todo.get(i) else { return };
        if let Some(file) = cached(dir, url) {
            out.lock().unwrap().push(((*url).clone(), file));
            continue;
        }
        if split_url(url).is_none() {
            continue;
        }
        if let Ok(bytes) = fetch.get_bytes(url, THUMB_CAP) {
            // only pictures: JPEG, PNG, WebP by their first bytes
            let Some(ext) = picture_ext(&bytes) else { continue };
            let file = dir.join(format!("{}.{ext}", cache_name(url)));
            let part = file.with_extension("part");
            if std::fs::write(&part, &bytes).is_ok() && std::fs::rename(&part, &file).is_ok() {
                out.lock().unwrap().push(((*url).clone(), file));
            } else {
                let _ = std::fs::remove_file(&part);
            }
        }
    };
    std::thread::scope(|s| {
        for _ in 0..PARALLEL.min(todo.len()) {
            s.spawn(worker);
        }
    });
    out.into_inner().unwrap()
}

/// Keeps the cache under `max_bytes`, the oldest files out first.
pub fn prune(dir: &Path, max_bytes: u64) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let mut files: Vec<(std::time::SystemTime, u64, PathBuf)> = rd.flatten().filter_map(|e| e.metadata().ok().filter(|m| m.is_file()).map(|m| (m.modified().unwrap_or(std::time::UNIX_EPOCH), m.len(), e.path()))).collect();
    let mut total: u64 = files.iter().map(|f| f.1).sum();
    files.sort();
    for (_, len, p) in files {
        if total <= max_bytes {
            break;
        }
        if std::fs::remove_file(&p).is_ok() {
            total -= len;
        }
    }
}
