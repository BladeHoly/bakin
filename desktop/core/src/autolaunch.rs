//! «Iniciar con Windows» without Tauri (PLAN-1.0 β B2): the same `HKCU\…\CurrentVersion\Run`
//! value `Bakin` the Tauri shell's autostart plugin writes (`"<exe>" --background`), so turning it
//! on in the 1.0 replaces the old entry instead of adding a second Bakin at start.
//!
//! What the user wants: Bakin there when Windows starts, quietly (tray only), and to know when it
//! won't be. Windows can stop it without Bakin knowing — Task Manager › Inicio writes
//! `StartupApproved\Run` — and the exe can move or vanish (another folder, a reinstall, a
//! cleaner): [`status`] tells each case apart so Configuración can say it and offer the fix,
//! instead of a switch that says «on» while nothing starts (C356, C357).
//!
//! A test copy (`BAKIN_HOME`) never touches the registry: [`store`] gives it [`FileStore`], a
//! `autolaunch.json` in its home (C352 checks the real value is untouched).

use std::path::{Path, PathBuf};

use serde_json::{json, Value};

/// The value's name under `Run` (the Tauri shell's productName).
pub const NAME: &str = "Bakin";
pub const BACKGROUND_ARG: &str = "--background";
pub const FAKE_FILE: &str = "autolaunch.json";

/// Where the entry lives: the registry, or a test copy's file.
pub trait Store {
    /// The `Run` value, if any.
    fn get(&self) -> Option<String>;
    /// Writes (`Some`) or removes (`None`) the value; writing also marks it approved again.
    fn set(&self, value: Option<&str>) -> Result<(), String>;
    /// `StartupApproved`: Some(false) when the user turned it off in Task Manager.
    fn approved(&self) -> Option<bool>;
    fn kind(&self) -> &'static str;
}

/// The command line Windows runs at start.
pub fn command_for(exe: &Path) -> String {
    format!("\"{}\" {BACKGROUND_ARG}", exe.display())
}

/// The exe a `Run` value starts: quoted or not (the old plugin wrote it bare).
pub fn exe_of(value: &str) -> Option<PathBuf> {
    let v = value.trim();
    if let Some(rest) = v.strip_prefix('"') {
        return rest.split_once('"').map(|(p, _)| PathBuf::from(p));
    }
    let lower = v.to_ascii_lowercase();
    let end = lower.find(".exe").map(|i| i + 4).unwrap_or(v.len());
    (end > 0).then(|| PathBuf::from(&v[..end]))
}

/// What «Iniciar con Windows» really does now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Status {
    Off,
    /// starts this Bakin
    On,
    /// on, but Task Manager › Inicio turned it off
    DisabledByWindows,
    /// on, pointing at an exe that no longer exists (Bakin was moved or deleted)
    Missing(PathBuf),
    /// on, starting another Bakin that still exists (another copy or folder)
    Elsewhere(PathBuf),
}

fn same_file(a: &Path, b: &Path) -> bool {
    let norm = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf()).to_string_lossy().to_lowercase();
    norm(a) == norm(b)
}

pub fn status(store: &dyn Store, exe: &Path) -> Status {
    let Some(value) = store.get() else { return Status::Off };
    let Some(target) = exe_of(&value) else { return Status::Missing(PathBuf::new()) };
    if !target.exists() {
        return Status::Missing(target);
    }
    if !same_file(&target, exe) {
        return Status::Elsewhere(target);
    }
    if store.approved() == Some(false) {
        return Status::DisabledByWindows;
    }
    Status::On
}

impl Status {
    pub fn as_str(&self) -> &'static str {
        match self {
            Status::Off => "off",
            Status::On => "on",
            Status::DisabledByWindows => "disabled_by_windows",
            Status::Missing(_) => "missing",
            Status::Elsewhere(_) => "elsewhere",
        }
    }

    /// What the switch shows: on whenever the user meant it on (the note says what's wrong).
    pub fn wanted(&self) -> bool {
        !matches!(self, Status::Off)
    }

    /// The line under the switch, in the user's words (None when all is well).
    pub fn note(&self) -> Option<String> {
        use crate::i18n::tr;
        match self {
            Status::Off | Status::On => None,
            Status::DisabledByWindows => Some(tr("Windows lo tiene desactivado (Administrador de tareas › Inicio): Bakin no va a arrancar solo. Vuelve a activarlo acá o allá.").into_owned()),
            Status::Missing(p) => Some(tr("Iniciar con Windows apunta a {path}, que ya no existe: Bakin no va a arrancar solo. Actívalo de nuevo para usar este Bakin.").replace("{path}", &p.display().to_string())),
            Status::Elsewhere(p) => Some(tr("Iniciar con Windows abre otro Bakin ({path}). Actívalo de nuevo para que abra este.").replace("{path}", &p.display().to_string())),
        }
    }

    pub fn to_json(&self) -> Value {
        let path = match self {
            Status::Missing(p) | Status::Elsewhere(p) => Some(p.display().to_string()),
            _ => None,
        };
        json!({ "status": self.as_str(), "on": self.wanted(), "note": self.note(), "path": path })
    }
}

