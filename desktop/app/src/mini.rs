//! `bakin --mini` (PLAN-1.0 α2): «Modo mínimo» on its own — the player in this process
//! (`bakin_media`), the mini window (`bakin_ui::mini`), the media keys and the tray icon.
//!
//!   bakin --mini                    the mini, with the queue `player.json` keeps
//!   bakin --mini --music <folder>   the songs of a folder (read only: tags and audio are read,
//!                                   nothing is written there) as the queue, paused
//!   --at X Y                        where it opens (logical px; tests, a second monitor)
//!
//! A test copy is `BAKIN_HOME=<folder>`: everything Bakin writes goes there. `BAKIN_MUTE=1`
//! plays without sound; with it (or the test probe) the media keys aren't taken, so the
//! installed Bakin keeps them. `BAKIN_SAMPLE_COVERS=1` (test copies only) draws generated
//! covers, for screenshots.
//!
//! The tray (M4, PAR §23): `tray-icon` + `muda` on GPUI's thread, its events handed to a GPUI
//! task through a channel (nothing polls). Left click opens Bakin; the menu has today's texts
//! and the same enabled states. Downloads and wallpaper rotation aren't in this binary yet
//! (α5, α7): their items are there, the rotation ones disabled unless a rotation is on.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use bakin_media::lyrics::{self, Lrc};
use bakin_media::{Live, Options, Player, Track};
use crate::covers::{sha1, CoverKeys, CoverThumbs};
use bakin_ui::images;
use bakin_ui::mini::{self, Command, HostEvent, Layout, MiniView, NowPlaying, Port, Prefs, Song};
use futures::channel::mpsc::{unbounded, UnboundedSender};
use futures::StreamExt;
use gpui::{
    point, px, size, App, AppContext as _, Bounds, Entity, Global, TitlebarOptions, WindowBackgroundAppearance,
    WindowBounds, WindowHandle, WindowKind, WindowOptions,
};
use serde_json::json;

// ------------------------------------------------------------------ the player, for the view

/// What `bakin_ui::mini` reads and sends: the live state (no JSON), the song's local lyrics.
struct MediaPort {
    player: Arc<Player>,
    live: Arc<Live>,
    data_dir: PathBuf,
    covers: Arc<CoverKeys>,
    /// The song whose lyrics are loaded, and them.
    lyrics: RefCell<(String, Option<Lrc>)>,
}

/// The title the mini shows: the tags' title, the file's name, or its stem.
fn title_of(t: &Track) -> String {
    if !t.title.trim().is_empty() {
        return t.title.clone();
    }
    if !t.name.trim().is_empty() {
        return t.name.clone();
    }
    Path::new(&t.path).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()
}

impl Port for MediaPort {
    fn now(&self) -> NowPlaying {
        let s = self.live.snapshot();
        let time = s.time as f32;
        let song = s.track.as_deref().map(|t| Song {
            id: t.id.clone().into(),
            title: title_of(t).into(),
            artist: t.artist.clone().into(),
            album: t.album.clone().into(),
            cover: Some(self.covers.key_for(&t.id, &t.path).into()),
        });
        let lyric = s.track.as_deref().and_then(|t| {
            let mut l = self.lyrics.borrow_mut();
            if l.0 != t.id {
                // a small file read once per song (next to it, or in the lyrics folder)
                *l = (t.id.clone(), lyrics::find(&self.data_dir, Path::new(&t.path)).map(|text| lyrics::parse_lrc(&text)));
            }
            l.1.as_ref().and_then(|lrc| lrc.line_at(s.time)).map(|line| line.to_string().into())
        });
        NowPlaying { song, playing: s.playing, time, duration: s.duration.unwrap_or(0.0) as f32, volume: s.volume, lyric }
    }

    fn send(&self, cmd: Command) {
        let c = match cmd {
            Command::Toggle => json!({ "cmd": "toggle" }),
            Command::SkipSecs(s) => json!({ "cmd": "skip_secs", "secs": s }),
            Command::Prev => json!({ "cmd": "prev" }),
            Command::Next => json!({ "cmd": "next" }),
            Command::Seek(t) => json!({ "cmd": "seek", "time": t }),
            Command::Volume(v) => json!({ "cmd": "set", "volume": v }),
        };
        self.player.post(c);
    }
}

