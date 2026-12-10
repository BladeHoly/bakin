//! What Configuración asks the app for (`bakin_ui::main_window::settings::SettingsHost`, PLAN-1.0
//! α7 P7): the data folder, whether this binary may write the user's files, game mode, what
//! Bakin's processes use, the clipboard watch, moving the download folders, Explorer.
//!
//! «Iniciar con Windows», the global shortcuts' registration, the data folder's move and the
//! home server belong to other parts of the native app; until they're here, their defaults make
//! Configuración say so.

use std::path::{Path, PathBuf};

use bakin_ui::main_window::settings::{Mover, SettingsHost};

pub struct AppHost {
    pub data_dir: PathBuf,
    /// A test copy, or the native app as the one in use (the real library, β B3): settings are written.
    pub writable: bool,
    /// «En tu casa» (home.rs), where this binary may serve.
    pub home: Option<std::sync::Arc<crate::home::AppHome>>,
}

impl SettingsHost for AppHost {
    fn backup(&self) -> Option<bakin_ui::main_window::settings_backup::Backups> {
        self.writable.then(|| std::sync::Arc::new(crate::backups::AppBackups { data_dir: self.data_dir.clone() }) as _)
    }

    fn home(&self) -> Option<bakin_ui::main_window::settings_backup::Home> {
        self.home.clone().map(|h| h as _)
    }

    fn data_dir(&self) -> PathBuf {
        self.data_dir.clone()
    }

    fn writable(&self) -> bool {
        self.writable
    }

    fn game_mode(&self) -> bool {
        bakin_core::job::game_mode()
    }

    fn usage(&self) -> Option<fn() -> Vec<(String, f64)>> {
        Some(usage)
    }

    fn set_clipboard(&self, on: bool) {
        crate::links::CLIPBOARD_ON.store(on, std::sync::atomic::Ordering::Relaxed);
    }

    fn open_folder(&self, path: &Path) {
        // a test copy never opens Explorer (it would take the foreground)
        if bakin_ui::window::is_test_copy() {
            return;
        }
        let _ = std::fs::create_dir_all(path);
        let _ = std::process::Command::new("explorer.exe").arg(path).spawn();
    }

    /// The extension's folder: next to the exe (the installed Bakin, its `extension/`), else
    /// the repository's (a build in target/).
    fn extension_folder(&self) -> Option<PathBuf> {
        let exe = std::env::current_exe().ok()?;
        exe.ancestors().skip(1).take(6).map(|d| d.join("extension")).find(|d| d.join("manifest.json").is_file())
    }

    fn mover(&self) -> Option<Mover> {
        Some(move_downloads)
    }
}

/// Bakin's processes now (this one and what it started), in MB like the Task Manager.
fn usage() -> Vec<(String, f64)> {
    let s = bakin_core::measure::sample_once();
    let me = std::process::id();
    s.processes
        .into_iter()
        .map(|(pid, exe, mb)| {
            let what = if pid == me {
                bakin_core::i18n::tr("Bakin (ventana y reproductor)").into_owned()
            } else if exe.to_ascii_lowercase().contains("yt-dlp") {
                bakin_core::i18n::tr("yt-dlp (una descarga)").into_owned()
            } else if exe.to_ascii_lowercase().contains("ffmpeg") {
                bakin_core::i18n::tr("ffmpeg (convirtiendo)").into_owned()
            } else {
                exe
            };
            (what, mb)
        })
        .collect()
}

/// `relocate::move_accounts` with the real file system: only Bakin's folders, checked across
/// drives; refused when the target is inside the data folder or the old one.
fn move_downloads(from: &Path, to: &Path, only: Option<&[String]>, progress: &dyn Fn(f32, String)) -> Result<Vec<String>, String> {
    let data = bakin_core::paths::data_dir();
    if let Some(why) = bakin_core::relocate::check_target(from, to, &data) {
        return Err(why);
    }
    let r = bakin_core::relocate::move_accounts(
        from,
        to,
        only,
        &|v| {
            let total = v.get("total").and_then(|x| x.as_f64()).unwrap_or(0.0);
            let done = v.get("done").and_then(|x| x.as_f64()).unwrap_or(0.0);
            let folder = v.get("folder").and_then(|x| x.as_str()).unwrap_or("").to_string();
            progress(if total > 0.0 { (done / total) as f32 } else { 0.0 }, folder);
        },
        &bakin_core::relocate::Fs,
    );
    if r.moved.is_empty() && !r.skipped.is_empty() {
        let why = r.skipped.iter().filter_map(|s| s.get("reason").and_then(|x| x.as_str())).next().unwrap_or("No se movió nada.");
        return Err(why.to_string());
    }
    Ok(r.moved)
}