/// Turns it on (for this exe, approved again) or off; answers the new status.
pub fn set(store: &dyn Store, exe: &Path, on: bool) -> Result<Status, String> {
    if on {
        store.set(Some(&command_for(exe)))?;
    } else {
        store.set(None)?;
    }
    Ok(status(store, exe))
}

/// At start, the one fix made without asking: the entry starts a Bakin that no longer exists and
/// this one is the same app (moved by the user, or reinstalled elsewhere): it now starts this one.
/// The user had it on and Windows would otherwise fail silently. Anything else is only reported.
pub fn repair_if_moved(store: &dyn Store, exe: &Path) -> Option<Status> {
    match status(store, exe) {
        Status::Missing(_) => set(store, exe, true).ok(),
        _ => None,
    }
}

/// A test copy's entry: `<home>/autolaunch.json` `{ "value": …, "approved": … }`.
pub struct FileStore {
    pub file: PathBuf,
}

impl FileStore {
    fn read(&self) -> Value {
        std::fs::read_to_string(&self.file).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or(json!({}))
    }
}

impl Store for FileStore {
    fn get(&self) -> Option<String> {
        self.read().get("value").and_then(Value::as_str).map(str::to_string)
    }
    fn set(&self, value: Option<&str>) -> Result<(), String> {
        crate::write_json_atomic(&self.file, &json!({ "value": value, "approved": true, "store": "fake" }), Some(2)).map_err(|e| e.to_string())
    }
    fn approved(&self) -> Option<bool> {
        self.read().get("approved").and_then(Value::as_bool)
    }
    fn kind(&self) -> &'static str {
        "fake"
    }
}

/// The store for this process: a test copy's file, never the registry there.
pub fn store() -> Box<dyn Store> {
    match std::env::var_os("BAKIN_HOME").filter(|v| !v.is_empty()) {
        Some(home) => Box::new(FileStore { file: PathBuf::from(home).join(FAKE_FILE) }),
        None => Box::new(registry::RunKey),
    }
}

#[cfg(windows)]
pub mod registry {
    //! `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` and Task Manager's `StartupApproved`.
    use windows::core::HSTRING;
    use windows::Win32::System::Registry::*;

    const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
    const APPROVED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
    /// Task Manager's «enabled» bytes (the plugin writes the same).
    const ENABLED: [u8; 12] = [2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];

    pub struct RunKey;

    fn read(key: &str, name: &str, flags: REG_ROUTINE_FLAGS) -> Option<Vec<u8>> {
        let (k, n) = (HSTRING::from(key), HSTRING::from(name));
        let mut len = 0u32;
        // SAFETY: size query, then a read into a buffer of that size.
        unsafe {
            if RegGetValueW(HKEY_CURRENT_USER, &k, &n, flags, None, None, Some(&mut len)).is_err() || len == 0 {
                return None;
            }
            let mut buf = vec![0u8; len as usize];
            RegGetValueW(HKEY_CURRENT_USER, &k, &n, flags, None, Some(buf.as_mut_ptr() as *mut _), Some(&mut len)).ok().ok()?;
            buf.truncate(len as usize);
            Some(buf)
        }
    }

