//! Bakin's private data folder, resolved exactly like `bakin/paths.py`
//! (`app_dir`, `default_dir`, `redirect_target`, `redirect_missing`), so the
//! shell and the engine always use the same folder (RYP §4 «Paths», §7 rule 2).
//!
//! * `BAKIN_HOME` (tests, the test copy) wins, when it isn't empty;
//! * on Windows `%LOCALAPPDATA%\BakinData` (never `%LOCALAPPDATA%\Bakin`: that
//!   is the installer's folder), unless `redirect.txt` in it names an absolute
//!   folder that exists now (PLAN 0.18.4);
//! * macOS / Linux like Python (`Application Support/bakin`, `$XDG_DATA_HOME/bakin`).
//!
//! [`data_dir`] only resolves (what `player::data_dir` does today);
//! [`app_dir`] also does what Python's `app_dir()` does on the way: moves the
//! pre-0.4 data out of `%LOCALAPPDATA%\bakin`, copies settings from the old
//! `igmax` folder on a first run, and creates the folder.

use std::ffi::OsString;
use std::path::{Component, Path, PathBuf};

pub const APP_NAME: &str = "bakin";
pub const WINDOWS_DATA_NAME: &str = "BakinData";
pub const REDIRECT: &str = "redirect.txt";
pub const LEGACY_APP_NAME: &str = "igmax";

/// What Bakin kept in `%LOCALAPPDATA%\bakin` before 0.4 (paths.py `_DATA_ENTRIES`).
pub const DATA_ENTRIES: [&str; 10] = [
    "ui-settings.json", "config.toml", "gdl-cache.sqlite3", "logs", "thumbs", "tools",
    "library", "library-folders.json", "library-moves.json", "media.json",
];
/// Non-secret settings brought over from the `igmax` folder (paths.py `_LEGACY_FILES`).
pub const LEGACY_FILES: [&str; 2] = ["config.toml", "ui-settings.json"];

/// The platform paths.py branches on (`sys.platform`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Platform {
    Windows,
    Mac,
    Other,
}

impl Platform {
    pub fn current() -> Platform {
        if cfg!(windows) {
            Platform::Windows
        } else if cfg!(target_os = "macos") {
            Platform::Mac
        } else {
            Platform::Other
        }
    }
}

/// The environment the folder depends on, so tests can pass their own
/// instead of changing the process's variables.
#[derive(Clone, Debug, Default)]
pub struct Env {
    pub bakin_home: Option<OsString>,
    pub local_app_data: Option<OsString>,
    pub xdg_data_home: Option<OsString>,
    pub home: Option<PathBuf>,
}

impl Env {
    pub fn from_process() -> Env {
        Env {
            bakin_home: std::env::var_os("BAKIN_HOME"),
            local_app_data: std::env::var_os("LOCALAPPDATA"),
            xdg_data_home: std::env::var_os("XDG_DATA_HOME"),
            home: home_dir(),
        }
    }

    /// `os.environ.get("BAKIN_HOME")` when truthy: an empty value counts as unset.
    fn override_dir(&self) -> Option<PathBuf> {
        self.bakin_home.as_ref().filter(|v| !v.is_empty()).map(PathBuf::from)
    }

    fn home(&self) -> PathBuf {
        self.home.clone().unwrap_or_else(|| PathBuf::from("."))
    }

    /// `os.environ.get(name, default)`: a variable that is set (even empty) is used.
    fn var_or_home(v: &Option<OsString>, home: PathBuf) -> PathBuf {
        v.as_ref().map(PathBuf::from).unwrap_or(home)
    }
}

/// Python's `Path.home()`: USERPROFILE on Windows, HOME elsewhere.
fn home_dir() -> Option<PathBuf> {
    let var = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
    std::env::var_os(var).filter(|v| !v.is_empty()).map(PathBuf::from)
}

/// The test copy's folder: `BAKIN_HOME` when it isn't empty, else None (QA C480). A test copy
/// never writes in the user's own folders: its downloads go to [`test_downloads`] and `~` is
/// this folder ([`user_home_for`]).
pub fn test_home() -> Option<PathBuf> {
    Env::from_process().override_dir()
}