// ------------------------------------------------------------------ plays while the engine sleeps

/// One line in `music/<file>`: a play (or a skip) the engine adds up when it next reads the
/// counts (the same line the 0.x Tauri shell wrote).
pub(crate) fn pending_line(data_dir: &Path, file: &str, id: &str) {
    use std::io::Write as _;
    if id.is_empty() {
        return;
    }
    let dir = data_dir.join("music");
    let _ = std::fs::create_dir_all(&dir);
    let at = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0);
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(dir.join(file)) {
        let _ = writeln!(f, "{}", json!({ "id": id, "at": at }));
    }
}

// ------------------------------------------------------------------ a folder as the queue

const AUDIO: [&str; 9] = ["mp3", "flac", "m4a", "aac", "ogg", "oga", "opus", "wav", "mp4"];

/// The songs under `folder` (sorted by path), read only: their tags for title, artist, album
/// and length.
fn songs_in(folder: &Path) -> Vec<Track> {
    let mut paths = Vec::new();
    let mut stack = vec![folder.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
            } else if p.extension().and_then(|x| x.to_str()).is_some_and(|x| AUDIO.contains(&x.to_lowercase().as_str())) {
                paths.push(p);
            }
        }
    }
    paths.sort();
    paths
        .into_iter()
        .take(5000)
        .map(|p| {
            let info = bakin_core::tags::read(&p);
            let path = p.to_string_lossy().into_owned();
            Track {
                id: format!("file-{}", &sha1(&path)[..16]),
                name: p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
                title: info.title,
                artist: bakin_core::tags::dedupe_artists(&info.artist),
                album: info.album,
                duration: info.duration,
                path,
                ..Track::default()
            }
        })
        .collect()
}

// ------------------------------------------------------------------ the app

/// What the running app keeps (a GPUI global).
struct MiniApp {
    player: Arc<Player>,
    live: Arc<Live>,
    data_dir: PathBuf,
    covers: Arc<CoverKeys>,
    /// Where the player's watch wakes the mini (replaced when the mini opens again).
    wake: Arc<Mutex<Option<UnboundedSender<()>>>>,
    mini: Option<(WindowHandle<MiniView>, Entity<MiniView>)>,
    main: Option<gpui::AnyWindowHandle>,
    tray: Option<crate::tray::Tray>,
    at: Option<(f32, f32)>,
    /// ⤢ between the mini's window going and the full one opening (no window: not the end)
    expanding: bool,
}

impl Global for MiniApp {}

fn on_tray(item: &'static str, cx: &mut App) {
    match item {
        "open" => open_main(true, cx),
        "mini" => {
            let _ = open_mini(cx);
        }
        "mini_mouse" => {
            if let Some((handle, _)) = cx.global::<MiniApp>().mini.clone() {
                let _ = handle.update(cx, |v, window, cx| v.set_through(false, window, cx));
            }
        }
        // no queue and no wallpaper rotation in this process: their items are never shown here
        // (the tray shows only what has something to do, C1005)
        "quit" => quit(cx),
        _ => {}
    }
}

fn quit(cx: &mut App) {
    if let Some((_, view)) = cx.global::<MiniApp>().mini.clone() {
        view.read(cx).flush();
    }
    let player = cx.global::<MiniApp>().player.clone();
    let _ = player.call(json!({ "cmd": "save" })); // where the music was
    player.shutdown();
    bakin_core::measure::finish();
    bakin_core::perf::finish();
    cx.global_mut::<MiniApp>().tray = None; // the icon goes now (C350)
    cx.quit();
}

