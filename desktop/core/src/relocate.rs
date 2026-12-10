//! Move Bakin's download folders to another download folder, and back (`bakin/relocate.py`,
//! PLAN-1.0 D3).
//!
//! Only folders Bakin made (a direct child holding its `.bakin-media.json`: a preset's folder,
//! Wallhaven) move; anything else in the old folder stays. On the same drive a folder is renamed;
//! across drives every file is copied, read back and compared by SHA-256 before the original is
//! deleted, so an interrupted or failed move never loses a file. `library-moves.json` keeps the
//! last move (to undo it).

use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use serde_json::{json, Value};
use sha2::{Digest, Sha256};

pub const MEDIA_MARKER: &str = ".bakin-media.json";
/// Suffix of a half-copied folder (cross-drive only).
pub const STAGING: &str = ".bakin-moving";
const SKIP_NAMES: [&str; 1] = [".partial"];
const CHUNK: usize = 1 << 20;

pub fn history_file(app_dir: &Path) -> PathBuf {
    app_dir.join("library-moves.json")
}

pub fn last_move(app_dir: &Path) -> Option<Value> {
    let v: Value = serde_json::from_str(&std::fs::read_to_string(history_file(app_dir)).ok()?).ok()?;
    (v.get("from").is_some_and(crate::queue::truthy) && v.get("to").is_some_and(crate::queue::truthy)).then_some(v)
}

pub fn save_move(app_dir: &Path, record: Option<&Value>) -> std::io::Result<()> {
    let p = history_file(app_dir);
    match record {
        None => {
            let _ = std::fs::remove_file(p);
            Ok(())
        }
        Some(r) => crate::write_json_atomic(&p, r, Some(1)),
    }
}

/// Bakin's folders in `root`.
pub fn accounts(root: &Path) -> Vec<PathBuf> {
    let Ok(rd) = std::fs::read_dir(root) else { return vec![] };
    let mut v: Vec<PathBuf> = rd
        .flatten()
        .map(|e| e.path())
        .filter(|d| d.is_dir() && !d.to_string_lossy().ends_with(STAGING) && d.join(MEDIA_MARKER).is_file())
        .collect();
    v.sort();
    v
}

fn walk(d: &Path, f: &mut dyn FnMut(&Path, &Path)) {
    let mut stack = vec![d.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        for e in rd.flatten() {
            let p = e.path();
            let name = e.file_name().to_string_lossy().into_owned();
            if SKIP_NAMES.contains(&name.as_str()) {
                continue;
            }
            if p.is_dir() {
                stack.push(p);
            } else {
                f(&dir, &p);
            }
        }
    }
}

/// (files, bytes) of a folder.
pub fn folder_size(d: &Path) -> (u64, u64) {
    let (mut files, mut size) = (0, 0);
    walk(d, &mut |_, p| {
        if let Ok(m) = std::fs::metadata(p) {
            size += m.len();
            files += 1;
        }
    });
    (files, size)
}

/// Why moving src's folders into dst isn't allowed, or None.
pub fn check_target(src: &Path, dst: &Path, app_dir: &Path) -> Option<String> {
    if src == dst {
        return Some("Es la misma carpeta.".into());
    }
    if crate::paths::is_private(dst, app_dir) {
        return Some("La carpeta de descargas no puede estar dentro de los datos privados de Bakin.".into());
    }
    for acc in accounts(src) {
        if dst == acc || crate::paths::is_inside(dst, &acc) {
            return Some(format!("La carpeta nueva está dentro de la del perfil {}.", acc.file_name().unwrap_or_default().to_string_lossy()));
        }
    }
    None
}

/// What a move did.
#[derive(Debug, Default, PartialEq)]
pub struct MoveResult {
    pub moved: Vec<String>,
    /// `{"folder", "reason"}`.
    pub skipped: Vec<Value>,
    pub bytes: u64,
}

/// How a folder moves: a rename, or (it failed as across drives) a verified copy.
pub trait Mover {
    fn rename(&self, a: &Path, b: &Path) -> std::io::Result<()>;
    fn sha256(&self, p: &Path) -> std::io::Result<String> {
        sha256(p)
    }
}

/// The real one.
pub struct Fs;
impl Mover for Fs {
    fn rename(&self, a: &Path, b: &Path) -> std::io::Result<()> {
        std::fs::rename(a, b)
    }
}

fn cross_drive(e: &std::io::Error) -> bool {
    // ERROR_NOT_SAME_DEVICE (17) on Windows, EXDEV (18) elsewhere
    e.kind() == std::io::ErrorKind::CrossesDevices || matches!(e.raw_os_error(), Some(17) | Some(18))
}