/// A test copy's download folder: `<BAKIN_HOME>/Descargas` (never the real Downloads).
pub fn test_downloads(h: &Path) -> PathBuf {
    h.join("Descargas")
}

/// The folder `~` stands for: the test copy's folder when there is one, else the user's
/// (USERPROFILE, else HOME). None when neither is known.
pub fn user_home_for(test_home: Option<&Path>) -> Option<PathBuf> {
    if let Some(h) = test_home {
        return Some(h.to_path_buf());
    }
    std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")).filter(|v| !v.is_empty()).map(PathBuf::from)
}

/// `p` is inside Bakin's private data (`app_dir`), where no download may go. A test copy's
/// [`test_downloads`] lives inside its BAKIN_HOME (= its data folder) and is the one exception.
pub fn is_private_for(p: &Path, app_dir: &Path, test_home: Option<&Path>) -> bool {
    is_inside(p, app_dir) && !test_home.is_some_and(|h| is_inside(p, &test_downloads(h)))
}

/// [`is_private_for`] with this process's `BAKIN_HOME`.
pub fn is_private(p: &Path, app_dir: &Path) -> bool {
    is_private_for(p, app_dir, test_home().as_deref())
}

/// [`user_home_for`] with this process's `BAKIN_HOME`.
pub fn user_home() -> Option<PathBuf> {
    user_home_for(test_home().as_deref())
}

/// Where Bakin's data lives unless it was moved (`%LOCALAPPDATA%\BakinData`).
pub fn default_dir_in(env: &Env) -> PathBuf {
    let dir = Env::var_or_home(&env.local_app_data, env.home()).join(WINDOWS_DATA_NAME);
    guard_real(&dir);
    dir
}

/// Names the user's real data folder for the test suites (pytest's conftest sets it, and the
/// probes it starts inherit it): resolving that folder then panics (QA C910).
pub const REAL_DATA_GUARD: &str = "BAKIN_REAL_DATA_GUARD";

/// A test must never resolve the user's real `%LOCALAPPDATA%\BakinData` (2026-12-07 a test wrote
/// 130 pictures into the real `imageinfo.json`, QA C910). In a test build (this crate's unit
/// tests, or any test binary: cargo puts those in `target\…\deps`) and under pytest's
/// [`REAL_DATA_GUARD`], resolving it without `BAKIN_HOME` panics before anything is read or
/// written. Tests that need the Windows layout pass an [`Env`] with a temp `LOCALAPPDATA`.
fn guard_real(dir: &Path) {
    let named = std::env::var_os(REAL_DATA_GUARD).filter(|v| !v.is_empty()).map(PathBuf::from);
    let Some(real) = named.or_else(|| if in_test_build() { real_data_dir() } else { None }) else {
        return;
    };
    let norm = |p: &Path| p.to_string_lossy().replace('/', "\\").trim_end_matches('\\').to_lowercase();
    if norm(dir) == norm(&real) {
        panic!("a test resolved the user's real data folder ({}) without its own BAKIN_HOME (QA C910)", real.display());
    }
}

/// This process is a test: `cargo test` builds (unit tests here, or a test binary in `deps`).
pub fn in_test_build() -> bool {
    if cfg!(test) {
        return true;
    }
    static DEPS: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *DEPS.get_or_init(|| {
        std::env::current_exe().ok().and_then(|e| e.parent().and_then(|d| d.file_name()).map(|n| n == "deps")).unwrap_or(false)
    })
}

/// The user's real data folder as the system names it (not as a test's [`Env`] does).
fn real_data_dir() -> Option<PathBuf> {
    if !cfg!(windows) {
        return None;
    }
    let local = std::env::var_os("LOCALAPPDATA").filter(|v| !v.is_empty()).map(PathBuf::from)
        .or_else(|| home_dir().map(|h| h.join("AppData").join("Local")))?;
    Some(local.join(WINDOWS_DATA_NAME))
}

pub fn default_dir() -> PathBuf {
    default_dir_in(&Env::from_process())
}

