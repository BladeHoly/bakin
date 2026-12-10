//! The updater in the running app (PLAN-1.0 β B2/B7; the rules and the package format are in
//! `bakin_core::update`).
//!
//! * By itself (if «Buscar y bajar solas» is on): 30 s after start, never mid-game, then every
//!   6 h; a newer version is downloaded and verified in the background. A version that failed to
//!   open after a swap is not downloaded again by itself.
//! * Installed only on the user's OK (`install`): never with a download running (it would be cut:
//!   Bakin says so and keeps the update for later), and while music plays it asks first (the
//!   music stops a few seconds and goes on where it was after the restart: `--resume-play`).
//!   «Al salir» (`at_quit`) is that OK given in advance.
//! * `--apply-update <plan.json>` ([`helper`]) is a copy of Bakin, from the data folder, that
//!   waits for Bakin to close, swaps the package in, checks the new exe and its first window, and
//!   puts everything back if they fail.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use bakin_core::update::{self as core, Found, Saved};
use futures::channel::mpsc::UnboundedSender;
use serde_json::{json, Value};

pub const VERSION: &str = match option_env!("BAKIN_VERSION") {
    Some(v) => v,
    None => env!("CARGO_PKG_VERSION"),
};

#[derive(Clone, Debug, PartialEq)]
pub enum Phase {
    Idle,
    Checking,
    UpToDate,
    /// newer, but only the installer is published: say so, with where to get it
    InstallerOnly { version: String },
    Downloading { version: String, got: u64, total: Option<u64> },
    Ready { version: String, notes: Option<String> },
    Failed { message: String },
}

pub struct Updater {
    data_dir: PathBuf,
    exe: PathBuf,
    phase: Mutex<Phase>,
    busy: Mutex<bool>,
    wake: Mutex<Option<UnboundedSender<()>>>,
}

impl Updater {
    /// Starts the automatic checks (nothing online before 30 s, OPT I4).
    pub fn start(data_dir: &Path, exe: PathBuf, wake: UnboundedSender<()>) -> Arc<Updater> {
        let s = Saved::load(data_dir);
        let phase = match s.ready {
            // a package verified last time and still there
            Some((version, file, notes)) if core::dir(data_dir).join(&file).is_file() && core::is_newer(VERSION, &version) => Phase::Ready { version, notes },
            _ => Phase::Idle,
        };
        let u = Arc::new(Updater { data_dir: data_dir.to_path_buf(), exe, phase: Mutex::new(phase), busy: Mutex::new(false), wake: Mutex::new(Some(wake)) });
        let me = u.clone();
        std::thread::Builder::new()
            .name("bakin-update".into())
            .spawn(move || {
                std::thread::sleep(core::AUTO_AFTER);
                loop {
                    if Saved::load(&me.data_dir).auto && !bakin_core::job::game_mode() && core::source().is_some() {
                        me.check_blocking(false);
                    }
                    std::thread::sleep(core::AUTO_EVERY);
                }
            })
            .ok();
        u
    }

    pub fn phase(&self) -> Phase {
        self.phase.lock().unwrap().clone()
    }

    fn set(&self, p: Phase) {
        *self.phase.lock().unwrap() = p;
        if let Some(w) = self.wake.lock().unwrap().as_ref() {
            let _ = w.unbounded_send(());
        }
    }

    /// Looks (and downloads what's new) on a thread of its own.
    pub fn check(self: &Arc<Self>, by_hand: bool) {
        let me = self.clone();
        std::thread::spawn(move || me.check_blocking(by_hand));
    }

