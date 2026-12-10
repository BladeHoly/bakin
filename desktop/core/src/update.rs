//! Bakin's own updater (PLAN-1.0 β B2, B7): what `tauri-plugin-updater` did, without Tauri.
//!
//! * **The feed** is the same `latest.json` `bakin-releases` publishes (Tauri's static format:
//!   `version`, `notes`, `pub_date`, `platforms.<target>.{url, signature}`). The native app looks
//!   for `windows-x86_64-zip` (its own package, swapped in place with a way back) and otherwise
//!   reads `windows-x86_64` (the NSIS installer the 0.x apps use) only to say «hay una versión
//!   nueva, se instala con el instalador». A Tauri 0.x app ignores the extra key, so one feed
//!   serves both while people move to 1.0.
//! * **The signature** is checked exactly like the plugin does (`minisign-verify`, legacy allowed,
//!   and when the signed trusted comment names a `version:` it must be the announced one), with
//!   the same public key as `tauri.conf.json` ([`PUBKEY`]): a package that doesn't match is
//!   deleted and the installed Bakin stays as it was. It is checked after the download and again
//!   right before the swap (the file sat on disk in between).
//! * **Nothing goes online in a test copy** but a loopback fixture server named by
//!   `BAKIN_UPDATE_URL`, with the test key in `BAKIN_UPDATE_PUBKEY` (both read only with
//!   `BAKIN_HOME`): [`source`]. The real feed URL is never contacted from a copy (C365).
//! * **Installing** is a swap with a way back ([`stage`], [`Swap`]): the package is unpacked
//!   next to Bakin, each file it brings replaces the old one, which is kept aside; the new exe has
//!   to answer `--self-check` with the new version and, after a restart, say it opened
//!   (`ok-<token>`); otherwise every file goes back and the old Bakin opens again and says why
//!   (C362). The app runs the swap from a copy of itself after it closed (`--apply-update`).
//!
//! What the user wants (the general questions first): to be up to date without thinking about it,
//! and never to lose what's going on — music, a download — to an update. So Bakin may look and
//! download by itself (quietly, never in the first 30 s or mid-game), but installs only on an OK:
//! «Reiniciar y actualizar» (asks again if music plays), or «al salir» if the user chose that.
//! A version that failed to start isn't downloaded again by itself, but can always be tried by hand.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::{json, Value};

use crate::net::Fetch;

/// The feed (tauri.conf.json › plugins.updater.endpoints).
pub const FEED_URL: &str = "https://github.com/BladeHoly/bakin/releases/latest/download/latest.json";
/// Bakin's updater public key (tauri.conf.json › plugins.updater.pubkey): base64 of the minisign
/// public key file. Public by design; the private key never enters this repo.
pub const PUBKEY: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IDcxQTM4REZDOEJBMDg2REYKUldUZmhxQ0wvSTJqY1FNZk1RaEYvaG1JQUp6c3E4OTNPNUtURkJvSXJzTldpRmxXRFRhWmtLMmYK";
/// The native package's key in `platforms`.
pub const TARGET_ZIP: &str = "windows-x86_64-zip";
/// The installer's key (Tauri's default target).
pub const TARGET_INSTALLER: &str = "windows-x86_64";
pub const URL_ENV: &str = "BAKIN_UPDATE_URL";
pub const PUBKEY_ENV: &str = "BAKIN_UPDATE_PUBKEY";
/// No automatic check this soon after start (OPT I4, C134).
pub const AUTO_AFTER: Duration = Duration::from_secs(30);
/// Then every so often.
pub const AUTO_EVERY: Duration = Duration::from_secs(6 * 3600);
/// A package bigger than this is refused (the installer is ~40 MB).
pub const MAX_PACKAGE: usize = 400 << 20;
const MAX_FEED: usize = 1 << 20;

/// The folder under the data folder where packages, the swap's plan and its result live.
pub fn dir(data_dir: &Path) -> PathBuf {
    data_dir.join("updates")
}

// ------------------------------------------------------------------ the feed

/// What the feed offers this app.
#[derive(Debug, Clone, PartialEq)]
pub struct Release {
    pub version: String,
    pub notes: Option<String>,
    pub pub_date: Option<String>,
    pub url: String,
    pub signature: String,
    /// true: our zip, installable from here; false: only the 0.x installer is published
    pub swappable: bool,
}