/// The base folder before any redirect: what `app_dir()` starts from.
fn base_in(env: &Env, platform: Platform) -> PathBuf {
    if let Some(home) = env.override_dir() {
        return home;
    }
    match platform {
        Platform::Windows => default_dir_in(env),
        Platform::Mac => env.home().join("Library").join("Application Support").join(APP_NAME),
        Platform::Other => {
            Env::var_or_home(&env.xdg_data_home, env.home().join(".local").join("share")).join(APP_NAME)
        }
    }
}

/// `redirect.txt` in `base` names the folder the data moved to: that folder,
/// if it is absolute and there now; else None (then the usual one is used).
pub fn redirect_target(base: &Path) -> Option<PathBuf> {
    let text = read_redirect(base)?;
    let target = PathBuf::from(&text);
    (!text.is_empty() && target.is_absolute() && target.is_dir()).then_some(target)
}

/// `(base / REDIRECT).read_text(encoding="utf-8").strip()`; None when it can't be read.
fn read_redirect(base: &Path) -> Option<String> {
    let bytes = std::fs::read(base.join(REDIRECT)).ok()?;
    let text = String::from_utf8(bytes).ok()?; // Python raises on bad UTF-8: no redirect
    Some(py_strip(&text).to_string())
}

/// `str.strip()`: Unicode whitespace on both ends (a BOM is not whitespace in either).
fn py_strip(s: &str) -> &str {
    s.trim_matches(|c: char| c.is_whitespace() || ('\u{1c}'..='\u{1f}').contains(&c))
}

/// The data folder, resolved without touching anything (the shell's
/// `player::data_dir` today). Same answer as Python's `app_dir()`.
pub fn data_dir_in(env: &Env, platform: Platform) -> PathBuf {
    let base = base_in(env, platform);
    if env.override_dir().is_none() && platform == Platform::Windows {
        if let Some(moved) = redirect_target(&base) {
            return moved;
        }
    }
    base
}

pub fn data_dir() -> PathBuf {
    data_dir_in(&Env::from_process(), Platform::current())
}

/// Python's `app_dir()`, side effects included: on Windows, a first run moves
/// the pre-0.4 data out of the install folder; on a first run without
/// `BAKIN_HOME` the old igmax settings are copied; the folder is created.
pub fn app_dir_in(env: &Env, platform: Platform) -> std::io::Result<PathBuf> {
    let base = base_in(env, platform);
    let overridden = env.override_dir().is_some();
    if !overridden && platform == Platform::Windows {
        if !base.exists() {
            move_out_of_install_folder(&base);
        }
        if let Some(moved) = redirect_target(&base) {
            return ensure_private_dir(&moved);
        }
    }
    if !base.exists() && !overridden {
        copy_legacy_settings(&base);
    }
    ensure_private_dir(&base)
}

pub fn app_dir() -> std::io::Result<PathBuf> {
    app_dir_in(&Env::from_process(), Platform::current())
}

/// The moved data folder's path when it can't be found now, else "".
pub fn redirect_missing_in(env: &Env, platform: Platform) -> String {
    if env.override_dir().is_some() || platform != Platform::Windows {
        return String::new();
    }
    let base = default_dir_in(env);
    match read_redirect(&base) {
        Some(text) if !text.is_empty() && redirect_target(&base).is_none() => text,
        _ => String::new(),
    }
}

pub fn redirect_missing() -> String {
    redirect_missing_in(&Env::from_process(), Platform::current())
}

/// Create the folder (and its parents). On Windows `%LOCALAPPDATA%` already
/// carries a per-user ACL that new folders inherit; elsewhere it is made 0700.
pub fn ensure_private_dir(path: &Path) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700))?;
    }
    Ok(path.to_path_buf())
}

