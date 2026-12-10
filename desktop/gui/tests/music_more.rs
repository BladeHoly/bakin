//! Layer 1 for Música's last α4 pieces (PLAN-1.0 §5.5; QA C250–C254): «Eliminadas», ↻, mirror
//! folders, the player bar on two rows, keep-alive. Headless, the sample library and player.

use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use bakin_ui::bakin::player_bar::PlayerAction;
use bakin_ui::images::{self, GeneratedThumbs, ImageCache, SharedCache};
use bakin_ui::main_window::prefs::MemoryPrefs;
use bakin_ui::main_window::{Entry, FakeLibrary, FakeStatus, MainWindow, Playback, SamplePlayback};
use bakin_ui::registry::{self, Node};
use gpui::{point, px, size, AnyWindowHandle, AppContext, Bounds, Entity, Modifiers, TestAppContext, VisualTestContext, Window};

struct T {
    h: AnyWindowHandle,
    v: Entity<MainWindow>,
    player: SamplePlayback,
}

fn open(cx: &mut TestAppContext, songs: usize, w: f32) -> T {
    cx.update(|cx| {
        bakin_ui::init(cx);
        if cx.try_global::<SharedCache>().is_none() {
            let c = ImageCache::new(Arc::new(GeneratedThumbs), images::CAP_BYTES, 0, cx);
            cx.set_global(SharedCache(c));
        }
    });
    let lib = Rc::new(FakeLibrary::with_songs(songs));
    let player = SamplePlayback::new();
    let (h, v) = cx.update(|cx| {
        let bounds = Bounds { origin: point(px(0.), px(0.)), size: size(px(w), px(840.)) };
        let mut view = None;
        let (l, p) = (lib.clone(), player.clone());
        let (handle, _) = gpui_kit::open_window(bakin_ui::window::options(bounds, "Bakin"), cx, |window, cx| {
            let v = cx.new(|cx| {
                let mut m = MainWindow::new(l, Rc::new(FakeStatus::default()), Rc::new(MemoryPrefs::default()), window, cx);
                m.set_playback(Arc::new(p), cx);
                m
            });
            view = Some(v.clone());
            v
        })
        .expect("open window");
        (handle, view.unwrap())
    });
    T { h, v, player }
}

fn nodes(cx: &mut TestAppContext, h: AnyWindowHandle) -> Vec<Node> {
    cx.run_until_parked();
    cx.update_window(h, |_, window, _| window.refresh()).unwrap();
    cx.run_until_parked();
    cx.update_window(h, |_, window, _| registry::snapshot(window)).unwrap()
}

fn node(ns: &[Node], id: &str) -> Node {
    ns.iter().find(|n| n.id.as_ref() == id).unwrap_or_else(|| panic!("no node {id}")).clone()
}

fn has(ns: &[Node], id: &str) -> bool {
    ns.iter().any(|n| n.id.as_ref() == id)
}

fn act<R>(cx: &mut TestAppContext, t: &T, f: impl FnOnce(&mut MainWindow, &mut Window, &mut gpui::Context<MainWindow>) -> R) -> R {
    let v = t.v.clone();
    let r = cx.update_window(t.h, |_, window, cx| v.update(cx, |m, cx| f(m, window, cx))).unwrap();
    cx.run_until_parked();
    r
}

fn click(cx: &mut TestAppContext, h: AnyWindowHandle, id: &str) {
    let at = node(&nodes(cx, h), id).bounds.center();
    let mut vcx = VisualTestContext::from_window(h, cx);
    vcx.simulate_click(at, Modifiers::default());
    vcx.run_until_parked();
}

fn ids(t: &T, cx: &mut TestAppContext) -> Vec<String> {
    cx.update(|cx| t.v.read(cx).mus.tracks.iter().map(|x| x.id.to_string()).collect())
}

fn toasts(t: &T, cx: &mut TestAppContext) -> Vec<String> {
    cx.update(|cx| t.v.read(cx).mus.toasts.items().iter().map(|x| x.text.to_string()).collect())
}

fn dialog(t: &T, cx: &mut TestAppContext) -> Option<&'static str> {
    cx.update(|cx| t.v.read(cx).dialog.as_ref().map(|d| d.id()))
}

/// The mirror's poll runs every 300 ms.
fn settle(cx: &mut TestAppContext) {
    cx.executor().advance_clock(Duration::from_millis(400));
    cx.run_until_parked();
}