fn semver(v: &str) -> Result<semver::Version, String> {
    semver::Version::parse(v.trim().trim_start_matches('v')).map_err(|_| format!("versión inválida: {v}"))
}

/// How the app shows its version (HANDOFF › «Version naming»): `1.0.0-alpha.1` → «α1.0.0»,
/// `1.0.0-alpha.N` (N ≥ 2) → «α1.0.0·N», a release → «1.0.0». The semver string stays the one
/// the updater compares; anything else is shown as it is.
pub fn display_version(v: &str) -> String {
    let v = v.trim().trim_start_matches('v');
    match v.split_once("-alpha.") {
        Some((base, n)) if semver(base).is_ok() => match n.parse::<u32>() {
            Ok(1) => format!("α{base}"),
            Ok(n) => format!("α{base}·{n}"),
            Err(_) => v.to_string(),
        },
        _ => v.to_string(),
    }
}

/// Whether `offered` is newer than `current` (never a downgrade, never the same).
pub fn is_newer(current: &str, offered: &str) -> bool {
    matches!((semver(current), semver(offered)), (Ok(c), Ok(o)) if o > c)
}

/// Reads `latest.json`. Like the plugin, every platform entry must have `url` and `signature`.
pub fn parse_feed(text: &str) -> Result<Release, String> {
    let v: Value = serde_json::from_str(text).map_err(|_| "la lista de versiones no se pudo leer".to_string())?;
    let version = v.get("version").and_then(Value::as_str).ok_or("la lista de versiones no dice la versión")?.to_string();
    semver(&version)?;
    let platforms = v.get("platforms").and_then(Value::as_object).ok_or("la lista de versiones no tiene plataformas")?;
    for (k, p) in platforms {
        if p.get("url").and_then(Value::as_str).is_none() || p.get("signature").and_then(Value::as_str).is_none() {
            return Err(format!("la plataforma {k} está incompleta"));
        }
    }
    let (p, swappable) = match platforms.get(TARGET_ZIP) {
        Some(p) => (p, true),
        None => (platforms.get(TARGET_INSTALLER).ok_or("no hay una versión para Windows")?, false),
    };
    Ok(Release {
        version,
        notes: v.get("notes").and_then(Value::as_str).map(str::to_string),
        pub_date: v.get("pub_date").and_then(Value::as_str).map(str::to_string),
        url: p["url"].as_str().unwrap_or_default().to_string(),
        signature: p["signature"].as_str().unwrap_or_default().to_string(),
        swappable,
    })
}

// ------------------------------------------------------------------ the signature

fn b64_text(s: &str) -> Result<String, String> {
    use base64::Engine as _;
    let raw = base64::engine::general_purpose::STANDARD.decode(s.trim()).map_err(|_| "firma ilegible".to_string())?;
    String::from_utf8(raw).map_err(|_| "firma ilegible".to_string())
}

/// The plugin's check: minisign (legacy allowed), then the signed version, if the signature has
/// one, must be the one the feed announced (a feed can't pair a new number with an old package).
pub fn verify(data: &[u8], signature_b64: &str, pubkey_b64: &str, announced: &str) -> Result<(), String> {
    let key = minisign_verify::PublicKey::decode(&b64_text(pubkey_b64)?).map_err(|_| "la clave pública no sirve".to_string())?;
    let sig = minisign_verify::Signature::decode(&b64_text(signature_b64)?).map_err(|_| "firma ilegible".to_string())?;
    key.verify(data, &sig, true).map_err(|_| "la firma no coincide".to_string())?;
    let comment = sig.trusted_comment();
    if let Some(signed) = comment.split('\t').find_map(|f| f.strip_prefix("version:")) {
        let same = match (semver(signed), semver(announced)) {
            (Ok(a), Ok(b)) => a == b,
            _ => signed == announced,
        };
        if !same {
            return Err(format!("la firma es de la versión {signed}, no de la {announced}"));
        }
        return Ok(());
    }
    // `tauri signer sign` (what releases are signed with) signs `timestamp:…\tfile:<name>` only:
    // the package's name carries its version (`Bakin_1.0.1_x64-native.zip`), and it must be the
    // announced one, or a feed could hand an old signed package as a new number (B5, QA C586)
    let file = comment.split('\t').find_map(|f| f.strip_prefix("file:")).unwrap_or("");
    if names_version(file, announced) {
        Ok(())
    } else {
        Err(format!("la firma no es de la versión {announced}"))
    }
}