/// Before 0.4 the data lived in `%LOCALAPPDATA%\bakin`, the installer's
/// folder: move Bakin's own entries out (anything else there is the app's).
pub fn move_out_of_install_folder(new_base: &Path) {
    let old = new_base.with_file_name(APP_NAME);
    if !old.is_dir() {
        return;
    }
    if ensure_private_dir(new_base).is_err() {
        return;
    }
    for name in DATA_ENTRIES {
        let src = old.join(name);
        if !src.exists() {
            continue;
        }
        let dst = new_base.join(name);
        if std::fs::rename(&src, &dst).is_err() {
            let _ = if src.is_dir() { copy_tree(&src, &dst) } else { std::fs::copy(&src, &dst).map(|_| ()) };
        }
    }
    let _ = std::fs::remove_dir(&old); // only if nothing else is left in it
}

/// First run after the igmax → bakin rename: bring the non-secret settings.
pub fn copy_legacy_settings(new_base: &Path) {
    let old = new_base.with_file_name(LEGACY_APP_NAME);
    if !old.is_dir() || ensure_private_dir(new_base).is_err() {
        return;
    }
    for name in LEGACY_FILES {
        if old.join(name).is_file() {
            let _ = std::fs::copy(old.join(name), new_base.join(name));
        }
    }
}

fn copy_tree(src: &Path, dst: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dst)?;
    for entry in std::fs::read_dir(src)? {
        let entry = entry?;
        let to = dst.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_tree(&entry.path(), &to)?;
        } else {
            std::fs::copy(entry.path(), to)?;
        }
    }
    Ok(())
}

/// Python's `Path.resolve()` (not strict): absolute, `.`/`..` folded, links
/// followed for the part that exists.
pub fn resolve(path: &Path) -> PathBuf {
    let abs = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    let mut clean = PathBuf::new();
    for c in abs.components() {
        match c {
            Component::ParentDir => {
                clean.pop();
            }
            Component::CurDir => {}
            other => clean.push(other.as_os_str()),
        }
    }
    // the longest part that exists, made canonical; the rest appended as is
    let mut rest = Vec::new();
    let mut probe = clean.clone();
    loop {
        if let Ok(real) = std::fs::canonicalize(&probe) {
            let mut out = strip_verbatim(real);
            for part in rest.iter().rev() {
                out.push(part);
            }
            return out;
        }
        match (probe.file_name().map(|n| n.to_os_string()), probe.parent()) {
            (Some(name), Some(parent)) => {
                rest.push(name);
                probe = parent.to_path_buf();
            }
            _ => return clean,
        }
    }
}

/// `\\?\C:\x` → `C:\x` (what Python shows); `\\?\UNC\srv\x` → `\\srv\x`.
fn strip_verbatim(p: PathBuf) -> PathBuf {
    let s = p.to_string_lossy();
    if let Some(unc) = s.strip_prefix(r"\\?\UNC\") {
        return PathBuf::from(format!(r"\\{unc}"));
    }
    if let Some(rest) = s.strip_prefix(r"\\?\") {
        return PathBuf::from(rest);
    }
    p
}

/// `paths.is_inside(child, parent)`: both resolved; case-insensitive on
/// Windows (as `PureWindowsPath.relative_to` compares).
pub fn is_inside(child: &Path, parent: &Path) -> bool {
    let norm = |p: &Path| -> Vec<String> {
        resolve(p)
            .components()
            .map(|c| {
                let s = c.as_os_str().to_string_lossy().into_owned();
                if cfg!(windows) { s.to_lowercase() } else { s }
            })
            .collect()
    };
    let (c, p) = (norm(child), norm(parent));
    c.len() >= p.len() && c[..p.len()] == p[..]
}

pub fn config_file(app_dir: &Path) -> PathBuf {
    app_dir.join("config.toml")
}