/// The full window (empty in α2), shown; brought to the front only after a click on the tray
/// (`bring_to_front`, never in a test copy).
fn open_main(from_tray: bool, cx: &mut App) {
    if let Some(h) = cx.global::<MiniApp>().main {
        let ok = h
            .update(cx, |_, window, cx| {
                if from_tray {
                    bakin_ui::window::bring_to_front(window, cx, bakin_ui::window::Gesture::Tray);
                } else {
                    bakin_ui::window::show_without_activating(window);
                }
            })
            .is_ok();
        if ok {
            return;
        }
    }
    let at = cx.global::<MiniApp>().at;
    if let Ok((h, _)) = bakin_ui::shell::open("Bakin", 1100.0, 720.0, at, cx, |_, cx| cx.new(|_| bakin_ui::shell::EmptyMain).into()) {
        cx.global_mut::<MiniApp>().main = Some(h);
        // a test run follows Bakin to the full window (a new probe.json), and quits it cleanly
        #[cfg(feature = "probe")]
        let _ = bakin_ui::probe::start(h, 0.0, cx);
        if from_tray {
            let _ = h.update(cx, |_, window, cx| bakin_ui::window::bring_to_front(window, cx, bakin_ui::window::Gesture::Tray));
        }
    }
}

/// Opens the mini (or leaves the one open as it is). Returns its handle and when its first
/// frame was ready.
fn open_mini(cx: &mut App) -> Option<(WindowHandle<MiniView>, Instant)> {
    if let Some((h, _)) = cx.global::<MiniApp>().mini.clone() {
        if h.update(cx, |_, _, _| ()).is_ok() {
            return Some((h, Instant::now()));
        }
    }
    let (data_dir, at) = (cx.global::<MiniApp>().data_dir.clone(), cx.global::<MiniApp>().at);
    let options = window_options(&data_dir, at, cx);
    let (tx, rx) = unbounded::<()>();
    *cx.global::<MiniApp>().wake.lock().unwrap() = Some(tx);
    let port: Rc<dyn Port> = {
        let app = cx.global::<MiniApp>();
        Rc::new(MediaPort { player: app.player.clone(), live: app.live.clone(), data_dir: data_dir.clone(), covers: app.covers.clone(), lyrics: RefCell::new((String::new(), None)) })
    };
    let mut built = None;
    let handle = cx
        .open_window(options, |window, cx| {
            let view = cx.new(|cx| MiniView::new(port, rx, data_dir, window, cx).on_host(on_host));
            built = Some(view.clone());
            view
        })
        .ok()?;
    let view = built?;
    cx.global_mut::<MiniApp>().mini = Some((handle, view));
    Some((handle, Instant::now()))
}

/// The mini's window: where it was (or bottom right), its layout's size, a pop-up that never
/// takes the foreground nor the taskbar, see-through around its rounded shapes. Shared with the
/// mini the main binary opens (system_beta2.rs).
pub(crate) fn window_options(data_dir: &Path, at: Option<(f32, f32)>, cx: &App) -> WindowOptions {
    let prefs = Prefs::load(data_dir);
    let layout: Layout = prefs.shown(false);
    let (w, h) = layout.size(prefs.card);
    let areas = mini::view::work_areas(cx);
    let home = cx.primary_display().map(|d| {
        let b = d.visible_bounds();
        (f32::from(b.origin.x), f32::from(b.origin.y), f32::from(b.size.width), f32::from(b.size.height))
    });
    let (x, y) = at.or_else(|| mini::place(&prefs, layout, &areas, home)).unwrap_or((80.0, 80.0));
    let bounds = Bounds { origin: point(px(x), px(y)), size: size(px(w), px(h)) };
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: Some(TitlebarOptions { title: Some("Bakin".into()), appears_transparent: true, traffic_light_position: None }),
        focus: false,
        show: true,
        kind: WindowKind::PopUp,
        is_movable: true,
        is_resizable: false,
        is_minimizable: false,
        window_background: WindowBackgroundAppearance::Transparent,
        display_id: cx.displays().iter().find(|d| d.bounds().contains(&bounds.center())).map(|d| d.id()),
        ..Default::default()
    }
}

/// What the mini asks of the app.
fn on_host(e: HostEvent, window: &mut gpui::Window, cx: &mut App) {
    match e {
        HostEvent::Expand => {
            // back to the full window: the gaming mode ends, the mini closes, and the full window
            // opens once GPUI let go of the mini's (`remove_then`)
            set_tray_mouse(false, cx);
            cx.global_mut::<MiniApp>().mini = None;
            cx.global_mut::<MiniApp>().expanding = true;
            bakin_ui::window::remove_then(window, cx, |cx| {
                cx.global_mut::<MiniApp>().expanding = false;
                open_main(false, cx);
            });
        }
        HostEvent::CloseToTray => {
            set_tray_mouse(false, cx);
            window.remove_window();
            cx.global_mut::<MiniApp>().mini = None;
        }
        HostEvent::Through(on) => set_tray_mouse(on, cx),
    }
}