/// Move src's folders (all, or just `folders`) into dst.
pub fn move_accounts(src: &Path, dst: &Path, folders: Option<&[String]>, progress: &dyn Fn(Value), mover: &dyn Mover) -> MoveResult {
    let todo: Vec<PathBuf> = accounts(src).into_iter().filter(|d| folders.is_none_or(|f| f.iter().any(|x| d.file_name().is_some_and(|n| n.to_string_lossy() == *x)))).collect();
    let sizes: Vec<u64> = todo.iter().map(|d| folder_size(d).1).collect();
    let total: u64 = sizes.iter().sum();
    let mut result = MoveResult::default();
    let _ = std::fs::create_dir_all(dst);
    let mut done = 0;
    for (i, acc) in todo.iter().enumerate() {
        let name = acc.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let target = dst.join(&name);
        let base = |d: u64| json!({"index": i + 1, "count": todo.len(), "folder": name, "total": total, "done": d});
        progress(base(done));
        if target.exists() {
            result.skipped.push(json!({"folder": name, "reason": "ya existe una carpeta con ese nombre en el destino"}));
            done += sizes[i];
            continue;
        }
        let r = match mover.rename(acc, &target) {
            Ok(()) => Ok(()),
            Err(e) if cross_drive(&e) => copy_verified(acc, &target, &|n| progress(base(done + n)), mover).and_then(|_| std::fs::remove_dir_all(acc)),
            Err(e) => Err(e),
        };
        match r {
            Ok(()) => {
                result.moved.push(name.clone());
                result.bytes += sizes[i];
            }
            Err(e) => result.skipped.push(json!({"folder": name, "reason": format!("{e}")})),
        }
        done += sizes[i];
        progress(base(done));
    }
    result
}

fn copy_verified(src: &Path, fin: &Path, progress: &dyn Fn(u64), mover: &dyn Mover) -> std::io::Result<()> {
    let staging = fin.with_file_name(format!("{}{STAGING}", fin.file_name().unwrap_or_default().to_string_lossy()));
    if staging.exists() {
        std::fs::remove_dir_all(&staging)?; // left by an earlier interrupted copy
    }
    let r = (|| -> std::io::Result<()> {
        std::fs::create_dir_all(&staging)?;
        let mut copied = 0u64;
        let mut err: Option<std::io::Error> = None;
        let mut files: Vec<PathBuf> = Vec::new();
        walk(src, &mut |_, p| files.push(p.to_path_buf()));
        files.sort();
        for a in files {
            let rel = a.strip_prefix(src).unwrap_or(&a).to_path_buf();
            let b = staging.join(&rel);
            if let Some(parent) = b.parent() {
                std::fs::create_dir_all(parent)?;
            }
            let digest = copy_file(&a, &b)?;
            if mover.sha256(&b)? != digest {
                err = Some(std::io::Error::other(format!("la copia de {} no coincide con el original", rel.display())));
                break;
            }
            if let Ok(m) = std::fs::metadata(&a).and_then(|m| m.modified()) {
                let _ = std::fs::File::options().write(true).open(&b).and_then(|f| f.set_modified(m));
            }
            copied += std::fs::metadata(&b).map(|m| m.len()).unwrap_or(0);
            progress(copied);
        }
        if let Some(e) = err {
            return Err(e);
        }
        std::fs::rename(&staging, fin)
    })();
    if r.is_err() {
        let _ = std::fs::remove_dir_all(&staging);
    }
    r
}

fn copy_file(a: &Path, b: &Path) -> std::io::Result<String> {
    let mut h = Sha256::new();
    let mut fa = std::fs::File::open(a)?;
    let mut fb = std::fs::File::create(b)?;
    let mut buf = vec![0u8; CHUNK];
    loop {
        let n = fa.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
        fb.write_all(&buf[..n])?;
    }
    fb.sync_all()?;
    Ok(hex(&h.finalize()))
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

pub fn sha256(p: &Path) -> std::io::Result<String> {
    let mut h = Sha256::new();
    let mut f = std::fs::File::open(p)?;
    let mut buf = vec![0u8; CHUNK];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(hex(&h.finalize()))
}

pub fn new_record(src: &Path, dst: &Path, moved: &[String]) -> Value {
    json!({"from": src.display().to_string(), "to": dst.display().to_string(), "folders": moved,
        "at": chrono::Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string()})
}