/// C250: «Eliminadas» of Música lists what was deleted with «Restaurar», «Quitar de la lista» and
/// «Volver a bajar» (a song from YouTube: disabled, with its reason, without a queue here).
#[gpui::test]
fn deleted_songs_come_back_or_are_forgotten(cx: &mut TestAppContext) {
    let t = open(cx, 60, 1280.);
    let list = ids(&t, cx);
    act(cx, &t, |m, w, cx| m.ask_delete(vec![list[0].clone(), list[1].clone()], w, cx));
    click(cx, t.h, "dlg-delete-ok");
    assert_eq!(ids(&t, cx).len(), 58);
    act(cx, &t, |m, w, cx| m.select(Entry::View("deleted"), w, cx));
    let ns = nodes(cx, t.h);
    assert_eq!(cx.update(|cx| t.v.read(cx).mus.trash.len()), 2);
    assert!(has(&ns, "trash-hint") && has(&ns, "trash-0-restore") && has(&ns, "trash-0-forget"));
    let yt = cx.update(|cx| t.v.read(cx).mus.trash.iter().position(|d| d.yt));
    if let Some(i) = yt {
        assert!(!node(&ns, &format!("trash-{i}-redownload")).enabled, "«Volver a bajar» needs the queue");
    }
    click(cx, t.h, "trash-0-restore");
    assert_eq!(cx.update(|cx| t.v.read(cx).mus.trash.len()), 1);
    assert!(toasts(&t, cx).iter().any(|x| x == "1 restaurado."), "{:?}", toasts(&t, cx));
    click(cx, t.h, "trash-0-forget");
    let ns = nodes(cx, t.h);
    assert_eq!(cx.update(|cx| t.v.read(cx).mus.trash.len()), 0);
    assert_eq!(node(&ns, "lib-empty").label.as_deref(), Some("No hay nada eliminado"));
    act(cx, &t, |m, w, cx| m.select(Entry::View("songs"), w, cx));
    assert_eq!(ids(&t, cx).len(), 59);
}

/// The date of «Eliminadas» reads Python's and Rust's ISO times.
#[test]
fn deleted_times_parse_both_ways() {
    use bakin_ui::main_window::music_more::iso_secs;
    assert_eq!(iso_secs("1970-01-02T00:00:01Z"), Some(86_401.0));
    assert_eq!(iso_secs("2026-11-09T12:00:00.123456+00:00"), iso_secs("2026-11-09T12:00:00Z"));
    assert_eq!(iso_secs(&bakin_ui::main_window::music_data::iso_utc(1_800_000_000.0)), Some(1_800_000_000.0));
    assert_eq!(iso_secs("ayer"), None);
}

/// C251: ↻ «Volver a leer la biblioteca» reads the list again; it's there in every view.
#[gpui::test]
fn the_refresh_button_reads_the_library_again(cx: &mut TestAppContext) {
    let t = open(cx, 40, 1280.);
    let ns = nodes(cx, t.h);
    assert_eq!(node(&ns, "btn-lib-refresh").label.as_deref(), Some("Volver a leer la biblioteca"));
    let reads = cx.update(|cx| t.v.read(cx).mus.reads);
    click(cx, t.h, "btn-lib-refresh");
    assert!(cx.update(|cx| t.v.read(cx).mus.reads) > reads);
    act(cx, &t, |m, w, cx| m.select(Entry::View("stats"), w, cx));
    assert!(has(&nodes(cx, t.h), "btn-lib-refresh"));
}

