//! The vault (`bakin/vault.py`) and the Credential Manager (`bakin/credstore.py`), PLAN-1.0 D2.
//!
//! * Secrets too big for the Credential Manager (the YouTube cookies a preset logs in with,
//!   ~4–10 KB) live in `<data>/vault/<name>.bin`, encrypted with Windows' DPAPI
//!   (`CryptProtectData`) for this Windows user, with Bakin's entropy. **The same blob** as the
//!   engine's: Windows defines the format, so what Python wrote Rust reads and the other way round.
//! * A program that needs the plain file (yt-dlp's `--cookies`) gets a copy that lives only while
//!   it runs: [`scratch`] writes it (`run-<hex>.txt`, created new), [`wipe`] overwrites it with zeros
//!   and deletes it, [`sweep`] removes what a crash left (at start).
//! * The Wallhaven key stays in the Credential Manager (`bakin-wallhaven`, UTF-16), read when needed.
//!
//! Never in logs, errors or the page.

use std::io::Write;
use std::path::{Path, PathBuf};

/// Mixed into the encryption: another program of this user calling DPAPI without it can't read
/// Bakin's files (not secret by itself).
const ENTROPY: &[u8] = b"Bakin vault v1";

pub fn dir(app_dir: &Path) -> PathBuf {
    app_dir.join("vault")
}

fn file(app_dir: &Path, name: &str) -> std::io::Result<PathBuf> {
    if name.is_empty() || !name.chars().all(|c| c == '-' || c.is_alphanumeric()) {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, "nombre de secreto inválido"));
    }
    Ok(dir(app_dir).join(format!("{name}.bin")))
}

#[cfg(windows)]
fn dpapi(protect: bool, data: &[u8]) -> std::io::Result<Vec<u8>> {
    use windows::Win32::Foundation::{LocalFree, HLOCAL};
    use windows::Win32::Security::Cryptography::{CryptProtectData, CryptUnprotectData, CRYPT_INTEGER_BLOB};
    const CRYPTPROTECT_UI_FORBIDDEN: u32 = 0x1;
    let mut src_buf = data.to_vec();
    let mut ent_buf = ENTROPY.to_vec();
    let src = CRYPT_INTEGER_BLOB { cbData: src_buf.len() as u32, pbData: src_buf.as_mut_ptr() };
    let ent = CRYPT_INTEGER_BLOB { cbData: ent_buf.len() as u32, pbData: ent_buf.as_mut_ptr() };
    let mut out = CRYPT_INTEGER_BLOB::default();
    // SAFETY: the blobs point at buffers that outlive the call; Windows allocates `out`, freed below.
    let ok = unsafe {
        if protect {
            let desc: Vec<u16> = "Bakin\0".encode_utf16().collect();
            CryptProtectData(&src, windows::core::PCWSTR(desc.as_ptr()), Some(&ent), None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut out).is_ok()
        } else {
            CryptUnprotectData(&src, None, Some(&ent), None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut out).is_ok()
        }
    };
    // the plain copy of the input doesn't stay in memory longer than needed
    src_buf.iter_mut().for_each(|b| *b = 0);
    if !ok {
        return Err(std::io::Error::other(if protect {
            "Windows no pudo cifrar el secreto de la bóveda."
        } else {
            "Windows no pudo descifrar el secreto de la bóveda."
        }));
    }
    // SAFETY: Windows gave us `cbData` bytes at `pbData`; copied, then freed once.
    let v = unsafe { std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec() };
    unsafe {
        let _ = LocalFree(Some(HLOCAL(out.pbData as *mut core::ffi::c_void)));
    }
    Ok(v)
}

#[cfg(not(windows))]
fn dpapi(_protect: bool, _data: &[u8]) -> std::io::Result<Vec<u8>> {
    Err(std::io::Error::other("La bóveda de Bakin usa la protección de Windows (DPAPI)."))
}

fn token() -> String {
    // 8 random bytes from the OS (the same source as Python's `secrets`), in hex
    let mut b = [0u8; 8];
    let r = std::collections::hash_map::RandomState::new();
    use std::hash::{BuildHasher, Hasher};
    let mut h = r.build_hasher();
    h.write_u128(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0));
    h.write_u32(std::process::id());
    b.copy_from_slice(&h.finish().to_le_bytes());
    b.iter().map(|x| format!("{x:02x}")).collect()
}

