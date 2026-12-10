//! The Windows Recycle Bin (PLAN-1.0 I4), as `bakin/library.py` uses it: deleting sends a
//! file there, never deletes it outright; restoring puts it back from there.
//!
//! * [`send`]: `IFileOperation` with `FOF_ALLOWUNDO` (+ `FOFX_RECYCLEONDELETE`), silent, no
//!   dialogs. Only on a fixed drive: a network share or most removable drives have no
//!   Recycle Bin and Windows would delete for good, so Bakin refuses (same text as Python).
//! * [`recycle_bin_index`]: the `$I` files of a drive's `$Recycle.Bin` (versions 1 and 2:
//!   size, deletion time, original path), read once for a whole list; the most recent
//!   deletion of a path wins. [`restore`] renames its `$R` back and drops the `$I`.
//! * **`BAKIN_FAKE_BIN`** (tests, the smoke): a folder that plays the Recycle Bin in the same
//!   `$I`/`$R` format. [`send`] moves the file there instead and every drive's bin is that
//!   folder. Tests never touch the user's Recycle Bin.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// The fake bin's user folder (a real bin has one per user SID).
const FAKE_SID: &str = "S-1-5-21-bakin-fake";

/// `BAKIN_FAKE_BIN`, if set (and not empty).
pub fn fake_bin_from_env() -> Option<PathBuf> {
    std::env::var_os("BAKIN_FAKE_BIN").filter(|v| !v.is_empty()).map(PathBuf::from)
}

/// The drive part of a path as Python's `Path.drive` gives it: `C:` or `\\server\share`.
pub fn drive(path: &Path) -> String {
    let s = crate::ids::path_str(path);
    if let Some(rest) = s.strip_prefix(r"\\") {
        let mut parts = rest.splitn(3, '\\');
        let (server, share) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""));
        if !server.is_empty() && !share.is_empty() {
            return format!(r"\\{server}\{share}");
        }
        return String::new();
    }
    let b = s.as_bytes();
    if b.len() >= 2 && b[1] == b':' && b[0].is_ascii_alphabetic() {
        return s[..2].to_string();
    }
    String::new()
}

/// A fixed local drive (`GetDriveTypeW == DRIVE_FIXED`); never a network share.
pub fn is_fixed_drive(path: &Path) -> bool {
    let d = drive(path);
    if d.is_empty() || d.starts_with(r"\\") {
        return false;
    }
    #[cfg(windows)]
    {
        use windows::core::PCWSTR;
        use windows::Win32::Storage::FileSystem::GetDriveTypeW;
        let wide: Vec<u16> = format!("{d}\\").encode_utf16().chain([0]).collect();
        // SAFETY: a NUL-terminated string that outlives the call.
        unsafe { GetDriveTypeW(PCWSTR(wide.as_ptr())) == 3 } // DRIVE_FIXED
    }
    #[cfg(not(windows))]
    {
        false
    }
}

/// The Recycle Bin of the drive a file was on (`library.bin_root_of`), or the fake one.
pub fn bin_root_of(original: &Path, fake: Option<&Path>) -> PathBuf {
    match fake {
        Some(f) => f.to_path_buf(),
        None => PathBuf::from(format!("{}\\$Recycle.Bin", drive(original))),
    }
}

/// `library.send_to_recycle_bin`: one file to the Recycle Bin. The error is the text the
/// engine shows («esta unidad no tiene Papelera…»). `fake`: the test bin.
pub fn send(path: &Path, fake: Option<&Path>) -> Result<(), String> {
    if let Some(bin) = fake {
        return send_fake(path, bin);
    }
    if !is_fixed_drive(path) {
        return Err("esta unidad no tiene Papelera de reciclaje; no se borró".into());
    }
    send_real(path)?;
    if path.exists() {
        return Err("sigue en su lugar".into());
    }
    Ok(())
}

#[cfg(windows)]
fn send_real(path: &Path) -> Result<(), String> {
    // COM on a thread of its own: whatever apartment the caller's thread is in doesn't matter
    let path = path.to_path_buf();
    std::thread::spawn(move || file_operation_delete(&path))
        .join()
        .unwrap_or_else(|_| Err("Windows no pudo enviarlo a la Papelera (código -1)".into()))
}

