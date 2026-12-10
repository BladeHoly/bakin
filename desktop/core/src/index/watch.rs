//! Watching the library's folders (PLAN-1.0 I9; OPT E3): what yt-dlp leaves, what the user
//! copies in by hand, appears by itself, without the web UI's «re-read every 4 s».
//!
//! * `notify` (ReadDirectoryChangesW) on the download folder and each of the user's folders,
//!   **fixed drives only** (a network share or a USB disk is never watched: rescanned when
//!   the user asks, OPT E7).
//! * Partial downloads are ignored (`.part`, `.ytdl`, `.tmp`, `.part-frag…`, `x.f251.webm`,
//!   `.partial/`, Bakin's own temporary files): nothing to show until the file is complete.
//! * **Debounce**: one rescan after [`DEBOUNCE`] without a change (at most every
//!   `10 × debounce` while changes keep coming), incremental, and the files the events named
//!   are read again even with the same size and second (a song retagged). A change to a
//!   `.bakin-meta.json` (the engine wrote Wallhaven's tags) only re-reads favourites and tags.
//! * `on_change` is called only when something the window shows changed.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use notify::{RecursiveMode, Watcher};

use super::Index;
use crate::ids;

/// Quiet time before a rescan (OPT E3).
pub const DEBOUNCE: Duration = Duration::from_secs(2);

/// A change to this path doesn't count (a download in progress, a temporary file).
pub fn ignored(path: &Path) -> bool {
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    if name == ids::META_FILE {
        return false;
    }
    if ids::skip_file(&name) || name.to_lowercase().ends_with(".tmp") {
        return true;
    }
    // yt-dlp's and Windows' own folders (not any dot folder: the root itself may be under one;
    // a change in a hidden subfolder costs a rescan that finds nothing new)
    path.parent().is_some_and(|p| {
        p.components().any(|c| matches!(c.as_os_str().to_string_lossy().to_lowercase().as_str(), ".partial" | "$recycle.bin" | "system volume information"))
    })
}

/// The watcher; dropping it stops watching.
pub struct Watching {
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Drop for Watching {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// Watch `index`'s folders; `on_change` after each rescan that changed something.
pub fn start(index: Arc<Index>, debounce: Duration, on_change: impl Fn() + Send + 'static) -> Watching {
    let stop = Arc::new(AtomicBool::new(false));
    let s = stop.clone();
    let thread = std::thread::Builder::new()
        .name("bakin-index-watch".into())
        .spawn(move || run(index, debounce, on_change, s))
        .ok();
    Watching { stop, thread }
}

fn run(index: Arc<Index>, debounce: Duration, on_change: impl Fn(), stop: Arc<AtomicBool>) {
    super::lower_priority();
    let (tx, rx) = std::sync::mpsc::channel::<notify::Result<notify::Event>>();
    let Ok(mut watcher) = notify::recommended_watcher(tx) else { return };
    let mut watched: Vec<PathBuf> = Vec::new();
    let mut generation = u64::MAX;
    let mut checked = Instant::now() - Duration::from_secs(60);
    let mut pending: HashSet<PathBuf> = HashSet::new();
    let (mut first, mut last) = (None::<Instant>, Instant::now());
    while !stop.load(Ordering::SeqCst) {
        // the folders change (one added, the download folder moved): watch the new set
        if index.generation() != generation || checked.elapsed() > Duration::from_secs(5) {
            generation = index.generation();
            checked = Instant::now();
            let want = index.watch_roots();
            if want != watched {
                for p in &watched {
                    let _ = watcher.unwatch(p);
                }
                watched = want.into_iter().filter(|p| watcher.watch(p, RecursiveMode::Recursive).is_ok()).collect();
            }
        }
        match rx.recv_timeout(Duration::from_millis(100)) {
            Ok(Ok(ev)) => {
                if matches!(ev.kind, notify::EventKind::Access(_)) {
                    continue;
                }
                let fresh: Vec<PathBuf> = ev.paths.into_iter().filter(|p| !ignored(p)).collect();
                if !fresh.is_empty() {
                    pending.extend(fresh);
                    last = Instant::now();
                    first.get_or_insert(last);
                }
            }
            Ok(Err(_)) => {}
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
        }
        let due = first.is_some_and(|f| last.elapsed() >= debounce || f.elapsed() >= debounce * 10);
        if !due {
            continue;
        }
        let paths: Vec<PathBuf> = pending.drain().collect();
        first = None;
        let meta_only = paths.iter().all(|p| p.file_name().is_some_and(|n| n == ids::META_FILE));
        let changed = if meta_only {
            index.refresh_meta()
        } else {
            let force: HashSet<String> = paths.iter().filter(|p| p.is_file()).map(|p| ids::path_str(p)).collect();
            index.refresh_paths(&force)
        };
        if changed {
            on_change();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_ignored() {
        for p in [r"C:\dl\Música\Tema.webm.part", r"C:\dl\Música\Tema.f251.webm", r"C:\dl\x.part-frag3", r"C:\dl\.partial\a.mp3", r"C:\dl\.bakin-meta12ab.tmp", r"C:\dl\desktop.ini"] {
            assert!(ignored(Path::new(p)), "{p}");
        }
        for p in [r"C:\dl\Música\Tema.opus", r"C:\dl\Wallhaven\.bakin-meta.json", r"C:\dl\a.jpg"] {
            assert!(!ignored(Path::new(p)), "{p}");
        }
    }
}
