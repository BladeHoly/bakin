//! `bakin`: the 1.0 app (PLAN-1.0 §3), the product since β B3: the main window opens the user's
//! library, player and download queue (it replaces the 0.x Tauri app that 0.24 users have).
//!
//!   bakin               the main window: the real library, player and queue
//!                       (BAKIN_SAMPLE=1 in a test copy: the sample library instead, see [`Mode`])
//!   bakin --gallery     every base component, to look at them
//!   bakin --mini [--music <folder>]   «Modo mínimo» with the player and the tray (mini.rs)
//!   --at X Y / --size W H   where and how big (logical px), for test runs on another monitor
//!   --kit-shots DIR / --compose DIR   (feature `shot`) the kit's comparison with the web (kit_shots.rs)
//!
//! Windows open hidden and unfocused and are shown without activating (never above a game).
//! `BAKIN_MEASURE=1` prints `first_frame_ms` and the private working set after 3 s on stderr and,
//! in a test copy (`BAKIN_HOME`), writes `measure.json` (A8); `--quit-after <ms>` closes it on
//! its own. Built with `--features probe` and run with `BAKIN_HOME` + `BAKIN_PROBE=1`, it serves
//! the test probe (A5, `bakin_ui::probe`) for `packaging/ui-smoke.ps1 -Native`.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use bakin_ui::bakin::gallery::BakinGallery;
use bakin_ui::{gallery::Gallery, images, main_window, shell};
use gpui::AppContext as _;

/// `--piece <name>`: a frameless window of our own with one piece (no title bar, no backdrop),
/// shown without activating, like every Bakin window.
fn open_piece(name: String, w: f32, h: f32, at: Option<(f32, f32)>, cx: &mut gpui::App) -> gpui::Result<(gpui::AnyWindowHandle, Instant)> {
    let bounds = match at {
        Some((x, y)) => gpui::Bounds { origin: gpui::point(gpui::px(x), gpui::px(y)), size: gpui::size(gpui::px(w), gpui::px(h)) },
        None => bakin_ui::window::centered(cx, w, h),
    };
    let mut options = bakin_ui::window::options(bounds, "Bakin · pieza");
    options.window_min_size = None;
    options.display_id = cx.displays().iter().find(|d| d.bounds().contains(&bounds.center())).map(|d| d.id());
    let handle = cx.open_window(options, move |_, cx| cx.new(|_| BakinGallery::new(Some(name.into()))))?;
    Ok((handle.into(), Instant::now()))
}

/// What the main window runs on (β B3: the real one unless a test copy asks for the sample).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Mode {
    /// the library from the Rust index and music core, the real player (silent with BAKIN_MUTE)
    real: bool,
    /// this binary's download queue and scheduler
    queue: bool,
}

/// * The product (and any run without `BAKIN_HOME`): the real library, player and queue.
/// * A test copy (`BAKIN_HOME`) with `BAKIN_SAMPLE=1` (or `BAKIN_SAMPLE_SONGS=<n>`): the sample
///   library and the sample player (generated names, no file, no sound) for the smoke, the
///   comparison with the web and the gate's 5200 songs; with `BAKIN_QUEUE=rust` too, the queue runs
///   beside it (the smoke's fake yt-dlp, never the network).
/// * Outside a test copy the sample is refused (the user's Bakin never shows made-up songs).
fn mode(test_copy: bool, sample: Option<&str>, sample_songs: bool, queue_flag: Option<&str>) -> Mode {
    let asked = sample.is_some_and(|v| v == "1") || sample_songs;
    if !(test_copy && asked) {
        return Mode { real: true, queue: true };
    }
    Mode { real: false, queue: queue_flag == Some("rust") }
}

fn mode_from_env() -> Mode {
    let test_copy = std::env::var_os("BAKIN_HOME").is_some();
    let sample = std::env::var("BAKIN_SAMPLE").ok();
    let songs = std::env::var_os("BAKIN_SAMPLE_SONGS").is_some();
    let m = mode(test_copy, sample.as_deref(), songs, std::env::var("BAKIN_QUEUE").ok().as_deref());
    if m.real && (sample.is_some() || songs) {
        tracing::warn!("BAKIN_SAMPLE is only for a test copy (BAKIN_HOME): the real library opens");
    }
    m
}

/// «v…» next to the brand: this build's version (the sample's frame keeps the reference's).
struct AppStatus(gpui::SharedString);