/// `name` carries `version` as a whole token (`Bakin_1.0.1_x64…`, `bakin-1.0.1.zip`; never
/// `1.0.10` or `11.0.1` for `1.0.1`).
fn names_version(name: &str, version: &str) -> bool {
    let v = version.trim().trim_start_matches('v');
    if v.is_empty() {
        return false;
    }
    let b = name.as_bytes();
    name.match_indices(v).any(|(i, _)| {
        let before = i.checked_sub(1).map(|j| b[j]);
        let after = b.get(i + v.len()).copied();
        let next = b.get(i + v.len() + 1).copied();
        !before.is_some_and(|c| c.is_ascii_digit() || c == b'.')
            && !after.is_some_and(|c| c.is_ascii_digit() || (c == b'.' && next.is_some_and(|n| n.is_ascii_digit())) || c == b'-' && next.is_some_and(|n| n.is_ascii_digit()))
    })
}

// ------------------------------------------------------------------ where it comes from

/// Fetches only from `http://127.0.0.1:<port>` / `http://localhost:<port>` (the fixture server
/// of the tests and the update test). Plain HTTP/1.0 over std.
pub struct Loopback;

pub fn is_loopback(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("http://") else { return false };
    let host = rest.split('/').next().unwrap_or("");
    let name = host.rsplit_once(':').map(|(h, _)| h).unwrap_or(host);
    (name == "127.0.0.1" || name == "localhost") && !host.contains('@')
}

impl Fetch for Loopback {
    fn get(&self, url: &str, sink: &mut dyn FnMut(&[u8], Option<u64>) -> Result<(), String>) -> Result<(), String> {
        use std::io::{BufRead, BufReader, Write};
        if !is_loopback(url) {
            return Err(format!("dirección no permitida: {url}"));
        }
        let rest = &url["http://".len()..];
        let (host, path) = rest.split_once('/').map(|(h, p)| (h, format!("/{p}"))).unwrap_or((rest, "/".into()));
        let addr = host.replace("localhost", "127.0.0.1");
        let mut s = std::net::TcpStream::connect(&addr).map_err(|e| e.to_string())?;
        s.set_read_timeout(Some(Duration::from_secs(30))).ok();
        write!(s, "GET {path} HTTP/1.0\r\nHost: {host}\r\nUser-Agent: Bakin\r\n\r\n").map_err(|e| e.to_string())?;
        let mut r = BufReader::new(s);
        let mut line = String::new();
        r.read_line(&mut line).map_err(|e| e.to_string())?;
        let status: u16 = line.split_whitespace().nth(1).and_then(|c| c.parse().ok()).unwrap_or(0);
        let mut total = None;
        loop {
            let mut h = String::new();
            if r.read_line(&mut h).map_err(|e| e.to_string())? == 0 || h.trim().is_empty() {
                break;
            }
            if let Some((k, v)) = h.split_once(':') {
                if k.trim().eq_ignore_ascii_case("content-length") {
                    total = v.trim().parse().ok();
                }
            }
        }
        if status != 200 {
            return Err(format!("{status}"));
        }
        let mut buf = vec![0u8; 64 * 1024];
        let mut got = 0u64;
        loop {
            let n = r.read(&mut buf).map_err(|e| e.to_string())?;
            if n == 0 {
                break;
            }
            got += n as u64;
            sink(&buf[..n], total)?;
        }
        if total.is_some_and(|t| t != got) {
            return Err("la descarga se cortó".into());
        }
        Ok(())
    }
}

/// Where the feed comes from, and with which key.
pub struct Source {
    pub feed: String,
    pub pubkey: String,
    pub fetch: Box<dyn Fetch>,
}

/// The real feed with Windows' HTTPS; in a test copy (`BAKIN_HOME`) only a loopback
/// `BAKIN_UPDATE_URL` (and its `BAKIN_UPDATE_PUBKEY`), or nothing at all.
pub fn source() -> Option<Source> {
    let copy = std::env::var_os("BAKIN_HOME").is_some_and(|v| !v.is_empty());
    source_for(copy, std::env::var(URL_ENV).ok(), std::env::var(PUBKEY_ENV).ok())
}