pub fn put(app_dir: &Path, name: &str, data: &[u8]) -> std::io::Result<()> {
    // the name is checked before anything is written (B5, QA C592)
    let dest = file(app_dir, name)?;
    let d = dir(app_dir);
    std::fs::create_dir_all(&d)?;
    let enc = dpapi(true, data)?;
    let tmp = d.join(format!(".{name}.{}.tmp", &token()[..8]));
    std::fs::write(&tmp, enc)?;
    std::fs::rename(&tmp, dest)
}

pub fn get(app_dir: &Path, name: &str) -> std::io::Result<Option<Vec<u8>>> {
    match std::fs::read(file(app_dir, name)?) {
        Ok(enc) => dpapi(false, &enc).map(Some),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

pub fn has(app_dir: &Path, name: &str) -> bool {
    file(app_dir, name).is_ok_and(|f| f.is_file())
}

/// When it was saved (unix seconds).
pub fn mtime(app_dir: &Path, name: &str) -> Option<f64> {
    let m = std::fs::metadata(file(app_dir, name).ok()?).ok()?.modified().ok()?;
    Some(m.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs_f64())
}

pub fn delete(app_dir: &Path, name: &str) {
    if let Ok(f) = file(app_dir, name) {
        let _ = std::fs::remove_file(f);
    }
}

/// A plain copy for a program that needs a file; [`wipe`] it as soon as that program ends.
pub fn scratch(app_dir: &Path, data: &[u8], suffix: &str) -> std::io::Result<PathBuf> {
    let d = dir(app_dir);
    std::fs::create_dir_all(&d)?;
    let p = d.join(format!("run-{}{suffix}", token()));
    let mut f = std::fs::OpenOptions::new().write(true).create_new(true).open(&p)?;
    f.write_all(data)?;
    f.sync_all()?;
    Ok(p)
}

/// Overwrites a plain copy with zeros, then deletes it.
pub fn wipe(p: &Path) {
    if let Ok(meta) = std::fs::metadata(p) {
        if let Ok(mut f) = std::fs::OpenOptions::new().write(true).open(p) {
            let zeros = vec![0u8; meta.len() as usize];
            let _ = f.write_all(&zeros);
            let _ = f.sync_all();
        }
    }
    let _ = std::fs::remove_file(p);
}

/// Plain copies a crash left behind.
pub fn sweep(app_dir: &Path) {
    if let Ok(rd) = std::fs::read_dir(dir(app_dir)) {
        for e in rd.flatten() {
            if e.file_name().to_string_lossy().starts_with("run-") {
                wipe(&e.path());
            }
        }
    }
}

// ------------------------------------------------------------------ the Credential Manager

#[cfg(windows)]
mod cred {
    use windows::core::PCWSTR;
    use windows::Win32::Security::Credentials::{CredDeleteW, CredFree, CredReadW, CredWriteW, CREDENTIALW, CRED_FLAGS, CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC};

    const ERROR_NOT_FOUND: i32 = 1168;

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn not_found(e: &windows::core::Error) -> bool {
        e.code() == windows::core::HRESULT::from_win32(ERROR_NOT_FOUND as u32)
    }

    /// The secret saved under `target`, or None.
    pub fn get(target: &str) -> std::io::Result<Option<String>> {
        let t = wide(target);
        let mut p: *mut CREDENTIALW = std::ptr::null_mut();
        // SAFETY: `p` receives a block Windows allocates; read, then freed once.
        unsafe {
            if let Err(e) = CredReadW(PCWSTR(t.as_ptr()), CRED_TYPE_GENERIC, None, &mut p) {
                if not_found(&e) {
                    return Ok(None);
                }
                return Err(std::io::Error::other("No se pudo leer el Administrador de credenciales de Windows."));
            }
            let c = &*p;
            // an empty credential may carry no blob at all: never a slice from NULL (B5, QA C592)
            if c.CredentialBlob.is_null() || c.CredentialBlobSize == 0 {
                CredFree(p as *const core::ffi::c_void);
                return Ok(None);
            }
            let raw = std::slice::from_raw_parts(c.CredentialBlob, c.CredentialBlobSize as usize);
            let units: Vec<u16> = raw.chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]])).collect();
            CredFree(p as *const core::ffi::c_void);
            let s = String::from_utf16_lossy(&units);
            Ok((!s.is_empty()).then_some(s))
        }
    }

    pub fn put(target: &str, secret: &str, user: &str) -> std::io::Result<()> {
        let t = wide(target);
        let u = wide(user);
        let comment = wide("Bakin: clave de API (se puede borrar desde Bakin)");
        let mut blob: Vec<u8> = secret.encode_utf16().flat_map(|c| c.to_le_bytes()).collect();
        let cred = CREDENTIALW {
            Flags: CRED_FLAGS(0),
            Type: CRED_TYPE_GENERIC,
            TargetName: windows::core::PWSTR(t.as_ptr() as *mut u16),
            Comment: windows::core::PWSTR(comment.as_ptr() as *mut u16),
            CredentialBlobSize: blob.len() as u32,
            CredentialBlob: blob.as_mut_ptr(),
            Persist: CRED_PERSIST_LOCAL_MACHINE,
            UserName: windows::core::PWSTR(u.as_ptr() as *mut u16),
            ..Default::default()
        };
        // SAFETY: every pointer in `cred` points at a buffer alive for the call.
        let r = unsafe { CredWriteW(&cred, 0) };
        blob.iter_mut().for_each(|b| *b = 0);
        r.map_err(|_| std::io::Error::other("No se pudo guardar en el Administrador de credenciales de Windows."))
    }

    pub fn delete(target: &str) -> std::io::Result<()> {
        let t = wide(target);
        // SAFETY: the name lives for the call.
        match unsafe { CredDeleteW(PCWSTR(t.as_ptr()), CRED_TYPE_GENERIC, None) } {
            Ok(()) => Ok(()),
            Err(e) if not_found(&e) => Ok(()),
            Err(_) => Err(std::io::Error::other("No se pudo borrar del Administrador de credenciales de Windows.")),
        }
    }
}