fn set_tray_mouse(on: bool, cx: &mut App) {
    if let Some(t) = cx.global_mut::<MiniApp>().tray.as_mut() {
        t.set_mouse(on);
    }
}

fn arg_value(args: &[String], name: &str) -> Option<String> {
    args.iter().position(|a| a == name).and_then(|i| args.get(i + 1).cloned())
}

/// `bakin --mini`.
pub fn run(args: Vec<String>, started: Instant) {
    let data_dir = bakin_core::paths::data_dir();
    let _ = std::fs::create_dir_all(&data_dir);
    // a panic in the audio decoder skips a damaged song; any other still ends Bakin (R39)
    bakin_media::player::install_panic_policy();
    let at = args.iter().position(|a| a == "--at").and_then(|i| Some((args.get(i + 1)?.parse().ok()?, args.get(i + 2)?.parse().ok()?)));
    let quit_after = arg_value(&args, "--quit-after").and_then(|v| v.parse::<u64>().ok());
    let measure = std::env::var("BAKIN_MEASURE").is_ok_and(|v| v == "1");
    let test_copy = bakin_ui::window::is_test_copy();
    let quiet = std::env::var_os("BAKIN_MUTE").is_some() || std::env::var("BAKIN_PROBE").is_ok_and(|v| v == "1");

    let player = {
        let dir = data_dir.clone();
        Arc::new(Player::start_with(
            move |kind, data| match kind {
                // plays counted while the engine sleeps (it isn't in this binary yet)
                "played" => pending_line(&dir, "plays-pending.jsonl", data["id"].as_str().unwrap_or_default()),
                "skipped" => pending_line(&dir, "skips-pending.jsonl", data["id"].as_str().unwrap_or_default()),
                "notice" | "error" => eprintln!("bakin: {}", data["message"].as_str().unwrap_or_default()),
                _ => {}
            },
            Options { time_events: false },
        ))
    };
    let live = player.live();
    let wake: Arc<Mutex<Option<UnboundedSender<()>>>> = Arc::default();
    {
        let wake = wake.clone();
        live.watch(move || {
            if let Some(tx) = wake.lock().ok().and_then(|w| w.clone()) {
                let _ = tx.unbounded_send(());
            }
        });
    }
    // the media keys and Windows' overlay, unless this is a silent test run (the installed Bakin
    // keeps them then)
    #[cfg(windows)]
    let _smtc = (!quiet).then(|| {
        let p = player.clone();
        let dir = data_dir.clone();
        let smtc = bakin_media::smtc::Smtc::create(
            move |cmd| p.post(json!({ "cmd": cmd })),
            move |_, path| bakin_media::covers::cached_in(&dir, path).or_else(|| bakin_core::thumbs::cover(Path::new(path))),
        )?;
        let s = smtc.clone();
        let l = live.clone();
        live.watch(move || {
            let snap = l.snapshot();
            s.update_from(snap.track.as_deref(), snap.playing);
        });
        let snap = live.snapshot();
        smtc.update_from(snap.track.as_deref(), snap.playing);
        Some(smtc)
    });
    // a folder as the queue: read off the UI thread, loaded paused
    if let Some(folder) = arg_value(&args, "--music") {
        let p = player.clone();
        std::thread::spawn(move || {
            let songs = songs_in(Path::new(&folder));
            let source = Path::new(&folder).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            // the same folder as last time: the queue (and where it was) stays
            let now = p.live().snapshot();
            let same = now.count == songs.len() && now.track.as_deref().is_some_and(|t| songs.iter().any(|s| s.path == t.path));
            if !songs.is_empty() && !same {
                p.post(json!({ "cmd": "load", "tracks": songs, "start": 0, "play": false, "source": source }));
            }
        });
    }

    let covers: Arc<CoverKeys> = Arc::default();
    let samples = test_copy && std::env::var("BAKIN_SAMPLE_COVERS").is_ok_and(|v| v == "1");
    let english = mini::english(&data_dir);
    gpui_platform::application().run(move |cx| {
        // Bakin decides when it ends (on_window_closed below): the tray keeps it running, and ⤢
        // has a moment with no window (C510)
        cx.set_quit_mode(gpui::QuitMode::Explicit);
        bakin_ui::init(cx);
        images::install(Arc::new(CoverThumbs { data_dir: data_dir.clone(), keys: covers.clone(), samples }), cx);
        cx.set_global(MiniApp { player: player.clone(), live, data_dir: data_dir.clone(), covers, wake, mini: None, main: None, tray: None, at, expanding: false });
        // the tray keeps Bakin running with no window; without a tray, the last window ends it
        cx.on_window_closed(|cx, id| {
            bakin_ui::registry::forget(id);
            bakin_ui::backdrop::Backdrop::forget(id);
            if cx.windows().is_empty() && cx.global::<MiniApp>().tray.is_none() && !cx.global::<MiniApp>().expanding {
                quit(cx);
            }
        })
        .detach();

        // however Bakin ends (the tray, the probe's /quit): where the music was, on disk
        cx.on_app_quit(|cx| {
            let player = cx.global::<MiniApp>().player.clone();
            let _ = player.call(json!({ "cmd": "save" }));
            async {}
        })
        .detach();

        let Some((handle, drawn)) = open_mini(cx) else {
            eprintln!("bakin: could not open the mini window");
            quit(cx);
            return;
        };
        let first_frame_ms = drawn.duration_since(started).as_secs_f64() * 1000.0;
        bakin_core::measure::first_frame();
        bakin_core::perf::startup("window_open", &[]);
        #[cfg(feature = "probe")]
        let _ = bakin_ui::probe::start(handle.into(), first_frame_ms, cx);

        let (tx, mut rx) = unbounded::<&'static str>();
        match crate::tray::build(english, tx) {
            Ok(t) => cx.global_mut::<MiniApp>().tray = Some(t),
            Err(e) => eprintln!("bakin: no tray icon ({e})"),
        }
        cx.spawn(async move |cx| {
            while let Some(item) = rx.next().await {
                cx.update(|cx| on_tray(item, cx));
            }
        })
        .detach();

        cx.spawn(async move |cx| {
            let _ = handle;
            if measure {
                cx.background_executor().timer(Duration::from_secs(3)).await;
                eprintln!("{{\"first_frame_ms\":{first_frame_ms:.1},\"private_ws_mb\":{:.1}}}", super::private_ws_mb());
            }
            if let Some(ms) = quit_after {
                cx.background_executor().timer(Duration::from_millis(ms)).await;
                let _ = cx.update(|cx| quit(cx));
            }
        })
        .detach();
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_song_without_tags_shows_its_name_or_stem() {
        let t = Track { title: "Tema".into(), name: "x.opus".into(), ..Track::default() };
        assert_eq!(title_of(&t), "Tema");
        let t = Track { name: "x.opus".into(), ..Track::default() };
        assert_eq!(title_of(&t), "x.opus");
        let t = Track { path: r"C:\m\Artista - Tema.flac".into(), ..Track::default() };
        assert_eq!(title_of(&t), "Artista - Tema");
    }

    #[test]
    fn cover_keys_fit_in_a_uri_and_find_their_song() {
        let k = CoverKeys::default();
        let key = k.key_for("a", r"C:\Música\un tema.opus");
        assert!(key.starts_with("song-") && key.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'));
        assert_eq!(k.path_of(&key).as_deref(), Some(r"C:\Música\un tema.opus"));
        assert_eq!(images::parse(&images::uri(&key, 48, 48)), Some((key, 48, 48)));
    }

    #[test]
    fn a_folder_is_read_sorted_with_its_songs_only() {
        let dir = std::env::temp_dir().join(format!("bakin-mini-music-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        for f in ["b.mp3", "a.flac", "sub/c.opus", "cover.jpg", "notes.txt"] {
            std::fs::write(dir.join(f), b"not really audio").unwrap();
        }
        let songs = songs_in(&dir);
        let names: Vec<&str> = songs.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, vec!["a.flac", "b.mp3", "c.opus"]);
        assert!(songs.iter().all(|s| s.id.starts_with("file-") && !s.path.is_empty()));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