    impl super::Store for RunKey {
        fn get(&self) -> Option<String> {
            let b = read(RUN, super::NAME, RRF_RT_REG_SZ)?;
            let w: Vec<u16> = b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|&u| u != 0).collect();
            Some(String::from_utf16_lossy(&w))
        }
        fn set(&self, value: Option<&str>) -> Result<(), String> {
            let (run, name) = (HSTRING::from(RUN), HSTRING::from(super::NAME));
            // SAFETY: plain registry calls on HKCU with owned UTF-16 strings.
            unsafe {
                match value {
                    Some(v) => {
                        let w: Vec<u16> = v.encode_utf16().chain(Some(0)).collect();
                        RegSetKeyValueW(HKEY_CURRENT_USER, &run, &name, REG_SZ.0, Some(w.as_ptr() as *const _), (w.len() * 2) as u32).ok().map_err(|e| e.to_string())?;
                        let _ = RegSetKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(APPROVED), &name, REG_BINARY.0, Some(ENABLED.as_ptr() as *const _), ENABLED.len() as u32);
                    }
                    None => {
                        let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, &run, &name);
                        let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(APPROVED), &name);
                    }
                }
            }
            Ok(())
        }
        fn approved(&self) -> Option<bool> {
            // first byte even = enabled (2, 6), odd = disabled by the user (3)
            read(APPROVED, super::NAME, RRF_RT_REG_BINARY).and_then(|b| b.first().copied()).map(|b| b & 1 == 0)
        }
        fn kind(&self) -> &'static str {
            "registry"
        }
    }
}

#[cfg(not(windows))]
pub mod registry {
    pub struct RunKey;
    impl super::Store for RunKey {
        fn get(&self) -> Option<String> {
            None
        }
        fn set(&self, _: Option<&str>) -> Result<(), String> {
            Err("solo en Windows".into())
        }
        fn approved(&self) -> Option<bool> {
            None
        }
        fn kind(&self) -> &'static str {
            "none"
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fake(t: &tempfile::TempDir) -> FileStore {
        FileStore { file: t.path().join(FAKE_FILE) }
    }

    #[test]
    fn the_run_value_names_the_exe_quoted_or_not() {
        assert_eq!(command_for(Path::new(r"C:\A b\bakin.exe")), "\"C:\\A b\\bakin.exe\" --background");
        assert_eq!(exe_of("\"C:\\A b\\bakin.exe\" --background"), Some(PathBuf::from(r"C:\A b\bakin.exe")));
        assert_eq!(exe_of(r"D:\Apps\Bakin\Bakin.exe --background"), Some(PathBuf::from(r"D:\Apps\Bakin\Bakin.exe")));
    }

    #[test]
    fn on_off_and_task_manager() {
        let t = tempfile::tempdir().unwrap();
        let exe = t.path().join("bakin.exe");
        std::fs::write(&exe, b"x").unwrap();
        let s = fake(&t);
        assert_eq!(status(&s, &exe), Status::Off);
        assert_eq!(set(&s, &exe, true).unwrap(), Status::On);
        assert_eq!(s.get().unwrap(), command_for(&exe));
        // the user turns it off in Task Manager › Inicio
        crate::write_json_atomic(&s.file, &json!({ "value": command_for(&exe), "approved": false }), None).unwrap();
        let st = status(&s, &exe);
        assert_eq!(st, Status::DisabledByWindows);
        assert!(st.wanted() && st.note().unwrap().contains("Administrador de tareas"));
        assert_eq!(set(&s, &exe, true).unwrap(), Status::On, "turning it on again approves it");
        assert_eq!(set(&s, &exe, false).unwrap(), Status::Off);
    }

    #[test]
    fn bakin_moved_or_deleted_from_outside() {
        let t = tempfile::tempdir().unwrap();
        let (old, new) = (t.path().join("old").join("bakin.exe"), t.path().join("new").join("bakin.exe"));
        for p in [&old, &new] {
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, b"x").unwrap();
        }
        let s = fake(&t);
        set(&s, &old, true).unwrap();
        // another Bakin that still exists: reported, never changed by itself
        assert_eq!(status(&s, &new), Status::Elsewhere(old.clone()));
        assert_eq!(repair_if_moved(&s, &new), None);
        assert_eq!(exe_of(&s.get().unwrap()), Some(old.clone()));
        // the old one is gone (moved or deleted): it now starts this one
        std::fs::remove_file(&old).unwrap();
        assert_eq!(status(&s, &new), Status::Missing(old.clone()));
        assert_eq!(repair_if_moved(&s, &new), Some(Status::On));
        assert_eq!(exe_of(&s.get().unwrap()), Some(new.clone()));
    }

    #[test]
    fn a_test_copy_never_gets_the_registry() {
        if std::env::var_os("BAKIN_HOME").is_some_and(|v| !v.is_empty()) {
            assert_eq!(store().kind(), "fake");
        }
        let src = include_str!("autolaunch.rs");
        let body = &src[src.find("pub fn store()").unwrap()..];
        let body = &body[..body.find("\n}\n").unwrap()];
        assert!(body.find("BAKIN_HOME").unwrap() < body.find("RunKey").unwrap());
    }
}