pub fn source_for(test_copy: bool, url: Option<String>, pubkey: Option<String>) -> Option<Source> {
    if !test_copy {
        return Some(Source { feed: FEED_URL.into(), pubkey: PUBKEY.into(), fetch: Box::new(crate::net::WinHttp) });
    }
    let url = url.filter(|u| is_loopback(u))?;
    Some(Source { feed: url, pubkey: pubkey.unwrap_or_else(|| PUBKEY.into()), fetch: Box::new(Loopback) })
}

// ------------------------------------------------------------------ state on disk

/// `updates/state.json`: a verified package waiting, versions that failed, the user's choices.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Saved {
    /// verified and waiting: (version, file name in `updates/`, notes)
    pub ready: Option<(String, String, Option<String>)>,
    /// versions that didn't start after a swap: not downloaded again by themselves
    pub failed: Vec<String>,
    /// «Instalar al salir»: the user's OK in advance (off by default)
    pub at_quit: bool,
    /// «Buscar y bajar solas» (on by default)
    pub auto: bool,
}

impl Saved {
    pub fn load(data_dir: &Path) -> Saved {
        let v: Value = std::fs::read_to_string(dir(data_dir).join("state.json")).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or(json!({}));
        let ready = v.get("ready").and_then(|r| {
            Some((r.get("version")?.as_str()?.to_string(), r.get("file")?.as_str()?.to_string(), r.get("notes").and_then(Value::as_str).map(str::to_string)))
        });
        Saved {
            ready,
            failed: v.get("failed").and_then(Value::as_array).map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()).unwrap_or_default(),
            at_quit: v.get("at_quit").and_then(Value::as_bool).unwrap_or(false),
            auto: v.get("auto").and_then(Value::as_bool).unwrap_or(true),
        }
    }

    pub fn save(&self, data_dir: &Path) -> std::io::Result<()> {
        let ready = self.ready.as_ref().map(|(v, f, n)| json!({ "version": v, "file": f, "notes": n }));
        crate::write_json_atomic(&dir(data_dir).join("state.json"), &json!({ "ready": ready, "failed": self.failed, "at_quit": self.at_quit, "auto": self.auto }), Some(2))
    }
}

/// What a check found.
#[derive(Debug, Clone, PartialEq)]
pub enum Found {
    UpToDate,
    /// newer and installable from here
    New(Release),
    /// newer, but only the installer is published
    InstallerOnly(Release),
}

pub fn check(src: &Source, current: &str) -> Result<Found, String> {
    let bytes = src.fetch.get_bytes(&src.feed, MAX_FEED).map_err(|e| format!("No se pudo buscar actualizaciones: {e}"))?;
    let r = parse_feed(&String::from_utf8_lossy(&bytes))?;
    if !is_newer(current, &r.version) {
        return Ok(Found::UpToDate);
    }
    Ok(if r.swappable { Found::New(r) } else { Found::InstallerOnly(r) })
}

fn package_name(version: &str) -> String {
    let safe: String = version.chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '+')).collect();
    format!("bakin-{safe}.zip")
}