impl main_window::Status for AppStatus {
    fn version(&self) -> gpui::SharedString {
        self.0.clone()
    }
    fn downloads(&self) -> Option<main_window::data::Downloads> {
        None
    }
    fn update(&self) -> Option<gpui::SharedString> {
        None
    }
}

#[cfg(test)]
mod mode_tests {
    use super::{mode, Mode};

    const REAL: Mode = Mode { real: true, queue: true };

    /// β B3 (QA C530): the installed Bakin opens the user's library and queue by itself; the sample
    /// library is a test copy's, only when it asks.
    #[test]
    fn the_real_library_is_the_default_and_the_sample_only_a_test_copys() {
        assert_eq!(mode(false, None, false, None), REAL);
        assert_eq!(mode(true, None, false, None), REAL);
        // the old flags mean nothing now: BAKIN_LIB is gone, BAKIN_QUEUE only beside the sample
        assert_eq!(mode(true, None, false, Some("rust")), REAL);
        assert_eq!(mode(true, Some("1"), false, None), Mode { real: false, queue: false });
        assert_eq!(mode(true, Some("1"), false, Some("rust")), Mode { real: false, queue: true });
        assert_eq!(mode(true, None, true, None), Mode { real: false, queue: false });
        assert_eq!(mode(true, Some("0"), false, None), REAL);
        // never in the user's own Bakin, whatever its environment says
        assert_eq!(mode(false, Some("1"), true, Some("rust")), REAL);
    }
}

fn arg_value(args: &[String], name: &str) -> Option<String> {
    args.iter().position(|a| a == name).and_then(|i| args.get(i + 1).cloned())
}

mod backups;
mod catalog;
mod covers;
mod downloads;
mod engine;
/// «En tu casa»: the home server with this binary's library and queue
mod home;
/// what the installer asks of Bakin: `--forget-data` (the uninstaller's «also my data»)
mod install;
#[cfg(feature = "shot")]
mod kit_shots;
mod library;
mod links;
/// MusicBrainz, the Cover Art Archive and LRCLIB (β part 7), only with their settings on
mod lookups;
/// the shell's log: tracing + log, redacted, rotating under the data folder (P3)
mod logs;
/// Imágenes (α7 P4–P6): «Poner de fondo», «Fondo N», deleting wallpapers with one «Deshacer»
mod photos;
mod playback;
/// Wallhaven's search, collections and account state in Rust (α7 P1)
mod wh_search;
mod prefs;
mod settings_host;
/// β B2: tray, global shortcuts, start with Windows and the updater for the main window
mod system;
mod tray;
mod update;
/// `bakin --mini` (α2): the mini, the player, the media keys and the tray.
mod mini;