pub fn log_file(app_dir: &Path) -> std::io::Result<PathBuf> {
    Ok(ensure_private_dir(&app_dir.join("logs"))?.join("bakin.log"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp() -> tempfile::TempDir {
        tempfile::tempdir().unwrap()
    }

    fn win_env(local: &Path) -> Env {
        Env { local_app_data: Some(local.as_os_str().to_owned()), home: Some(PathBuf::from("H")), ..Env::default() }
    }

    #[test]
    fn bakin_home_wins_and_empty_counts_as_unset() {
        let t = tmp();
        let mut env = win_env(t.path());
        env.bakin_home = Some(t.path().join("copy").into_os_string());
        assert_eq!(data_dir_in(&env, Platform::Windows), t.path().join("copy"));
        env.bakin_home = Some(OsString::new());
        assert_eq!(data_dir_in(&env, Platform::Windows), t.path().join("BakinData"));
    }

    // QA C910: a test build never resolves the user's real %LOCALAPPDATA%\BakinData
    #[test]
    #[cfg(windows)]
    #[should_panic(expected = "real data folder")]
    fn a_test_build_never_resolves_the_users_real_data_folder() {
        assert!(in_test_build());
        let env = Env { local_app_data: std::env::var_os("LOCALAPPDATA"), ..Env::default() };
        let _ = data_dir_in(&env, Platform::Windows);
    }

    #[test]
    fn windows_default_and_fallbacks() {
        let env = Env { home: Some(PathBuf::from("H")), ..Env::default() };
        assert_eq!(default_dir_in(&env), PathBuf::from("H").join("BakinData"));
        assert_eq!(data_dir_in(&env, Platform::Mac), PathBuf::from("H/Library/Application Support/bakin"));
        assert_eq!(data_dir_in(&env, Platform::Other), PathBuf::from("H/.local/share/bakin"));
        let xdg = Env { xdg_data_home: Some("X".into()), ..env };
        assert_eq!(data_dir_in(&xdg, Platform::Other), PathBuf::from("X/bakin"));
    }

    // test_paths_redirect.py::test_redirect
    #[test]
    fn redirect() {
        let t = tmp();
        let base = t.path().join("BakinData");
        std::fs::create_dir(&base).unwrap();
        let moved = t.path().join("otro disco").join("BakinData");
        std::fs::create_dir_all(&moved).unwrap();
        std::fs::write(base.join(REDIRECT), moved.to_string_lossy().as_bytes()).unwrap();
        assert_eq!(redirect_target(&base), Some(moved.clone()));
        std::fs::write(base.join(REDIRECT), format!("  {}\r\n", moved.display())).unwrap();
        assert_eq!(redirect_target(&base), Some(moved.clone()));
        std::fs::remove_dir(&moved).unwrap(); // the disk is gone
        assert_eq!(redirect_target(&base), None);
        std::fs::write(base.join(REDIRECT), "relativa").unwrap();
        assert_eq!(redirect_target(&base), None);
    }

    // test_paths_redirect.py::test_app_dir_without_bakin_home_follows_the_redirect
    #[test]
    fn app_dir_follows_the_redirect() {
        let t = tmp();
        let env = win_env(&t.path().join("local"));
        let base = t.path().join("local").join(WINDOWS_DATA_NAME);
        assert_eq!(app_dir_in(&env, Platform::Windows).unwrap(), base);
        assert!(base.is_dir());
        let moved = t.path().join("E").join("Bakin");
        std::fs::create_dir_all(&moved).unwrap();
        std::fs::write(base.join(REDIRECT), moved.to_string_lossy().as_bytes()).unwrap();
        assert_eq!(app_dir_in(&env, Platform::Windows).unwrap(), moved);
        assert_eq!(data_dir_in(&env, Platform::Windows), moved);
        assert_eq!(redirect_missing_in(&env, Platform::Windows), "");
        std::fs::remove_dir(&moved).unwrap(); // unplugged: the usual folder, and where it was
        assert_eq!(app_dir_in(&env, Platform::Windows).unwrap(), base);
        assert_eq!(redirect_missing_in(&env, Platform::Windows), moved.to_string_lossy());
        std::fs::remove_file(base.join(REDIRECT)).unwrap();
        assert_eq!(redirect_missing_in(&env, Platform::Windows), "");
        let mut copy = env.clone();
        copy.bakin_home = Some(t.path().join("h").into_os_string());
        assert_eq!(redirect_missing_in(&copy, Platform::Windows), "");
    }

    // test_paths_redirect.py::test_data_moves_out_of_the_install_folder
    #[test]
    fn data_moves_out_of_the_install_folder() {
        let t = tmp();
        let old = t.path().join(APP_NAME);
        std::fs::create_dir_all(old.join("logs")).unwrap();
        std::fs::write(old.join("logs").join("bakin.log"), "x").unwrap();
        std::fs::write(old.join("media.json"), "{}").unwrap();
        std::fs::write(old.join("Bakin.exe"), "the app").unwrap();
        let new = t.path().join(WINDOWS_DATA_NAME);
        move_out_of_install_folder(&new);
        assert!(new.join("logs").join("bakin.log").is_file() && new.join("media.json").is_file());
        assert!(old.join("Bakin.exe").is_file() && !new.join("Bakin.exe").exists());
        move_out_of_install_folder(&t.path().join("nothing").join("BakinData"));
        assert!(!t.path().join("nothing").exists());
    }

    // test_paths_redirect.py::test_settings_come_over_from_igmax
    #[test]
    fn settings_come_over_from_igmax() {
        let t = tmp();
        let old = t.path().join(LEGACY_APP_NAME);
        std::fs::create_dir(&old).unwrap();
        std::fs::write(old.join("config.toml"), "a = 1").unwrap();
        std::fs::write(old.join("cache.db"), "x").unwrap();
        let new = t.path().join(APP_NAME);
        copy_legacy_settings(&new);
        assert_eq!(std::fs::read_to_string(new.join("config.toml")).unwrap(), "a = 1");
        assert!(!new.join("cache.db").exists());
        copy_legacy_settings(&t.path().join("x").join("bakin"));
        assert!(!t.path().join("x").exists());
    }

    // QA C480: in a test copy, `~` and the downloads are inside BAKIN_HOME
    #[test]
    fn a_test_copy_has_its_own_home_and_downloads() {
        let t = tmp();
        assert_eq!(user_home_for(Some(t.path())), Some(t.path().to_path_buf()));
        assert_eq!(test_downloads(t.path()), t.path().join("Descargas"));
        if let Some(real) = user_home_for(None) {
            assert!(!real.starts_with(t.path()));
        }
        // its Descargas is inside its data folder, and still a valid place for downloads
        let d = test_downloads(t.path()).join("Música");
        assert!(!is_private_for(&d, t.path(), Some(t.path())));
        assert!(is_private_for(&t.path().join("logs"), t.path(), Some(t.path())));
        assert!(is_private_for(&d, t.path(), None));
    }

    #[test]
    fn is_inside_like_python() {
        let t = tmp();
        assert!(is_inside(&t.path().join("a").join("b"), t.path()));
        assert!(!is_inside(t.path(), &t.path().join("a")));
        assert!(is_inside(&t.path().join("a").join("..").join("c"), t.path()));
        if cfg!(windows) {
            let upper = PathBuf::from(t.path().to_string_lossy().to_uppercase());
            assert!(is_inside(&t.path().join("x"), &upper));
        }
    }
}

/// Where `redirect.txt` lives: the usual folder (a test copy: its BAKIN_HOME, so a test never
/// writes in the user's AppData).
pub fn redirect_base() -> PathBuf {
    base_in(&Env::from_process(), Platform::current())
}

/// «Mover…» the data folder (Python's `data_dir_move`, PLAN 0.18.4): copies `src` to `dest`
/// (into `dest/BakinData` when `dest` has something in it), checks the copy has every file, then
/// points Bakin there with `redirect.txt` in `base`; the old copy stays until Bakin restarts on
/// the new one. Plain cookie copies (`run-*`) and temporary files never travel. Nothing changes if
/// anything fails.
pub fn move_data(src: &Path, base: &Path, dest: &Path) -> Result<PathBuf, String> {
    if !dest.is_absolute() {
        return Err("Usa una ruta completa.".into());
    }
    let busy = |d: &Path| std::fs::read_dir(d).map(|mut r| r.next().is_some()).unwrap_or(false);
    let mut target = dest.to_path_buf();
    if busy(&target) {
        target = target.join("BakinData");
    }
    if busy(&target) {
        return Err("Esa carpeta no está vacía.".into());
    }
    let canon = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    let (s, t) = (canon(src), canon(target.parent().unwrap_or(&target)).join(target.file_name().unwrap_or_default()));
    if t.starts_with(&s) || s.starts_with(&t) {
        return Err("La carpeta nueva no puede estar dentro de la actual (ni al revés).".into());
    }
    let skip = |n: &str| n == REDIRECT || n.ends_with(".tmp") || n.starts_with("run-");
    fn copy(from: &Path, to: &Path, skip: &dyn Fn(&str) -> bool, n: &mut u64) -> std::io::Result<()> {
        std::fs::create_dir_all(to)?;
        for e in std::fs::read_dir(from)? {
            let e = e?;
            let name = e.file_name().to_string_lossy().into_owned();
            if skip(&name) {
                continue;
            }
            if e.file_type()?.is_dir() {
                copy(&e.path(), &to.join(&name), skip, n)?;
            } else {
                std::fs::copy(e.path(), to.join(&name))?;
                *n += 1;
            }
        }
        Ok(())
    }
    fn count(d: &Path, skip: &dyn Fn(&str) -> bool) -> u64 {
        std::fs::read_dir(d).into_iter().flatten().flatten().map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            if skip(&name) { 0 } else if e.file_type().is_ok_and(|t| t.is_dir()) { count(&e.path(), skip) } else { 1 }
        }).sum()
    }
    let mut copied = 0;
    if let Err(e) = copy(src, &target, &skip, &mut copied) {
        let _ = std::fs::remove_dir_all(&target);
        return Err(format!("No se pudo copiar: {e}"));
    }
    if count(&target, &skip) < count(src, &skip) {
        let _ = std::fs::remove_dir_all(&target);
        return Err("La copia quedó incompleta: no se cambió nada.".into());
    }
    std::fs::create_dir_all(base).map_err(|e| e.to_string())?;
    std::fs::write(base.join(REDIRECT), target.to_string_lossy().as_bytes()).map_err(|e| e.to_string())?;
    Ok(target)
}