    /// One check: by hand it always goes and may fetch a version that failed before.
    pub fn check_blocking(&self, by_hand: bool) {
        {
            let mut b = self.busy.lock().unwrap();
            if *b {
                return;
            }
            *b = true;
        }
        let ready_before = matches!(self.phase(), Phase::Ready { .. });
        let Some(src) = core::source() else {
            self.set(Phase::Failed { message: "Esta copia de prueba no busca actualizaciones (falta BAKIN_UPDATE_URL).".into() });
            *self.busy.lock().unwrap() = false;
            return;
        };
        if !ready_before {
            self.set(Phase::Checking);
        }
        let next = match core::check(&src, VERSION) {
            Err(message) => Phase::Failed { message },
            Ok(Found::UpToDate) => Phase::UpToDate,
            Ok(Found::InstallerOnly(r)) => Phase::InstallerOnly { version: r.version },
            Ok(Found::New(r)) => {
                let failed = Saved::load(&self.data_dir).failed.contains(&r.version);
                let have = matches!(self.phase(), Phase::Ready { ref version, .. } if *version == r.version);
                if have {
                    self.phase()
                } else if failed && !by_hand {
                    Phase::Failed { message: bakin_core::i18n::tr("La versión {v} no arrancó la última vez: búscala a mano para probar de nuevo.").replace("{v}", &r.version) }
                } else {
                    let version = r.version.clone();
                    self.set(Phase::Downloading { version: version.clone(), got: 0, total: None });
                    let mut last = Instant::now();
                    let res = core::download(&src, &r, &self.data_dir, &mut |got, total| {
                        if last.elapsed() > Duration::from_millis(250) {
                            last = Instant::now();
                            self.set(Phase::Downloading { version: version.clone(), got, total });
                        }
                    });
                    match res {
                        Ok(_) => Phase::Ready { version, notes: r.notes.clone() },
                        Err(message) => Phase::Failed { message },
                    }
                }
            }
        };
        // a check that failed doesn't hide a package that's ready
        let keep = ready_before && matches!(next, Phase::Failed { .. } | Phase::UpToDate);
        if !keep {
            self.set(next);
        }
        *self.busy.lock().unwrap() = false;
    }

    pub fn ready(&self) -> Option<String> {
        match self.phase() {
            Phase::Ready { version, .. } => Some(version),
            _ => None,
        }
    }

    pub fn status_json(&self, music: bool, busy: bool) -> Value {
        let s = Saved::load(&self.data_dir);
        let mut v = match self.phase() {
            Phase::Idle => json!({ "state": "idle" }),
            Phase::Checking => json!({ "state": "checking" }),
            Phase::UpToDate => json!({ "state": "up_to_date" }),
            Phase::InstallerOnly { version } => json!({ "state": "installer_only", "version": version,
                "message": bakin_core::i18n::tr("Hay una versión nueva ({v}) que se instala con el instalador: bájalo de la página de Bakin.").replace("{v}", &version) }),
            Phase::Downloading { version, got, total } => json!({ "state": "downloading", "version": version, "progress": { "got": got, "total": total } }),
            Phase::Ready { version, notes } => json!({ "state": "ready", "version": version, "notes": notes }),
            Phase::Failed { message } => json!({ "state": "failed", "message": message }),
        };
        v["current"] = json!(VERSION);
        v["auto"] = json!(s.auto);
        v["at_quit"] = json!(s.at_quit);
        v["failed"] = json!(s.failed);
        v["music"] = json!(music);
        v["busy"] = json!(busy);
        v
    }

    /// Bakin closes and the helper updates it. `relaunch`: open the new one after (false at quit).
    pub fn launch(&self, relaunch: bool, resume_music: bool) -> Result<(), String> {
        let key = core::source().map(|s| s.pubkey).unwrap_or_else(|| core::PUBKEY.to_string());
        let plan = match core::plan(&self.data_dir, &self.exe, VERSION, &key, relaunch, resume_music) {
            Ok(p) => p,
            Err(e) => {
                // a package gone or changed: forget it, the next check fetches it again
                if !e.contains("ya no está en") {
                    let mut s = Saved::load(&self.data_dir);
                    s.ready = None;
                    let _ = s.save(&self.data_dir);
                    self.set(Phase::Failed { message: e.clone() });
                }
                return Err(e);
            }
        };
        let dir = core::dir(&self.data_dir);
        // helpers of earlier runs, if any are left
        if let Ok(rd) = std::fs::read_dir(&dir) {
            for e in rd.flatten() {
                let n = e.file_name().to_string_lossy().into_owned();
                if n.starts_with("bakin-updater-") || n.starts_with("ok-") {
                    let _ = std::fs::remove_file(e.path());
                }
            }
        }
        let plan_file = dir.join("plan.json");
        bakin_core::write_json_atomic(&plan_file, &plan.to_json(), Some(2)).map_err(|e| e.to_string())?;
        let helper = dir.join(format!("bakin-updater-{}.exe", plan.token));
        std::fs::copy(&self.exe, &helper).map_err(|e| format!("No se pudo preparar la actualización ({e})."))?;
        let mut cmd = std::process::Command::new(&helper);
        cmd.arg("--apply-update").arg(&plan_file);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0000_0008 | 0x0000_0200); // DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP
        }
        cmd.spawn().map_err(|e| format!("No se pudo empezar la actualización ({e})."))?;
        Ok(())
    }
}

/// What an OK to update does now (C363): nothing ready, a download running (it would be cut: kept
/// for later, said why), music playing without its own OK (ask first), or go.
#[derive(Debug, PartialEq, Eq)]
pub enum Gate {
    NothingReady,
    Busy,
    AskMusic,
    Go,
}