fn main() {
    let started = Instant::now();
    // a `bakin://` start keeps only its links: never a flag smuggled in with it (B5, QA C581)
    let args: Vec<String> = links::launch_args(std::env::args().collect());
    // the uninstaller, after the user said yes: the data folder goes (nothing logged into it first).
    // Only as the first argument, as the uninstaller passes it.
    if args.get(1).is_some_and(|a| a == "--forget-data") {
        std::process::exit(install::forget_data(&args));
    }
    // the log first: what follows (the probe's hooks, the window) already lands in it
    logs::init(&bakin_core::paths::data_dir());
    #[cfg(feature = "probe")]
    bakin_ui::probe::install_hooks();
    // measure.json only in a test copy that asks (BAKIN_MEASURE=1 + BAKIN_HOME); else nothing
    let _ = bakin_core::measure::start_from_env();
    // the updater's questions to a Bakin exe (update.rs): no window, nothing else started
    if args.iter().any(|a| a == "--self-check") {
        println!("{}", update::self_check_answer());
        return;
    }
    // only as Bakin starts its helper: first argument, and the plan Bakin wrote in its own data
    // folder (B5, QA C581); any other plan file is refused before it is read
    if args.get(1).is_some_and(|a| a == "--apply-update") {
        let plan = args.get(2).map(std::path::PathBuf::from).unwrap_or_default();
        if !update::plan_is_ours(&plan, &bakin_core::paths::data_dir()) {
            std::process::exit(2);
        }
        std::process::exit(update::helper(&plan));
    }
    // the update test's «a new version that doesn't open» (a test copy only)
    if args.iter().any(|a| a == "--update-token") && bakin_core::hotkeys::is_test_copy() && std::env::var("BAKIN_UPDATE_SIMULATE_NO_START").is_ok_and(|v| v == "1") {
        std::process::exit(3);
    }
    // a browser starting Bakin to hand the extension's cookies (native messaging): no window
    if links::nmhost::is_invocation(&args) {
        std::process::exit(links::nmhost::run(&bakin_core::paths::data_dir()));
    }
    #[cfg(feature = "shot")]
    {
        let only = arg_value(&args, "--only").map(|v| v.split(',').map(str::to_string).collect::<Vec<_>>());
        if let Some(dir) = arg_value(&args, "--kit-shots") {
            let at = args.iter().position(|a| a == "--at").and_then(|i| Some((args.get(i + 1)?.parse().ok()?, args.get(i + 2)?.parse().ok()?)));
            kit_shots::run(dir.into(), only, at);
            return;
        }
        if let Some(out) = arg_value(&args, "--glass-board") {
            kit_shots::glass_board(
                out.into(),
                arg_value(&args, "--stage").map(Into::into),
                arg_value(&args, "--look").unwrap_or_default(),
                arg_value(&args, "--backdrop-out").map(Into::into),
                args.iter().any(|a| a == "--dialog"),
            );
            return;
        }
        if args.iter().any(|a| a == "--kit-list") {
            kit_shots::list();
            return;
        }
        if let Some(dir) = arg_value(&args, "--compose") {
            let out = arg_value(&args, "--out").unwrap_or_else(|| format!("{dir}/compare"));
            kit_shots::compose(std::path::Path::new(&dir), std::path::Path::new(&out), only);
            return;
        }
    }
    // Development Performance Telemetry (bakin_core::perf): off unless the user turned it on in
    // Configuración (ui-state.json) or BAKIN_TELEMETRY=1; local only, logs/perf.jsonl
    {
        let data = bakin_core::paths::data_dir();
        let on = bakin_core::ui_state::UiState::load(&bakin_core::ui_state::path(&data)).get(bakin_core::perf::PREF) == Some("on");
        bakin_core::perf::init(&data, on);
        bakin_core::perf::startup("main", &[]);
        // the thumbnail cache on disk keeps under its ~300 MB while Bakin runs (QA C1041)
        bakin_core::thumbs::start_pruning(data);
    }
    // what started this Bakin, never the links themselves (they can carry anything)
    let flags: Vec<&str> = args.iter().skip(1).filter(|a| a.starts_with("--")).map(String::as_str).collect();
    tracing::info!(version = update::VERSION, links = links::from_args(&args).len(), "bakin starts {flags:?}");
    if args.iter().any(|a| a == "--mini") {
        mini::run(args, started);
        return;
    }
    let gallery = args.iter().any(|a| a == "--gallery");
    // `--gallery bakin`: Bakin's own pieces (bakin_ui::bakin) instead of the base components
    let bakin_gallery = arg_value(&args, "--gallery").is_some_and(|v| v == "bakin");
    let piece = arg_value(&args, "--piece");
    let quit_after = arg_value(&args, "--quit-after").and_then(|v| v.parse::<u64>().ok());
    let measure = std::env::var("BAKIN_MEASURE").is_ok_and(|v| v == "1");
    let pair = |name: &str| -> Option<(f32, f32)> {
        let i = args.iter().position(|a| a == name)?;
        Some((args.get(i + 1)?.parse().ok()?, args.get(i + 2)?.parse().ok()?))
    };
    let at = pair("--at");
    let size = pair("--size");
    // started by Windows («Iniciar con Windows»): the tray only, the window stays hidden
    let background = args.iter().any(|a| a == bakin_core::autolaunch::BACKGROUND_ARG);
    let resume_play = args.iter().any(|a| a == "--resume-play");
    let args_for_update = args.clone();
    // one Bakin per data folder: a second one hands its bakin:// links to the first and goes
    let (link_tx, link_rx) = futures::channel::mpsc::unbounded::<String>();
    let _instance = if piece.is_none() && !gallery {
        let tx = link_tx.clone();
        match links::claim(&bakin_core::paths::data_dir(), &links::from_args(&args), move |l| {
            if l == links::SHOW {
                let _ = tx.unbounded_send(l);
            } else if let Some(x) = links::parse(&l) {
                let _ = tx.unbounded_send(x);
            }
        }) {
            Some(i) => Some(i),
            None => return,
        }
    } else {
        None
    };
    for l in links::from_args(&args).iter().filter_map(|l| links::parse(l)) {
        let _ = link_tx.unbounded_send(l);
    }

    gpui_platform::application().run(move |cx| {
        bakin_ui::init(cx);
        // Thumbnails: songs' covers (from the library's cache or the file's tags, at the size
        // drawn) and generated pictures for the sample library's `sample-N` keys
        let covers: Arc<covers::CoverKeys> = Arc::default();
        let main_window = piece.is_none() && !gallery;
        if main_window {
            let data_dir = bakin_core::paths::data_dir();
            images::install(Arc::new(covers::CoverThumbs { data_dir, keys: covers.clone(), samples: false }), cx);
        } else {
            images::install(Arc::new(images::GeneratedThumbs), cx);
        }
        shell::quit_with_last_window(cx);

        let opened = if let Some(name) = piece.clone() {
            // one Bakin piece on the flat window colour, no title bar and no backdrop: a piece on
            // its own, to look at or capture
            let (w, h) = size.unwrap_or_else(|| bakin_ui::bakin::gallery::piece_size(&name));
            open_piece(name, w, h, at, cx)
        } else if gallery && bakin_gallery {
            let (w, h) = size.unwrap_or((1240.0, 860.0));
            shell::open("Bakin · piezas", w, h, at, cx, |_, cx| cx.new(|_| BakinGallery::new(None)).into())
        } else if gallery {
            let (w, h) = size.unwrap_or((920.0, 760.0));
            shell::open("Bakin · componentes", w, h, at, cx, |window, cx| cx.new(|cx| Gallery::new(window, cx)).into())
        } else {
            // the main window (α4 U2–U4): sample data until the Rust index and music core land
            // the interface's language: ui-settings.json's `lang` (read only)
            let data_dir = bakin_core::paths::data_dir();
            bakin_core::i18n::set_lang(bakin_core::i18n::from_settings(&data_dir));
            // the real library (library.rs), player (bakin_media) and queue: the product (β B3);
            // the sample library only in a test copy that asks for it (mode)
            let Mode { real, queue } = mode_from_env();
            let rt = queue.then(|| downloads::Runtime::start(&data_dir));
            if let Some(rt) = &rt {
                rt.set_covers(covers.clone());
            }
            if let Some(rt) = rt.clone() {
                cx.on_app_quit(move |_| {
                    rt.shutdown();
                    async {}
                })
                .detach();
            }
            #[cfg(feature = "probe")]
            if let Some(r) = rt.clone() { bakin_ui::probe::set_engine(move |m, p| r.call(m, p)) }
            let mut lan_parts = None;
            let (lib, player): (Rc<dyn main_window::Library>, Option<Arc<dyn main_window::Playback>>) = if real {
                bakin_media::player::install_panic_policy();
                let mut lib = library::CoreLibrary::open(&data_dir, covers.clone());
                let (items, songs, pictures) = lib.sizes();
                bakin_core::perf::startup("library_ready", &[("items", items as f64), ("songs", songs as f64), ("pictures", pictures as f64)]);
                lib.dl = rt.clone();
                lan_parts = Some(lib.lan_parts());
                let p = Arc::new(playback::MediaPlayback::start(&data_dir, lib.counts()));
                // the media keys and Windows' overlay (QA C1010); a silent test copy leaves them be
                #[cfg(windows)]
                let media_keys = p.media_keys(&data_dir);
                #[cfg(not(windows))]
                let media_keys = false;
                #[cfg(feature = "probe")]
                bakin_ui::probe::publish("media_keys", serde_json::json!({ "on": media_keys, "wanted": bakin_media::smtc::wanted(), "player": "real" }));
                let _ = media_keys;
                let saver = p.clone();
                cx.on_app_quit(move |_| {
                    saver.save();
                    async {}
                })
                .detach();
                (Rc::new(lib), Some(p))
            } else {
                // BAKIN_SAMPLE_SONGS=<n>: another size of sample library (the gate's 5200, a tiny one)
                #[cfg(feature = "probe")]
                bakin_ui::probe::publish("media_keys", serde_json::json!({ "on": false, "wanted": bakin_media::smtc::wanted(), "player": "sample" }));
                let n = std::env::var("BAKIN_SAMPLE_SONGS").ok().and_then(|v| v.parse().ok());
                let lib = match n {
                    Some(n) => main_window::FakeLibrary::with_songs(n),
                    None => main_window::FakeLibrary::default(),
                };
                (Rc::new(lib), None)
            };
            let sys = system::start(data_dir.clone(), rt.clone(), background, arg_value(&args_for_update, "--updated-from"), real.then(|| covers.clone()), cx);
            let prefs = prefs::open();
            // the clipboard, opt-in: a copied link offers itself (never queued without a click)
            links::CLIPBOARD_ON.store(prefs.get("clipboard").as_deref() == Some("on"), std::sync::atomic::Ordering::Relaxed);
            {
                let tx = link_tx.clone();
                links::watch_clipboard(Arc::new(move |url| {
                    let _ = tx.unbounded_send(url);
                }));
            }
            // the comparison's screens (compare.ps1 -Screen): a test copy may open on Descargas,
            // Convertir or the hub («Un enlace»), never the user's Bakin
            let start = std::env::var("BAKIN_START").ok().filter(|_| std::env::var_os("BAKIN_HOME").is_some());
            let status: Rc<dyn main_window::Status> = if real { Rc::new(AppStatus(bakin_core::update::display_version(update::VERSION).into())) } else { Rc::new(main_window::FakeStatus::default()) };
            main_window::open(lib, status, prefs, player, size, at, cx).map(|(h, view)| {
                // Configuración (α7): what the app answers for it, and the first-run guide
                let writable = bakin_ui::window::is_test_copy() || real;
                // «En tu casa»: only where this binary owns the data (never next to the installed
                // app's server); it binds only when the user turned it on
                let home = writable.then(|| {
                    let (index, music) = lan_parts.clone().map(|(i, m)| (Some(i), Some(m))).unwrap_or((None, None));
                    let h = home::AppHome::new(data_dir.clone(), home::NativeLibrary { data_dir: data_dir.clone(), index, music, dl: rt.clone() });
                    h.autostart();
                    h
                });
                let host = settings_host::AppHost { data_dir: data_dir.clone(), writable, home };
                view.update(cx, |m, cx| {
                    m.set_settings_host(Rc::new(host), cx);
                    m.welcome_if_first_run(cx);
                });
                if let Some(s) = start.as_deref() {
                    let v = view.clone();
                    let _ = h.update(cx, |_, window, cx| {
                        v.update(cx, |m, cx| match s {
                            "downloads" => m.set_view(main_window::View::Downloads, window, cx),
                            "convert" => m.set_view(main_window::View::Convert, window, cx),
                            "hub" => m.open_pending(main_window::Pending::Hub { section: "link".into(), text: None }, cx),
                            _ => {}
                        })
                    });
                }
                if let Some(rt) = rt {
                    view.update(cx, |m, cx| m.set_downloads(Rc::new(downloads::Handle(rt)), cx));
                }
                sys.set_main(h, view.downgrade(), cx);
                // after an update: the helper waits for this to know the new Bakin opened
                update::confirm_opened(&data_dir, &args_for_update);
                if resume_play {
                    view.read(cx).playback.post(serde_json::json!({ "cmd": "play" }));
                }
                let mut rx = link_rx;
                let v = view.downgrade();
                let s = sys.clone();
                cx.spawn(async move |cx| {
                    use futures::StreamExt;
                    while let Some(l) = rx.next().await {
                        if l == links::SHOW {
                            // a second launch (or a click on the installed shortcut): this Bakin
                            let _ = cx.update(|cx| s.reopen(cx));
                            continue;
                        }
                        let _ = v.update(cx, |m, cx| m.outside_link(&l, cx));
                    }
                })
                .detach();
                (h, Instant::now())
            })
        };
        let (handle, drawn) = match opened {
            Ok(v) => v,
            Err(e) => {
                tracing::error!("could not open the window: {e:#}");
                eprintln!("bakin: could not open the window: {e:#}");
                cx.quit();
                return;
            }
        };
        let first_frame_ms = drawn.duration_since(started).as_secs_f64() * 1000.0;
        bakin_core::measure::first_frame();
        bakin_core::perf::startup("window_open", &[]);
        cx.on_app_quit(|_| {
            bakin_core::perf::finish();
            async {}
        })
        .detach();
        #[cfg(feature = "probe")]
        let _ = bakin_ui::probe::start(handle, first_frame_ms, cx);

        #[cfg(feature = "shot")]
        let shot = arg_value(&args, "--shot");
        cx.spawn(async move |cx| {
            #[cfg(feature = "shot")]
            if let Some(path) = shot {
                // under every other window at once (it was shown without activating): nothing of
                // ours covers what the user is doing; PrintWindow still gets its pixels
                let _ = handle.update(cx, |_, window, _| {
                    if let Some(h) = bakin_ui::window::hwnd(window) {
                        capture::to_bottom(h);
                    }
                });
                cx.background_executor().timer(Duration::from_millis(1500)).await;
                let _ = handle.update(cx, |_, window, _| {
                    if let Some(h) = bakin_ui::window::hwnd(window) {
                        capture::save(h, &path);
                    }
                });
            }
            let _ = handle;
            if measure {
                cx.background_executor().timer(Duration::from_secs(3)).await;
                eprintln!(
                    "{{\"first_frame_ms\":{first_frame_ms:.1},\"private_ws_mb\":{:.1}}}",
                    private_ws_mb()
                );
            }
            if let Some(ms) = quit_after {
                cx.background_executor().timer(Duration::from_millis(ms)).await;
                let _ = cx.update(|cx| cx.quit());
            }
        })
        .detach();
    });
}