#[cfg(windows)]
fn file_operation_delete(path: &Path) -> Result<(), String> {
    use windows::core::{HSTRING, PCWSTR};
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_ALL, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE};
    use windows::Win32::UI::Shell::{
        FileOperation, IFileOperation, IShellItem, SHCreateItemFromParsingName, FOFX_RECYCLEONDELETE, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI,
        FOF_SILENT, FOF_WANTNUKEWARNING,
    };
    let code = |e: windows::core::Error| format!("Windows no pudo enviarlo a la Papelera (código {})", e.code().0);
    // SAFETY: COM initialised on this (new) thread and released before it ends; every pointer
    // passed lives through its call.
    unsafe {
        let init = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE);
        let result = (|| -> Result<(), String> {
            let op: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL).map_err(code)?;
            let flags = FOF_ALLOWUNDO.0 as u32 | FOF_NOCONFIRMATION.0 as u32 | FOF_SILENT.0 as u32 | FOF_NOERRORUI.0 as u32
                | FOF_WANTNUKEWARNING.0 as u32 | FOFX_RECYCLEONDELETE.0;
            op.SetOperationFlags(windows::Win32::UI::Shell::FILEOPERATION_FLAGS(flags)).map_err(code)?;
            let wide = HSTRING::from(path.as_os_str());
            let item: IShellItem = SHCreateItemFromParsingName(PCWSTR(wide.as_ptr()), None).map_err(code)?;
            op.DeleteItem(&item, None).map_err(code)?;
            op.PerformOperations().map_err(code)?;
            if op.GetAnyOperationsAborted().map_err(code)?.as_bool() {
                return Err("Windows no pudo enviarlo a la Papelera (código 0)".into());
            }
            Ok(())
        })();
        if init.is_ok() {
            CoUninitialize();
        }
        result
    }
}

#[cfg(not(windows))]
fn send_real(_: &Path) -> Result<(), String> {
    Err("esta unidad no tiene Papelera de reciclaje; no se borró".into())
}

/// The fake bin: a `$I` (version 2) and the file renamed to `$R`, as Windows does.
fn send_fake(path: &Path, bin: &Path) -> Result<(), String> {
    let meta = std::fs::metadata(path).map_err(|e| e.to_string())?;
    let sid = bin.join(FAKE_SID);
    std::fs::create_dir_all(&sid).map_err(|e| e.to_string())?;
    let ext = path.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    let mut n = now.as_nanos() as u64;
    let name = loop {
        let name = format!("{:06X}{ext}", n % 0xFF_FFFF);
        if !sid.join(format!("$R{name}")).exists() && !sid.join(format!("$I{name}")).exists() {
            break name;
        }
        n = n.wrapping_add(1);
    };
    let original = crate::ids::path_str(path);
    // FILETIME: 100 ns since 1601
    let filetime = (now.as_nanos() / 100) as i64 + 116_444_736_000_000_000;
    let mut info = Vec::new();
    info.extend(2i64.to_le_bytes());
    info.extend((meta.len() as i64).to_le_bytes());
    info.extend(filetime.to_le_bytes());
    info.extend((original.encode_utf16().count() as i32 + 1).to_le_bytes());
    info.extend(original.encode_utf16().chain([0]).flat_map(u16::to_le_bytes));
    std::fs::write(sid.join(format!("$I{name}")), info).map_err(|e| e.to_string())?;
    if let Err(e) = move_file(path, &sid.join(format!("$R{name}"))) {
        let _ = std::fs::remove_file(sid.join(format!("$I{name}")));
        return Err(e.to_string());
    }
    Ok(())
}

/// A rename, or copy + delete across volumes.
fn move_file(from: &Path, to: &Path) -> std::io::Result<()> {
    if std::fs::rename(from, to).is_ok() {
        return Ok(());
    }
    std::fs::copy(from, to)?;
    std::fs::remove_file(from)
}

/// `library._read_info`: the original path and deletion time of a `$I` file.
pub fn read_info(i_file: &Path) -> Option<(String, i64)> {
    let raw = std::fs::read(i_file).ok()?;
    let q = |at: usize| raw.get(at..at + 8).map(|b| i64::from_le_bytes(b.try_into().unwrap()));
    let (version, deleted) = (q(0)?, q(16)?);
    let utf16 = |bytes: &[u8]| -> Option<String> {
        let units: Vec<u16> = bytes.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        String::from_utf16(&units).ok()
    };
    let original = match version {
        2 => {
            let n = i32::from_le_bytes(raw.get(24..28)?.try_into().unwrap());
            // Python's slice stops at the end of the file; an odd byte left is a decode error
            let end = (28 + 2 * n.max(0) as usize).min(raw.len());
            if (end - 28) % 2 == 1 {
                return None;
            }
            utf16(&raw[28..end])?
        }
        1 => {
            let end = (24 + 520).min(raw.len());
            utf16(&raw[24..24 + (end - 24) / 2 * 2])?
        }
        _ => return None,
    };
    Some((original.split('\0').next().unwrap_or("").to_string(), deleted))
}