/// Downloads to `.part`, verifies, then renames: a cut or a bad signature leaves nothing usable
/// behind and the installed Bakin untouched (C361). The signature is kept next to it (`.sig`)
/// for the check before the swap.
pub fn download(src: &Source, r: &Release, data_dir: &Path, progress: &mut dyn FnMut(u64, Option<u64>)) -> Result<PathBuf, String> {
    let d = dir(data_dir);
    std::fs::create_dir_all(&d).map_err(|e| e.to_string())?;
    let name = package_name(&r.version);
    let (part, done) = (d.join(format!("{name}.part")), d.join(&name));
    let mut data = Vec::new();
    let got = src.fetch.get(&r.url, &mut |b, total| {
        if data.len() + b.len() > MAX_PACKAGE {
            return Err("la actualización es demasiado grande".into());
        }
        data.extend_from_slice(b);
        progress(data.len() as u64, total);
        Ok(())
    });
    if let Err(e) = got {
        let _ = std::fs::remove_file(&part);
        return Err(crate::i18n::tr("La descarga de la actualización se cortó ({e}): se descartó y Bakin sigue igual. Vuelve a probar más tarde.").replace("{e}", &e));
    }
    std::fs::write(&part, &data).map_err(|e| e.to_string())?;
    if let Err(e) = verify(&data, &r.signature, &src.pubkey, &r.version) {
        let _ = std::fs::remove_file(&part);
        return Err(crate::i18n::tr("La actualización no es de Bakin ({e}): se borró sin instalar nada. Tu versión sigue igual.").replace("{e}", &e));
    }
    std::fs::write(d.join(format!("{name}.sig")), &r.signature).map_err(|e| e.to_string())?;
    std::fs::rename(&part, &done).map_err(|e| e.to_string())?;
    let mut s = Saved::load(data_dir);
    // an older package that was waiting goes
    if let Some((_, old, _)) = s.ready.take().filter(|(v, _, _)| v != &r.version) {
        let _ = std::fs::remove_file(d.join(&old));
        let _ = std::fs::remove_file(d.join(format!("{old}.sig")));
    }
    s.ready = Some((r.version.clone(), name, r.notes.clone()));
    s.save(data_dir).map_err(|e| e.to_string())?;
    Ok(done)
}

// ------------------------------------------------------------------ the swap

/// What `--apply-update <plan.json>` does, written by the Bakin that closes.
#[derive(Debug, Clone, PartialEq)]
pub struct Plan {
    pub package: PathBuf,
    pub version: String,
    pub from_version: String,
    /// Bakin's folder and its exe's file name
    pub target_dir: PathBuf,
    pub exe_name: String,
    /// open the new Bakin when done (false: «al salir»)
    pub relaunch: bool,
    /// the new Bakin writes `updates/ok-<token>` once its window is up
    pub token: String,
    /// the closing Bakin's process id: wait for it to end
    pub wait_pid: u32,
    /// play again where it was after the restart
    pub resume_music: bool,
}

impl Plan {
    pub fn to_json(&self) -> Value {
        json!({ "package": self.package, "version": self.version, "from_version": self.from_version, "target_dir": self.target_dir,
                "exe_name": self.exe_name, "relaunch": self.relaunch, "token": self.token, "wait_pid": self.wait_pid, "resume_music": self.resume_music })
    }
    pub fn from_json(v: &Value) -> Option<Plan> {
        let s = |k: &str| v.get(k).and_then(Value::as_str).map(str::to_string);
        Some(Plan {
            package: s("package")?.into(),
            version: s("version")?,
            from_version: s("from_version")?,
            target_dir: s("target_dir")?.into(),
            exe_name: s("exe_name")?,
            relaunch: v.get("relaunch")?.as_bool()?,
            token: s("token")?,
            wait_pid: v.get("wait_pid")?.as_u64()? as u32,
            resume_music: v.get("resume_music").and_then(Value::as_bool).unwrap_or(false),
        })
    }
}

/// Before closing for an update: the package is still there and still signed, and Bakin is still
/// where it runs from (moved or deleted from outside: say so, change nothing; C364).
pub fn plan(data_dir: &Path, exe: &Path, current: &str, pubkey: &str, relaunch: bool, resume_music: bool) -> Result<Plan, String> {
    let s = Saved::load(data_dir);
    let (version, file, _) = s.ready.ok_or_else(|| crate::i18n::tr("No hay ninguna actualización lista.").into_owned())?;
    let package = dir(data_dir).join(&file);
    let sig = std::fs::read_to_string(dir(data_dir).join(format!("{file}.sig"))).unwrap_or_default();
    let data = std::fs::read(&package).map_err(|_| crate::i18n::tr("La actualización descargada ya no está: se va a bajar de nuevo.").into_owned())?;
    verify(&data, &sig, pubkey, &version).map_err(|e| crate::i18n::tr("La actualización descargada cambió en el disco ({e}): se descarta y Bakin sigue igual.").replace("{e}", &e))?;
    if !exe.is_file() {
        return Err(crate::i18n::tr("Bakin ya no está en {path} (lo movieron o lo borraron): ábrelo desde donde está ahora para actualizarlo.").replace("{path}", &exe.display().to_string()));
    }
    let target_dir = exe.parent().ok_or("sin carpeta")?.to_path_buf();
    let token = sha1_smol::Sha1::from(format!("{}{:?}{}", version, std::time::SystemTime::now(), std::process::id()).as_bytes()).digest().to_string().chars().take(16).collect();
    Ok(Plan {
        package,
        version,
        from_version: current.to_string(),
        target_dir,
        exe_name: exe.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
        relaunch,
        token,
        wait_pid: std::process::id(),
        resume_music,
    })
}