/// The private working set (what Task Manager shows as memory), in MB.
fn private_ws_mb() -> f64 {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX2};
        use windows::Win32::System::Threading::GetCurrentProcess;
        let mut m = PROCESS_MEMORY_COUNTERS_EX2 { cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX2>() as u32, ..Default::default() };
        let _ = K32GetProcessMemoryInfo(GetCurrentProcess(), &mut m as *mut _ as *mut PROCESS_MEMORY_COUNTERS, m.cb);
        m.PrivateWorkingSetSize as f64 / 1_048_576.0
    }
    #[cfg(not(windows))]
    0.0
}

/// `--shot <png>` (feature `shot`): PrintWindow(PW_RENDERFULLCONTENT) of our own window, cropped
/// to the client area (Z9: it gives the image with DirectComposition).
#[cfg(feature = "shot")]
mod capture {
    use windows::Win32::Foundation::{HWND, POINT, RECT};
    use windows::Win32::Graphics::Gdi::*;
    use windows::Win32::Storage::Xps::{PrintWindow, PRINT_WINDOW_FLAGS};
    use windows::Win32::UI::WindowsAndMessaging::{GetClientRect, GetWindowRect};

    /// To the bottom of the z-order, without activating, moving or resizing it.
    pub fn to_bottom(hwnd: HWND) {
        use windows::Win32::UI::WindowsAndMessaging::{SetWindowPos, HWND_BOTTOM, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE};
        unsafe {
            let _ = SetWindowPos(hwnd, Some(HWND_BOTTOM), 0, 0, 0, 0, SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE);
        }
    }