/// `library.recycle_bin_index`: every file in a drive's Recycle Bin by its original path in
/// lower case (the most recently deleted one if several), with its `$R` file.
pub fn recycle_bin_index(bin_root: &Path) -> HashMap<String, PathBuf> {
    let mut best: HashMap<String, (i64, PathBuf)> = HashMap::new();
    let Ok(sids) = std::fs::read_dir(bin_root) else { return HashMap::new() };
    for sid in sids.flatten() {
        if !sid.path().is_dir() {
            continue;
        }
        let Ok(files) = std::fs::read_dir(sid.path()) else { continue }; // another user's bin
        for f in files.flatten() {
            let name = f.file_name().to_string_lossy().into_owned();
            let Some(rest) = name.strip_prefix("$I") else { continue };
            let Some((original, deleted)) = read_info(&f.path()) else { continue };
            let key = original.to_lowercase();
            if best.get(&key).is_some_and(|(at, _)| *at >= deleted) {
                continue;
            }
            let data = sid.path().join(format!("$R{rest}"));
            if data.exists() {
                best.insert(key, (deleted, data));
            }
        }
    }
    best.into_iter().map(|(k, (_, p))| (k, p)).collect()
}

/// `library.find_in_recycle_bin`: the `$R` file holding `original`.
pub fn find(original: &Path, bin_root: &Path) -> Option<PathBuf> {
    recycle_bin_index(bin_root).remove(&crate::ids::path_str(original).to_lowercase())
}

/// `library.restore_from_recycle_bin`: the file back where it was.
pub fn restore(original: &Path, bin_root: &Path) -> Result<(), String> {
    if original.exists() {
        return Err("ya hay un archivo en esa ubicación".into());
    }
    let Some(data) = find(original, bin_root) else {
        return Err("ya no está en la Papelera de Windows (¿se vació?)".into());
    };
    if let Some(parent) = original.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    move_file(&data, original).map_err(|e| e.to_string())?;
    let name = data.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    if let Some(rest) = name.strip_prefix("$R") {
        let _ = std::fs::remove_file(data.with_file_name(format!("$I{rest}")));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drives_like_python() {
        assert_eq!(drive(Path::new(r"C:\Fotos\a.jpg")), "C:");
        assert_eq!(drive(Path::new(r"\\server\share\x.jpg")), r"\\server\share");
        assert_eq!(drive(Path::new("relativa")), "");
        assert_eq!(bin_root_of(Path::new(r"D:\x\y.jpg"), None), PathBuf::from(r"D:\$Recycle.Bin"));
        assert!(!is_fixed_drive(Path::new(r"\\server\share\x.jpg")));
    }

    #[test]
    fn the_fake_bin_round_trips() {
        let t = tempfile::tempdir().unwrap();
        let f = t.path().join("Fotos").join("a ñ.jpg");
        std::fs::create_dir_all(f.parent().unwrap()).unwrap();
        std::fs::write(&f, b"pixels").unwrap();
        let bin = t.path().join("bin");
        send(&f, Some(&bin)).unwrap();
        assert!(!f.exists());
        let idx = recycle_bin_index(&bin);
        assert_eq!(idx.len(), 1);
        assert!(idx.contains_key(&crate::ids::path_str(&f).to_lowercase()));
        // a file sits there again: restoring refuses to overwrite it
        std::fs::write(&f, b"other").unwrap();
        assert_eq!(restore(&f, &bin).unwrap_err(), "ya hay un archivo en esa ubicación");
        std::fs::remove_file(&f).unwrap();
        restore(&f, &bin).unwrap();
        assert_eq!(std::fs::read(&f).unwrap(), b"pixels");
        assert!(std::fs::read_dir(bin.join(FAKE_SID)).unwrap().next().is_none());
        assert_eq!(restore(&f.with_file_name("b.jpg"), &bin).unwrap_err(), "ya no está en la Papelera de Windows (¿se vació?)");
    }

    #[test]
    fn broken_info_files_are_skipped() {
        let t = tempfile::tempdir().unwrap();
        let sid = t.path().join("S-1");
        std::fs::create_dir_all(&sid).unwrap();
        std::fs::write(sid.join("$IZZZ.jpg"), b"short").unwrap();
        std::fs::write(sid.join("$RZZZ.jpg"), b"x").unwrap();
        let mut v3 = 3i64.to_le_bytes().to_vec();
        v3.extend([0u8; 40]);
        std::fs::write(sid.join("$IYYY.jpg"), v3).unwrap();
        assert!(recycle_bin_index(t.path()).is_empty());
        assert!(read_info(&sid.join("$IZZZ.jpg")).is_none());
    }
}