const WORK: &str = ".bakin-update";

/// A package unpacked next to Bakin, ready to swap in.
#[derive(Debug)]
pub struct Swap {
    pub target_dir: PathBuf,
    new_dir: PathBuf,
    old_dir: PathBuf,
    /// relative paths the package brings
    files: Vec<PathBuf>,
    /// those already swapped (moved aside: true when an old file existed)
    done: Vec<(PathBuf, bool)>,
}

/// Unpacks the package into `<target>/.bakin-update/new` (same drive: the swap is renames only).
/// Every name must stay inside; the exe must be among them. Nothing of Bakin is touched yet.
pub fn stage(package: &Path, target_dir: &Path, exe_name: &str) -> Result<Swap, String> {
    let data = std::fs::read(package).map_err(|e| e.to_string())?;
    stage_data(&data, target_dir, exe_name)
}

/// [`stage`] from the bytes whose signature was checked (B5, QA C589): the helper unpacks what it
/// verified, never the file again (which could have been swapped in between).
pub fn stage_data(data: &[u8], target_dir: &Path, exe_name: &str) -> Result<Swap, String> {
    if !target_dir.is_dir() {
        return Err(crate::i18n::tr("La carpeta de Bakin ya no existe: no se instaló nada.").into_owned());
    }
    let work = target_dir.join(WORK);
    let _ = std::fs::remove_dir_all(&work);
    let (new_dir, old_dir) = (work.join("new"), work.join("old"));
    std::fs::create_dir_all(&new_dir).map_err(|e| e.to_string())?;
    std::fs::create_dir_all(&old_dir).map_err(|e| e.to_string())?;
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(data)).map_err(|_| "el paquete está dañado".to_string())?;
    let fail = |e: String| {
        let _ = std::fs::remove_dir_all(&work);
        e
    };
    let mut files = Vec::new();
    let mut total = 0u64;
    for i in 0..z.len() {
        let mut e = z.by_index(i).map_err(|_| fail("el paquete está dañado".to_string()))?;
        let rel = e.enclosed_name().ok_or_else(|| fail("el paquete tiene un nombre que sale de la carpeta".into()))?;
        // `.BAKIN-UPDATE` is the same folder on Windows; `a:b` would be a stream of `a`
        if rel.components().any(|c| c.as_os_str().eq_ignore_ascii_case(WORK)) || rel.to_string_lossy().contains(':') {
            return Err(fail("el paquete tiene un nombre reservado".into()));
        }
        let out = new_dir.join(&rel);
        if e.is_dir() {
            std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
            continue;
        }
        if let Some(p) = out.parent() {
            std::fs::create_dir_all(p).map_err(|e| fail(e.to_string()))?;
        }
        let mut w = std::fs::File::create(&out).map_err(|e| fail(e.to_string()))?;
        // the real bytes count, not what the header says
        let cap = (4 * MAX_PACKAGE as u64).saturating_sub(total);
        let n = std::io::copy(&mut (&mut e).take(cap + 1), &mut w).map_err(|e| fail(format!("no se pudo desempaquetar ({e})")))?;
        total += n;
        if n > cap {
            return Err(fail("el paquete es demasiado grande".into()));
        }
        files.push(rel);
    }
    if !files.iter().any(|f| f.as_os_str().eq_ignore_ascii_case(exe_name)) {
        let _ = std::fs::remove_dir_all(&work);
        return Err(format!("el paquete no trae {exe_name}"));
    }
    Ok(Swap { target_dir: target_dir.to_path_buf(), new_dir, old_dir, files, done: Vec::new() })
}