    pub fn save(hwnd: HWND, path: &str) {
        unsafe {
            let mut wr = RECT::default();
            let _ = GetWindowRect(hwnd, &mut wr);
            let mut cr = RECT::default();
            let _ = GetClientRect(hwnd, &mut cr);
            let mut o = POINT::default();
            let _ = ClientToScreen(hwnd, &mut o);
            let (w, h) = (wr.right - wr.left, wr.bottom - wr.top);
            let screen = GetDC(None);
            let mem = CreateCompatibleDC(Some(screen));
            let bmp = CreateCompatibleBitmap(screen, w, h);
            let old = SelectObject(mem, bmp.into());
            let _ = PrintWindow(hwnd, mem, PRINT_WINDOW_FLAGS(2));
            let mut bi = BITMAPINFO::default();
            bi.bmiHeader = BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            };
            let mut px = vec![0u8; (w * h * 4) as usize];
            GetDIBits(mem, bmp, 0, h as u32, Some(px.as_mut_ptr() as *mut _), &mut bi, DIB_RGB_COLORS);
            SelectObject(mem, old);
            let _ = DeleteObject(bmp.into());
            let _ = DeleteDC(mem);
            ReleaseDC(None, screen);
            for p in px.chunks_exact_mut(4) {
                p.swap(0, 2);
                p[3] = 255;
            }
            let full = image::RgbaImage::from_raw(w as u32, h as u32, px).unwrap();
            let (x0, y0) = ((o.x - wr.left).max(0) as u32, (o.y - wr.top).max(0) as u32);
            let client = image::imageops::crop_imm(&full, x0, y0, cr.right as u32, cr.bottom as u32).to_image();
            let lit = client.pixels().filter(|p| p[0] as u32 + p[1] as u32 + p[2] as u32 > 24).count();
            eprintln!("shot: window at {},{} client {}x{} lit {:.0}%", wr.left, wr.top, client.width(), client.height(), 100.0 * lit as f64 / (client.width() * client.height()).max(1) as f64);
            let _ = client.save(path);
        }
    }
}