pub fn gate(ready: bool, busy: bool, playing: bool, music_ok: bool) -> Gate {
    match () {
        _ if !ready => Gate::NothingReady,
        _ if busy => Gate::Busy,
        _ if playing && !music_ok => Gate::AskMusic,
        _ => Gate::Go,
    }
}

// ------------------------------------------------------------------ the helper

fn log(data_dir: &Path, line: &str) {
    use std::io::Write as _;
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(core::dir(data_dir).join("helper.log")) {
        let _ = writeln!(f, "{line}");
    }
}

/// Waits for a process to end (true), or gives up after `limit`.
fn wait_pid(pid: u32, limit: Duration) -> bool {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::Foundation::{CloseHandle, WAIT_OBJECT_0};
        use windows::Win32::System::Threading::{OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE};
        let Ok(h) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) else { return true }; // already gone
        let r = WaitForSingleObject(h, limit.as_millis() as u32);
        let _ = CloseHandle(h);
        r == WAIT_OBJECT_0
    }
    #[cfg(not(windows))]
    {
        let _ = (pid, limit);
        true
    }
}

/// Runs `exe --self-check` and reads the version it says (20 s at most).
fn self_check(exe: &Path) -> Result<String, String> {
    let mut cmd = std::process::Command::new(exe);
    cmd.arg("--self-check").stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null());
    // never a Windows error box for a broken exe: refused here (job::guard)
    bakin_core::job::guard(&cmd).map_err(|e| format!("no arranca ({e})"))?;
    let mut child = cmd.spawn().map_err(|e| format!("no arranca ({e})"))?;
    let t = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if t.elapsed() < Duration::from_secs(20) => std::thread::sleep(Duration::from_millis(100)),
            _ => {
                let _ = child.kill();
                return Err("no respondió".into());
            }
        }
    }
    let mut out = String::new();
    use std::io::Read as _;
    if let Some(mut o) = child.stdout.take() {
        let _ = o.read_to_string(&mut out);
    }
    let v: Value = serde_json::from_str(out.trim()).map_err(|_| "no respondió como Bakin".to_string())?;
    v.get("version").and_then(Value::as_str).map(str::to_string).ok_or_else(|| "no respondió como Bakin".into())
}

/// How long the new Bakin has to open its window after the swap.
fn open_limit() -> Duration {
    Duration::from_secs(90)
}

/// The new exe answered the version it was meant to be (`v` or not).
fn same_version(reported: &str, planned: &str) -> bool {
    let n = |s: &str| s.trim().trim_start_matches('v').to_string();
    !n(planned).is_empty() && n(reported) == n(planned)
}

/// The plan `--apply-update` was given is the one Bakin writes (`<data>\updates\plan.json`), on
/// this PC, not a file anywhere else (a share, a download): B5, QA C581.
pub fn plan_is_ours(plan_file: &Path, data_dir: &Path) -> bool {
    let canon = |p: &Path| std::fs::canonicalize(p).ok().map(|p| p.display().to_string().to_lowercase());
    let raw = plan_file.display().to_string();
    if raw.starts_with(r"\\") && !raw.starts_with(r"\\?\") {
        return false; // UNC
    }
    matches!((canon(plan_file), canon(&core::dir(data_dir).join("plan.json"))), (Some(a), Some(b)) if a == b)
}

