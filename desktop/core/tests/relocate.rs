//! tests/test_relocate.py, ported (PLAN-1.0 D8): only Bakin's folders move, byte-identical on the
//! same drive and across drives (copy, read back, SHA-256), a failed copy keeps the original.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use bakin_core::relocate::{self as r, Fs, Mover};

fn make_account(root: &Path, name: &str, photos: usize) -> PathBuf {
    let d = root.join(name);
    std::fs::create_dir_all(d.join("2026").join("01")).unwrap();
    std::fs::write(d.join(r::MEDIA_MARKER), r#"{"preset": "Wallhaven"}"#).unwrap();
    for i in 0..photos {
        let bytes: Vec<u8> = (0..5000 + i).map(|x| ((x * 31 + i * 7) % 251) as u8).collect();
        std::fs::write(d.join("2026").join("01").join(format!("p{i}.jpg")), bytes).unwrap();
    }
    d
}

fn snapshot(d: &Path) -> BTreeMap<String, Vec<u8>> {
    let mut out = BTreeMap::new();
    let mut stack = vec![d.to_path_buf()];
    while let Some(x) = stack.pop() {
        for e in std::fs::read_dir(&x).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
            } else {
                out.insert(p.strip_prefix(d).unwrap().to_string_lossy().replace('\\', "/"), std::fs::read(&p).unwrap());
            }
        }
    }
    out
}

/// Folder renames fail like they do between two drives.
struct CrossDrive;
impl Mover for CrossDrive {
    fn rename(&self, a: &Path, b: &Path) -> std::io::Result<()> {
        if a.is_dir() && !a.to_string_lossy().ends_with(r::STAGING) {
            return Err(std::io::Error::from_raw_os_error(17)); // ERROR_NOT_SAME_DEVICE
        }
        std::fs::rename(a, b)
    }
}

/// …and every read-back «differs».
struct BadCopy;
impl Mover for BadCopy {
    fn rename(&self, a: &Path, b: &Path) -> std::io::Result<()> {
        CrossDrive.rename(a, b)
    }
    fn sha256(&self, _: &Path) -> std::io::Result<String> {
        Ok("0".repeat(64))
    }
}

fn moves_only_account_folders_byte_identical(mover: &dyn Mover) {
    let t = tempfile::tempdir().unwrap();
    let (old, new) = (t.path().join("old"), t.path().join("new"));
    let a = make_account(&old, "alice", 3);
    let before = snapshot(&a);
    std::fs::write(old.join("vacation.jpg"), b"user's own file").unwrap(); // not Bakin's: stays
    std::fs::create_dir_all(old.join("notes")).unwrap();
    let res = r::move_accounts(&old, &new, None, &|_| {}, mover);
    assert_eq!(res.moved, ["alice"]);
    assert!(res.skipped.is_empty(), "{:?}", res.skipped);
    assert_eq!(snapshot(&new.join("alice")), before);
    assert!(!a.exists());
    assert_eq!(std::fs::read(old.join("vacation.jpg")).unwrap(), b"user's own file");
    assert!(old.join("notes").is_dir());
    assert!(!std::fs::read_dir(&new).unwrap().flatten().any(|e| e.file_name().to_string_lossy().ends_with(r::STAGING)));
}

#[test]
fn moves_on_the_same_drive() {
    moves_only_account_folders_byte_identical(&Fs);
}

#[test]
fn moves_across_drives() {
    moves_only_account_folders_byte_identical(&CrossDrive);
}

#[test]
fn existing_folder_at_destination_is_not_overwritten() {
    let t = tempfile::tempdir().unwrap();
    let (old, new) = (t.path().join("old"), t.path().join("new"));
    make_account(&old, "alice", 3);
    std::fs::create_dir_all(new.join("alice")).unwrap();
    std::fs::write(new.join("alice").join("keep.txt"), "x").unwrap();
    let res = r::move_accounts(&old, &new, None, &|_| {}, &Fs);
    assert!(res.moved.is_empty());
    assert_eq!(res.skipped[0]["folder"], "alice");
    assert!(old.join("alice").join(r::MEDIA_MARKER).is_file() && new.join("alice").join("keep.txt").is_file());
}

#[test]
fn failed_copy_keeps_the_original() {
    let t = tempfile::tempdir().unwrap();
    let (old, new) = (t.path().join("old"), t.path().join("new"));
    let a = make_account(&old, "alice", 3);
    let before = snapshot(&a);
    let res = r::move_accounts(&old, &new, None, &|_| {}, &BadCopy);
    assert!(res.moved.is_empty());
    assert!(res.skipped[0]["reason"].as_str().unwrap().contains("no coincide"));
    assert_eq!(snapshot(&a), before);
    assert!(!new.join("alice").exists());
    assert!(!std::fs::read_dir(&new).unwrap().flatten().any(|e| e.file_name().to_string_lossy().ends_with(r::STAGING)));
}

#[test]
fn target_inside_an_account_is_refused() {
    let t = tempfile::tempdir().unwrap();
    let old = t.path().join("old");
    let app = t.path().join("data");
    make_account(&old, "alice", 1);
    assert!(r::check_target(&old, &old.join("alice").join("x"), &app).is_some());
    assert_eq!(r::check_target(&old, &old, &app).as_deref(), Some("Es la misma carpeta."));
    assert_eq!(r::check_target(&old, &old.join("Bakin"), &app), None); // a subfolder of the old one is fine
    assert!(r::check_target(&old, &app.join("x"), &app).is_some());
}

#[test]
fn the_last_move_is_kept_and_forgotten() {
    let t = tempfile::tempdir().unwrap();
    assert!(r::last_move(t.path()).is_none());
    let rec = r::new_record(Path::new("C:/a"), Path::new("C:/b"), &["alice".into()]);
    r::save_move(t.path(), Some(&rec)).unwrap();
    assert_eq!(r::last_move(t.path()).unwrap()["folders"][0], "alice");
    r::save_move(t.path(), None).unwrap();
    assert!(r::last_move(t.path()).is_none());
}