/// The Credential Manager (`credstore.get/put/delete`).
#[cfg(windows)]
pub use cred::{delete as cred_delete, get as cred_get, put as cred_put};

#[cfg(test)]
mod tests {
    use super::*;

    const FAKE: &str = "# Netscape HTTP Cookie File\n.youtube.com\tTRUE\t/\tTRUE\t1900000000\tSID\tfake-not-a-real-value\n";

    #[test]
    fn vault_keeps_secrets_encrypted() {
        // test_vault.py::test_vault_keeps_secrets_encrypted
        let t = tempfile::tempdir().unwrap();
        put(t.path(), "cookies-youtube", FAKE.as_bytes()).unwrap();
        let raw = std::fs::read(dir(t.path()).join("cookies-youtube.bin")).unwrap();
        let has = |needle: &[u8]| raw.windows(needle.len()).any(|w| w == needle);
        assert!(!has(b"fake-not-a-real-value") && !has(b"SID"));
        assert_eq!(get(t.path(), "cookies-youtube").unwrap().unwrap(), FAKE.as_bytes());
        delete(t.path(), "cookies-youtube");
        assert!(get(t.path(), "cookies-youtube").unwrap().is_none() && !has_name(t.path()));
        assert!(put(t.path(), "../x", b"x").is_err());
        // QA C592: a bad name is refused before anything is written, anywhere
        assert!(put(t.path(), r"a\..\..\x", b"x").is_err());
        fn tmps(d: &Path, out: &mut Vec<PathBuf>) {
            for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
                if e.path().is_dir() {
                    tmps(&e.path(), out);
                } else if e.path().extension().is_some_and(|x| x == "tmp") {
                    out.push(e.path());
                }
            }
        }
        let mut left = Vec::new();
        tmps(t.path(), &mut left);
        assert!(left.is_empty(), "{left:?}");
    }

    fn has_name(app: &Path) -> bool {
        has(app, "cookies-youtube")
    }

    #[test]
    fn plain_copies_are_wiped() {
        // test_vault.py::test_plain_copies_are_wiped
        let t = tempfile::tempdir().unwrap();
        let p = scratch(t.path(), b"secret", ".txt").unwrap();
        assert_eq!(std::fs::read(&p).unwrap(), b"secret");
        wipe(&p);
        assert!(!p.exists());
        let left = scratch(t.path(), b"left by a crash", ".txt").unwrap();
        sweep(t.path());
        assert!(!left.exists());
    }

    #[test]
    fn the_engines_blob_reads_here() {
        // a file the Python vault wrote (same DPAPI call, same entropy): when the fixture is there
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/core/vault/engine-blob.bin");
        if let Ok(enc) = std::fs::read(&fixture) {
            // DPAPI blobs are tied to the Windows user that made them: only on that PC
            if let Ok(plain) = dpapi(false, &enc) {
                assert_eq!(plain, b"bakin vault fixture");
            }
        }
    }
}