impl Swap {
    /// Each file: the old one aside, the new one in. A failure halfway undoes what was done.
    pub fn commit(&mut self) -> Result<(), String> {
        for rel in self.files.clone() {
            let (cur, new, old) = (self.target_dir.join(&rel), self.new_dir.join(&rel), self.old_dir.join(&rel));
            let existed = cur.exists();
            let step = (|| -> std::io::Result<()> {
                if existed {
                    if let Some(p) = old.parent() {
                        std::fs::create_dir_all(p)?;
                    }
                    std::fs::rename(&cur, &old)?;
                }
                if let Some(p) = cur.parent() {
                    std::fs::create_dir_all(p)?;
                }
                match std::fs::rename(&new, &cur) {
                    Ok(()) => Ok(()),
                    Err(e) => {
                        if existed {
                            let _ = std::fs::rename(&old, &cur);
                        }
                        Err(e)
                    }
                }
            })();
            if let Err(e) = step {
                self.rollback();
                return Err(crate::i18n::tr("No se pudo reemplazar {file} ({e}): se dejó todo como estaba.").replace("{file}", &rel.display().to_string()).replace("{e}", &e.to_string()));
            }
            self.done.push((rel, existed));
        }
        Ok(())
    }

    /// Puts every swapped file back (the new ones go; the old ones return).
    pub fn rollback(&mut self) {
        let mut all_back = true;
        while let Some((rel, existed)) = self.done.pop() {
            let cur = self.target_dir.join(&rel);
            let _ = std::fs::remove_file(&cur);
            if existed && std::fs::rename(self.old_dir.join(&rel), &cur).is_err() {
                all_back = false;
            }
        }
        // an old file that couldn't come back stays in `.bakin-update\old` (B5, QA C589): deleting
        // the folder would leave Bakin without it for good
        if all_back {
            let _ = std::fs::remove_dir_all(self.target_dir.join(WORK));
        }
    }

    /// The new Bakin opened: what was kept aside goes.
    pub fn finish(self) {
        let _ = std::fs::remove_dir_all(self.target_dir.join(WORK));
    }
}

/// How the last update ended: a way back leaves `updates/last.json` for the Bakin that opens
/// again to tell (once); a success cleans the package up.
pub fn write_result(data_dir: &Path, ok: bool, from: &str, to: &str, reason: Option<&str>) {
    // a success is told by the new Bakin itself (it opened with `--updated-from`; the helper
    // only knows after that): only a way back leaves a note for the Bakin that opens again
    if !ok {
        let _ = crate::write_json_atomic(&dir(data_dir).join("last.json"), &json!({ "result": "rolled_back", "from": from, "to": to, "reason": reason }), Some(2));
    }
    if ok {
        let mut s = Saved::load(data_dir);
        if let Some((_, file, _)) = s.ready.take() {
            let _ = std::fs::remove_file(dir(data_dir).join(&file));
            let _ = std::fs::remove_file(dir(data_dir).join(format!("{file}.sig")));
        }
        s.failed.retain(|v| v != to);
        let _ = s.save(data_dir);
    } else {
        let mut s = Saved::load(data_dir);
        if !s.failed.iter().any(|v| v == to) {
            s.failed.push(to.to_string());
        }
        let _ = s.save(data_dir);
    }
}

/// The last update's result, taken (read once and removed).
pub fn take_result(data_dir: &Path) -> Option<Value> {
    let p = dir(data_dir).join("last.json");
    let v = std::fs::read_to_string(&p).ok().and_then(|s| serde_json::from_str(&s).ok());
    let _ = std::fs::remove_file(&p);
    v
}

/// What the user reads about the last update (Spanish key, i18n'd).
pub fn result_note(v: &Value) -> Option<String> {
    let to = v.get("to").and_then(Value::as_str).unwrap_or("");
    let from = v.get("from").and_then(Value::as_str).unwrap_or("");
    match v.get("result").and_then(Value::as_str)? {
        "ok" => Some(crate::i18n::tr("Bakin se actualizó a la {to}.").replace("{to}", to)),
        _ => Some(
            crate::i18n::tr("La actualización a la {to} no arrancó: volviste a la {from}, como estaba. {why}")
                .replace("{to}", to)
                .replace("{from}", from)
                .replace("{why}", v.get("reason").and_then(Value::as_str).unwrap_or(""))
                .trim()
                .to_string(),
        ),
    }
}

pub fn ok_marker(data_dir: &Path, token: &str) -> PathBuf {
    let t: String = token.chars().filter(char::is_ascii_alphanumeric).collect();
    dir(data_dir).join(format!("ok-{t}"))
}

#[cfg(test)]
mod tests;
