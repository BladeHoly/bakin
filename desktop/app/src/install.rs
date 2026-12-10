//! What the installer asks of Bakin (`packaging/installer/bakin.nsi`, PLAN-1.0 β B3):
//!
//! * `bakin --forget-data`: the uninstaller's «Borrar también mis datos de Bakin», only after the
//!   user said yes (never in a silent uninstall unless `/DELETEDATA` was given). Bakin's data
//!   folder (and, when it was moved, the usual one with its `redirect.txt`) goes to the **Recycle
//!   Bin**, entry by entry, so a mistake can be undone; the vault (encrypted cookies) is deleted
//!   for good instead, since a secret shouldn't wait in the Bin. A download or library folder
//!   that lives inside the data folder is **never** touched: the user's music and photos stay.
//!   Prints what it did as one JSON line. The Wallhaven key in the Credential Manager is not
//!   touched (the answer says so: Configuración › Cuentas removes it).
//! * `--test-only`: refuses to run outside a test copy (`BAKIN_HOME`): what the installer passes
//!   when it was started by `packaging/install-test.ps1`.

use std::path::{Path, PathBuf};

use serde_json::{json, Value};

/// Folders the user chose (downloads, library folders) as written in the data folder's files.
pub fn chosen_folders(data: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let read = |f: &str| std::fs::read(data.join(f)).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok());
    if let Some(s) = read("ui-settings.json").and_then(|v| v.get("out_dir").and_then(Value::as_str).map(PathBuf::from)) {
        out.push(s);
    }
    fn strings(v: &Value, out: &mut Vec<PathBuf>) {
        match v {
            Value::String(s) if Path::new(s).is_absolute() => out.push(PathBuf::from(s)),
            Value::Array(a) => a.iter().for_each(|x| strings(x, out)),
            Value::Object(o) => o.values().for_each(|x| strings(x, out)),
            _ => {}
        }
    }
    if let Some(v) = read("library-folders.json") {
        strings(&v, &mut out);
    }
    out
}

fn inside(child: &Path, parent: &Path) -> bool {
    let norm = |p: &Path| p.display().to_string().replace('/', "\\").trim_end_matches('\\').to_lowercase();
    let (c, p) = (norm(child), norm(parent));
    c == p || c.starts_with(&format!("{p}\\"))
}

/// Empties one of Bakin's folders as described above and removes it when nothing is left.
pub fn forget(dir: &Path, keep: &[PathBuf], fake_bin: Option<&Path>) -> Value {
    let (mut trashed, mut deleted, mut kept, mut failed) = (vec![], vec![], vec![], vec![]);
    let Ok(entries) = std::fs::read_dir(dir) else {
        return json!({ "dir": dir, "missing": true });
    };
    for e in entries.flatten() {
        let p = e.path();
        let name = e.file_name().to_string_lossy().into_owned();
        // a chosen folder inside (or this entry inside a chosen folder): left alone
        if keep.iter().any(|k| inside(k, &p) || inside(&p, k)) {
            kept.push(name);
            continue;
        }
        if name.eq_ignore_ascii_case("vault") {
            match std::fs::remove_dir_all(&p) {
                Ok(()) => deleted.push(name),
                Err(err) => failed.push(json!({ "name": name, "error": err.to_string() })),
            }
            continue;
        }
        match bakin_core::trash::send(&p, fake_bin) {
            Ok(()) => trashed.push(name),
            Err(err) => failed.push(json!({ "name": name, "error": err })),
        }
    }
    let removed = kept.is_empty() && failed.is_empty() && std::fs::remove_dir(dir).is_ok();
    json!({ "dir": dir, "trashed": trashed, "deleted": deleted, "kept": kept, "failed": failed, "removed": removed })
}

/// `bakin --forget-data [--test-only]` → the exit code (0 done, 2 something stayed, 3 refused).
pub fn forget_data(args: &[String]) -> i32 {
    let test_copy = bakin_core::hotkeys::is_test_copy();
    if args.iter().any(|a| a == "--test-only") && !test_copy {
        println!("{}", json!({ "ok": false, "error": "--test-only outside a test copy" }));
        return 3;
    }
    let data = bakin_core::paths::data_dir();
    let mut keep = chosen_folders(&data);
    let base = if test_copy { data.clone() } else { bakin_core::paths::default_dir() };
    if base != data {
        keep.extend(chosen_folders(&base));
    }
    let fake = bakin_core::trash::fake_bin_from_env();
    let mut done = vec![forget(&data, &keep, fake.as_deref())];
    if base != data {
        done.push(forget(&base, &keep, fake.as_deref()));
    }
    let clean = done.iter().all(|d| d["failed"].as_array().is_none_or(Vec::is_empty) && d["kept"].as_array().is_none_or(Vec::is_empty));
    println!("{}", json!({ "ok": clean, "folders": done, "credential_manager": "untouched" }));
    if clean {
        0
    } else {
        2
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn forgetting_data_never_touches_the_users_folders() {
        // QA C492: a download folder inside the data folder stays; the vault is deleted, the rest
        // goes to the (fake) Recycle Bin
        let t = tempfile::tempdir().unwrap();
        let data = t.path().join("data");
        let bin = t.path().join("bin");
        std::fs::create_dir_all(data.join("vault")).unwrap();
        std::fs::write(data.join("vault").join("cookies.bin"), b"x").unwrap();
        std::fs::create_dir_all(data.join("Descargas").join("Música")).unwrap();
        std::fs::write(data.join("Descargas").join("Música").join("tema.mp3"), b"music").unwrap();
        std::fs::write(data.join("hotkeys.json"), b"{}").unwrap();
        let out_dir = data.join("Descargas").display().to_string().replace('\\', "\\\\");
        std::fs::write(data.join("ui-settings.json"), format!("{{\"out_dir\": \"{out_dir}\"}}")).unwrap();
        let keep = chosen_folders(&data);
        let r = forget(&data, &keep, Some(&bin));
        assert!(data.join("Descargas").join("Música").join("tema.mp3").is_file(), "{r}");
        assert!(!data.join("vault").exists() && !data.join("hotkeys.json").exists(), "{r}");
        assert_eq!(r["kept"], json!(["Descargas"]));
        assert_eq!(r["removed"], json!(false));
        assert!(r["deleted"].as_array().unwrap().contains(&json!("vault")));
    }

    #[test]
    fn an_empty_data_folder_goes_away() {
        let t = tempfile::tempdir().unwrap();
        let data = t.path().join("data");
        std::fs::create_dir_all(data.join("logs")).unwrap();
        std::fs::write(data.join("logs").join("shell.log"), b"x").unwrap();
        let r = forget(&data, &[], Some(&t.path().join("bin")));
        assert_eq!(r["removed"], json!(true), "{r}");
        assert!(!data.exists());
        assert!(inside(Path::new(r"C:\a\b"), Path::new(r"c:\A\")) && !inside(Path::new(r"C:\ab"), Path::new(r"C:\a")));
    }
}