/// C252: a playlist's mirror folder: «Carpeta espejo…», the ask for a folder with things in it,
/// «Espejo ✓» and its menu, what a sync did, the one-time question before removing.
#[gpui::test]
fn a_playlist_keeps_a_mirror_folder(cx: &mut TestAppContext) {
    let t = open(cx, 300, 1280.);
    act(cx, &t, |m, w, cx| m.select(Entry::Playlist("pl-run".into()), w, cx));
    assert_eq!(node(&nodes(cx, t.h), "pl-mirror").label.as_deref(), Some("Carpeta espejo…"));
    act(cx, &t, |m, _, cx| m.mirror_chosen("pl-run".into(), r"E:\Auto\con cosas".into(), false, cx));
    assert_eq!(dialog(&t, cx), Some("dlg-mirror-adopt"));
    click(cx, t.h, "dlg-mirror-adopt-ok");
    settle(cx);
    let n = cx.update(|cx| t.v.read(cx).library.playlists().into_iter().find(|p| p.id.as_ref() == "pl-run").unwrap().count);
    let ts = toasts(&t, cx);
    assert!(ts.contains(&format!("Carpeta espejo lista: se copian {n} temas.")), "{ts:?}");
    assert!(ts.contains(&format!("Carpeta espejo de «Para correr»: {n} copiados.")), "{ts:?}");
    assert_eq!(node(&nodes(cx, t.h), "pl-mirror").label.as_deref(), Some("Espejo ✓"));
    click(cx, t.h, "pl-mirror");
    let ns = nodes(cx, t.h);
    for id in ["mirror-sync", "mirror-open", "mirror-off"] {
        assert!(has(&ns, id), "{id}");
    }
    click(cx, t.h, "mirror-off");
    assert_eq!(node(&nodes(cx, t.h), "pl-mirror").label.as_deref(), Some("Carpeta espejo…"));
    // a folder two songs left: asked once («Sacarlos»), then removed
    act(cx, &t, |m, _, cx| m.mirror_chosen("pl-run".into(), r"E:\para sacar".into(), false, cx));
    settle(cx);
    act(cx, &t, |m, _, cx| m.mirror_sync("pl-run".into(), false, cx));
    settle(cx);
    assert_eq!(dialog(&t, cx), Some("dlg-mirror-remove"));
    assert!(node(&nodes(cx, t.h), "dlg-mirror-remove-text").text.unwrap_or_default().starts_with("Salieron de «Para correr»"));
    click(cx, t.h, "dlg-mirror-remove-ok");
    settle(cx);
    assert!(toasts(&t, cx).iter().any(|x| x == "Carpeta espejo de «Para correr»: 2 a la Papelera."), "{:?}", toasts(&t, cx));
}

/// C253: at 900 px and under the player bar takes two rows (the song and the side buttons, then
/// the controls); wider, one.
#[gpui::test]
fn the_player_bar_takes_two_rows_when_narrow(cx: &mut TestAppContext) {
    for (w, two) in [(1280., false), (880., true)] {
        let t = open(cx, 20, w);
        act(cx, &t, |m, w, cx| m.play_list(Some(0), false, w, cx));
        let ns = nodes(cx, t.h);
        let (song, play) = (node(&ns, "player-locate").bounds, node(&ns, "player-play").bounds);
        assert_eq!(play.top() > song.bottom(), two, "{w}: song {song:?} play {play:?}");
        assert!(node(&ns, "player-volume").bounds.right() <= px(w), "{w}: the volume inside the window");
    }
}

/// C254: keep-alive (`syncKeepAlive`): music playing (and «Seguir en segundo plano», on by
/// default) keeps Bakin going when the window is closed; paused, it closes.
#[gpui::test]
fn keep_alive_follows_the_music(cx: &mut TestAppContext) {
    use bakin_ui::main_window::music_more::{CloseChoice, PREF_CLOSE};
    let t = open(cx, 20, 1280.);
    // C1011: «Ir a la bandeja» by default: closing never ends Bakin, music or not
    assert_eq!(cx.update(|cx| t.v.read(cx).close_choice()), CloseChoice::Tray);
    assert!(cx.update(|cx| t.v.read(cx).keep_alive()));
    // «Solo si suena música»: α1.0.0·10's keep-alive
    act(cx, &t, |m, _, cx| m.settings_pref(PREF_CLOSE, "music", cx));
    assert!(!cx.update(|cx| t.v.read(cx).keep_alive()));
    act(cx, &t, |m, w, cx| m.play_list(Some(0), false, w, cx));
    assert!(t.player.state().playing);
    assert!(cx.update(|cx| t.v.read(cx).keep_alive()));
    // «Cerrar Bakin»: even while it plays
    act(cx, &t, |m, _, cx| m.settings_pref(PREF_CLOSE, "quit", cx));
    assert!(!cx.update(|cx| t.v.read(cx).keep_alive()));
    act(cx, &t, |m, _, cx| m.settings_pref(PREF_CLOSE, "music", cx));
    act(cx, &t, |m, w, cx| m.player_action(PlayerAction::PlayPause, w, cx));
    assert!(!cx.update(|cx| t.v.read(cx).keep_alive()));
}