/// `bakin --apply-update <plan.json>`: the exit code.
pub fn helper(plan_file: &Path) -> i32 {
    let Some(plan) = std::fs::read_to_string(plan_file).ok().and_then(|s| serde_json::from_str::<Value>(&s).ok()).and_then(|v| core::Plan::from_json(&v)) else {
        return 2;
    };
    // the package sits next to its plan (downloaded there): never one from elsewhere
    let same_dir = |a: Option<&Path>, b: Option<&Path>| matches!((a.and_then(|p| std::fs::canonicalize(p).ok()), b.and_then(|p| std::fs::canonicalize(p).ok())), (Some(x), Some(y)) if x == y);
    if !same_dir(plan.package.parent(), plan_file.parent()) {
        return 2;
    }
    let Some(data_dir) = plan_file.parent().and_then(Path::parent).map(Path::to_path_buf) else { return 2 };
    let exe = plan.target_dir.join(&plan.exe_name);
    let relaunch_old = |why: &str| {
        log(&data_dir, &format!("volver a la {}: {why}", plan.from_version));
        core::write_result(&data_dir, false, &plan.from_version, &plan.version, Some(why));
        if plan.relaunch && exe.is_file() {
            let _ = std::process::Command::new(&exe).arg("--update-failed").arg(&plan.version).spawn();
        }
    };
    log(&data_dir, &format!("{} → {}: esperando que Bakin cierre ({})", plan.from_version, plan.version, plan.wait_pid));
    if !wait_pid(plan.wait_pid, Duration::from_secs(60)) {
        // Bakin is still open: nothing was touched, nothing to reopen
        log(&data_dir, "Bakin no se cerró: no se tocó nada");
        core::write_result(&data_dir, false, &plan.from_version, &plan.version, Some(&bakin_core::i18n::tr("Bakin no se cerró a tiempo.")));
        return 1;
    }
    // checked again: the file sat on disk since its download
    let key = core::source().map(|s| s.pubkey).unwrap_or_else(|| core::PUBKEY.to_string());
    let sig = std::fs::read_to_string(plan.package.with_file_name(format!("{}.sig", plan.package.file_name().unwrap_or_default().to_string_lossy()))).unwrap_or_default();
    let data = std::fs::read(&plan.package).unwrap_or_default();
    if let Err(e) = core::verify(&data, &sig, &key, &plan.version) {
        relaunch_old(&format!("firma: {e}"));
        return 1;
    }
    // unpack the bytes just verified, never the file again (B5, QA C589)
    let mut swap = match core::stage_data(&data, &plan.target_dir, &plan.exe_name) {
        Ok(s) => s,
        Err(e) => {
            relaunch_old(&e);
            return 1;
        }
    };
    if let Err(e) = swap.commit() {
        relaunch_old(&e);
        return 1;
    }
    match self_check(&exe) {
        // exactly the version planned (B5, QA C586): never an older one (the check was inverted)
        Ok(v) if same_version(&v, &plan.version) => {}
        Ok(v) => {
            swap.rollback();
            relaunch_old(&format!("la nueva dice ser la {v}"));
            return 1;
        }
        Err(e) => {
            swap.rollback();
            relaunch_old(&format!("{} {e}", bakin_core::i18n::tr("La versión nueva")));
            return 1;
        }
    }
    if !plan.relaunch {
        swap.finish();
        core::write_result(&data_dir, true, &plan.from_version, &plan.version, None);
        log(&data_dir, "listo (al salir)");
        return 0;
    }
    let marker = core::ok_marker(&data_dir, &plan.token);
    let _ = std::fs::remove_file(&marker);
    log(&data_dir, &format!("abrir la nueva (música: {})", plan.resume_music));
    let mut cmd = std::process::Command::new(&exe);
    cmd.arg("--updated-from").arg(&plan.from_version).arg("--update-token").arg(&plan.token);
    if plan.resume_music {
        cmd.arg("--resume-play");
    }
    let mut child = match bakin_core::job::guard(&cmd).and_then(|_| cmd.spawn()) {
        Ok(c) => c,
        Err(e) => {
            swap.rollback();
            relaunch_old(&e.to_string());
            return 1;
        }
    };
    let t = Instant::now();
    loop {
        if marker.exists() {
            let _ = std::fs::remove_file(&marker);
            swap.finish();
            core::write_result(&data_dir, true, &plan.from_version, &plan.version, None);
            log(&data_dir, "listo: la nueva abrió");
            return 0;
        }
        let ended = matches!(child.try_wait(), Ok(Some(_)));
        if ended || t.elapsed() > open_limit() {
            let _ = child.kill();
            let _ = child.wait();
            swap.rollback();
            relaunch_old(if ended { "la versión nueva se cerró al abrir" } else { "la versión nueva no abrió su ventana" });
            return 1;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

/// The new Bakin, once its window is up: tells the helper it opened.
pub fn confirm_opened(data_dir: &Path, args: &[String]) {
    if let Some(token) = args.iter().position(|a| a == "--update-token").and_then(|i| args.get(i + 1)) {
        let m = core::ok_marker(data_dir, token);
        let _ = std::fs::create_dir_all(core::dir(data_dir));
        let _ = std::fs::write(m, VERSION);
    }
}

/// `--self-check`: the version, for the helper.
pub fn self_check_answer() -> String {
    json!({ "version": VERSION, "app": "bakin" }).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plan_that_cant_be_read_does_nothing() {
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("updates").join("plan.json");
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, "{}").unwrap();
        assert_eq!(helper(&p), 2);
        assert!(!t.path().join("updates").join("last.json").exists());
    }

    #[test]
    fn a_package_the_release_key_didnt_sign_never_touches_bakin() {
        let t = tempfile::tempdir().unwrap();
        let fx = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/core/update");
        let app = t.path().join("Bakin");
        std::fs::create_dir_all(&app).unwrap();
        std::fs::write(app.join("bakin.exe"), b"old").unwrap();
        let data = t.path().join("data");
        let up = core::dir(&data);
        std::fs::create_dir_all(&up).unwrap();
        std::fs::copy(fx.join("bakin-9.9.9.zip"), up.join("bakin-9.9.9.zip")).unwrap();
        let plan = core::Plan {
            package: up.join("bakin-9.9.9.zip"),
            version: "9.9.9".into(),
            from_version: "1.0.0".into(),
            target_dir: app.clone(),
            exe_name: "bakin.exe".into(),
            relaunch: false,
            token: "abc".into(),
            wait_pid: u32::MAX - 7,
            resume_music: false,
        };
        // signed with the fixtures' test key: this test runs without BAKIN_UPDATE_PUBKEY, so the
        // release key is used and the signature check stops it before any swap
        std::fs::write(up.join("bakin-9.9.9.zip.sig"), std::fs::read_to_string(fx.join("good.sig.b64")).unwrap()).unwrap();
        let pf = up.join("plan.json");
        bakin_core::write_json_atomic(&pf, &plan.to_json(), None).unwrap();
        assert_eq!(helper(&pf), 1);
        assert_eq!(std::fs::read(app.join("bakin.exe")).unwrap(), b"old", "a package the release key didn't sign never touches Bakin");
        let last: Value = serde_json::from_str(&std::fs::read_to_string(up.join("last.json")).unwrap()).unwrap();
        assert_eq!(last["result"], "rolled_back");
    }

    #[test]
    fn the_new_exe_must_be_exactly_the_planned_version() {
        // QA C586: an exe that says an older (or another) version is rolled back
        assert!(same_version("9.9.9", "9.9.9") && same_version("v9.9.9", "9.9.9"));
        assert!(!same_version("1.0.0", "9.9.9") && !same_version("10.0.0", "9.9.9") && !same_version("", ""));
    }

    #[test]
    fn only_bakins_own_plan_is_applied() {
        // QA C581: `--apply-update` with a plan from anywhere else is refused before it is read
        let t = tempfile::tempdir().unwrap();
        let data = t.path().join("data");
        let up = core::dir(&data);
        std::fs::create_dir_all(&up).unwrap();
        std::fs::write(up.join("plan.json"), "{}").unwrap();
        assert!(plan_is_ours(&up.join("plan.json"), &data));
        let other = t.path().join("elsewhere").join("updates");
        std::fs::create_dir_all(&other).unwrap();
        std::fs::write(other.join("plan.json"), "{}").unwrap();
        assert!(!plan_is_ours(&other.join("plan.json"), &data));
        assert!(!plan_is_ours(Path::new(r"\\host\share\updates\plan.json"), &data));
        assert!(!plan_is_ours(&up.join("missing.json"), &data));
        // a plan whose package lives somewhere else does nothing (and never relaunches anything)
        let app = t.path().join("Bakin");
        std::fs::create_dir_all(&app).unwrap();
        std::fs::write(app.join("marker.exe"), b"x").unwrap();
        let plan = core::Plan {
            package: other.join("bakin-9.9.9.zip"),
            version: "9.9.9".into(),
            from_version: "1.0.0".into(),
            target_dir: app.clone(),
            exe_name: "marker.exe".into(),
            relaunch: true,
            token: "abc".into(),
            wait_pid: u32::MAX - 7,
            resume_music: false,
        };
        bakin_core::write_json_atomic(&up.join("plan.json"), &plan.to_json(), None).unwrap();
        assert_eq!(helper(&up.join("plan.json")), 2);
        assert!(!up.join("last.json").exists());
    }

    #[test]
    fn an_update_never_cuts_a_download_and_asks_before_cutting_the_music() {
        assert_eq!(gate(false, false, false, false), Gate::NothingReady);
        assert_eq!(gate(true, true, false, true), Gate::Busy, "a download running: never, even with the music's OK");
        assert_eq!(gate(true, false, true, false), Gate::AskMusic);
        assert_eq!(gate(true, false, true, true), Gate::Go);
        assert_eq!(gate(true, false, false, false), Gate::Go, "nothing playing: the OK is enough");
    }

    #[test]
    fn the_version_answers_as_json() {
        let v: Value = serde_json::from_str(&self_check_answer()).unwrap();
        assert_eq!(v["version"], VERSION);
    }
}