/// «Volver a la carpeta de siempre»: forgets the redirect (the usual folder still has what it had).
pub fn undo_move(base: &Path) -> Result<(), String> {
    match std::fs::remove_file(base.join(REDIRECT)) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
        _ => Ok(()),
    }
}

/// Where the data moved to (`redirect.txt` in `base`), whether or not it's there now.
pub fn moved_to(base: &Path) -> Option<String> {
    read_redirect(base).filter(|t| !t.is_empty())
}

#[cfg(test)]
mod move_tests {
    use super::*;

    #[test]
    fn the_data_moves_whole_or_not_at_all_and_comes_back() {
        let root = std::env::temp_dir().join(format!("bakin-move-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (src, base, dest) = (root.join("data"), root.join("base"), root.join("nueva"));
        std::fs::create_dir_all(src.join("vault")).unwrap();
        std::fs::write(src.join("ui-settings.json"), "{}").unwrap();
        std::fs::write(src.join("vault").join("cookies.bin"), "x").unwrap();
        std::fs::write(src.join("vault").join("run-1.txt"), "plain").unwrap();
        std::fs::write(src.join("a.tmp"), "").unwrap();
        assert!(move_data(&src, &base, Path::new("relativa")).unwrap_err().contains("ruta completa"));
        assert!(move_data(&src, &base, &src.join("dentro")).unwrap_err().contains("dentro"));
        let t = move_data(&src, &base, &dest).unwrap();
        assert_eq!(t, dest);
        assert!(dest.join("vault").join("cookies.bin").is_file());
        assert!(!dest.join("vault").join("run-1.txt").exists(), "plain cookie copies never travel");
        assert_eq!(moved_to(&base).as_deref(), Some(dest.to_string_lossy().as_ref()));
        // a second move to the same (now busy) folder goes into BakinData inside it
        let t2 = move_data(&src, &base, &dest).unwrap();
        assert_eq!(t2, dest.join("BakinData"));
        undo_move(&base).unwrap();
        assert!(moved_to(&base).is_none());
        undo_move(&base).unwrap();
        let _ = std::fs::remove_dir_all(&root);
    }
}