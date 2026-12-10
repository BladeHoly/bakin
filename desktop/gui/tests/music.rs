//! Layer 1 for the Música screen (PLAN-1.0 α4 U5–U10, U12; QA C240–C246 and the web's C6, C8,
//! C35, C38, C59, C69, C73, C81, C82, C94, C109, C110, C112 as state and actions): headless, no
//! GPU, no real input, the sample library (generated names) and the sample player (no sound).
//! C38 and C69 run with iterations (lists switched in random orders; scrolls of random lengths).

use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use bakin_ui::bakin::player_bar::{PlayerAction, ShuffleKind};
use bakin_ui::bakin::queue::QueueEdit;
use bakin_ui::bakin::{SortColumn, SortOrder};
use bakin_ui::images::{self, GeneratedThumbs, ImageCache, SharedCache};
use bakin_ui::main_window::prefs::MemoryPrefs;
use bakin_ui::main_window::{Entry, FakeLibrary, FakeStatus, Library, MainWindow, MusicDialog, MusicKind, MusicQuery, Playback, SamplePlayback, Sleep};
use bakin_ui::registry::{self, Node};
use gpui::{point, px, size, AnyWindowHandle, AppContext, Bounds, Entity, Modifiers, TestAppContext, VisualTestContext, Window};
use serde_json::Value;

struct T {
    h: AnyWindowHandle,
    v: Entity<MainWindow>,
    player: SamplePlayback,
    lib: Rc<FakeLibrary>,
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
    T { h, v, player, lib }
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

/// Runs `f` on the window with its `Window`.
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

fn keys(cx: &mut TestAppContext, h: AnyWindowHandle, k: &str) {
    let mut vcx = VisualTestContext::from_window(h, cx);
    vcx.simulate_keystrokes(k);
    vcx.run_until_parked();
}

fn last_cmd(p: &SamplePlayback, name: &str) -> Option<Value> {
    p.log().into_iter().rev().find(|c| c["cmd"] == name)
}

fn ids(t: &T, cx: &mut TestAppContext) -> Vec<String> {
    cx.update(|cx| t.v.read(cx).mus.tracks.iter().map(|x| x.id.to_string()).collect())
}

/// C6 / C240: a click on a song plays the whole list from it, the row is marked, «siguiente» goes on.
#[gpui::test]
fn a_click_plays_the_list_from_that_song(cx: &mut TestAppContext) {
    let t = open(cx, 300, 1280.);
    let ns = nodes(cx, t.h);
    let list = ids(&t, cx);
    assert_eq!(list.len(), 300);
    let third = format!("row-{}", list[2]);
    assert!(has(&ns, &third) && has(&ns, "list-head"), "the header and the rows");
    click(cx, t.h, &third);
    let load = last_cmd(&t.player, "load").expect("the list goes to the player");
    assert_eq!(load["start"], 2);
    assert_eq!(load["tracks"].as_array().unwrap().len(), 300);
    assert_eq!(load["source"], "Todo");
    let st = t.player.state();
    assert_eq!(st.track.as_ref().unwrap().id.as_ref(), list[2]);
    // the bar shows; ⏭ with a right click is the next song, a click is +10 s
    let ns = nodes(cx, t.h);
    assert!(has(&ns, "player"), "the player bar");
    act(cx, &t, |m, w, cx| m.player_action(PlayerAction::NextSong, w, cx));
    assert_eq!(t.player.state().pos, 3);
    act(cx, &t, |m, w, cx| m.player_action(PlayerAction::Forward, w, cx));
    assert_eq!(last_cmd(&t.player, "skip_secs").unwrap()["secs"], 10.0);
    act(cx, &t, |m, w, cx| m.player_action(PlayerAction::Back, w, cx));
    assert_eq!(last_cmd(&t.player, "skip_secs").unwrap()["secs"], -10.0);
}

/// C595 (B6): the window's player keys never take a key the focused control uses itself: a
/// slider keeps ←/→, a button its Space; on a song row Space still plays and pauses.
#[gpui::test]
fn the_focused_control_keeps_its_own_keys(cx: &mut TestAppContext) {
    use bakin_ui::main_window::music::focused_keeps;
    use bakin_ui::registry::Role;
    let none = Modifiers::default();
    assert!(focused_keeps(Role::Input, "pe-name", "f", none) && focused_keeps(Role::Slider, "vol", "right", none));
    assert!(focused_keeps(Role::Button, "btn-shuffle", "space", none) && !focused_keeps(Role::Button, "row-a", "space", none));
    assert!(!focused_keeps(Role::Slider, "vol", "f", none) && !focused_keeps(Role::Region, "x", "space", none));

    let t = open(cx, 50, 1280.);
    let list = ids(&t, cx);
    click(cx, t.h, &format!("row-{}", list[1]));
    let count = |p: &SamplePlayback, name: &str| p.log().iter().filter(|c| c["cmd"] == name).count();
    // on the row the click focused: Space is play/pause
    keys(cx, t.h, "space");
    assert_eq!(count(&t.player, "toggle"), 1, "Space on a song row still plays and pauses");
    // a slider of the player bar, focused: → moves it, never seeks the song
    let ns = nodes(cx, t.h);
    let slider = ns.iter().find(|n| n.role == Role::Slider && n.focus.is_some()).expect("a slider in the player bar").clone();
    cx.update_window(t.h, |_, window, cx| window.focus(slider.focus.as_ref().unwrap(), cx)).unwrap();
    cx.run_until_parked();
    let skips = count(&t.player, "skip_secs");
    keys(cx, t.h, "right");
    assert_eq!(count(&t.player, "skip_secs"), skips, "→ on {} moved the song", slider.id);
    // a button, focused: Space is its click, not play/pause
    let button = ns.iter().find(|n| n.role == Role::Button && n.focus.is_some() && !n.id.starts_with("row-") && n.id.starts_with("btn-")).expect("a button").clone();
    cx.update_window(t.h, |_, window, cx| window.focus(button.focus.as_ref().unwrap(), cx)).unwrap();
    cx.run_until_parked();
    let toggles = count(&t.player, "toggle");
    keys(cx, t.h, "space");
    assert_eq!(count(&t.player, "toggle"), toggles, "Space on {} played or paused", button.id);
}

/// C8: Artistas → an artist → «▶ Reproducir», and «← Artistas» back.
#[gpui::test]
fn an_artist_card_opens_its_songs_and_plays_them(cx: &mut TestAppContext) {
    let t = open(cx, 400, 1280.);
    act(cx, &t, |m, w, cx| m.select(Entry::View("artists"), w, cx));
    let ns = nodes(cx, t.h);
    assert_eq!(cx.update(|cx| t.v.read(cx).music_kind()), MusicKind::Groups);
    assert!(has(&ns, "group-0"), "the cards");
    // the number is the sidebar's (each number once); folded, the title says it
    // (the named ones: «Sin artista» isn't an artist, C919)
    let n = cx.update(|cx| t.v.read(cx).mus.groups.iter().filter(|g| !g.name.is_empty()).count());
    keys(cx, t.h, "ctrl-b");
    assert_eq!(node(&nodes(cx, t.h), "lib-count").text.as_deref(), Some(format!("{n} artistas").as_str()));
    keys(cx, t.h, "ctrl-b");
    click(cx, t.h, "group-0");
    let ns = nodes(cx, t.h);
    let name = cx.update(|cx| t.v.read(cx).mus.groups[0].name.clone());
    assert_eq!(node(&ns, "lib-title").text.as_deref(), Some(name.as_ref()));
    assert!(has(&ns, "lib-back"), "«← Artistas»");
    let songs = ids(&t, cx);
    assert!(!songs.is_empty());
    click(cx, t.h, "mus-play");
    let load = last_cmd(&t.player, "load").unwrap();
    assert_eq!(load["tracks"].as_array().unwrap().len(), songs.len());
    assert_eq!(load["start"], 0);
    // the sidebar keeps «Artistas» lit
    assert!(cx.update(|cx| t.v.read(cx).music.entry.parent_view()) == Some("artists"));
    click(cx, t.h, "lib-back");
    assert_eq!(cx.update(|cx| t.v.read(cx).music.entry.clone()), Entry::View("artists"));
}

/// C35: ⤨'s right click: the four kinds; a pick turns shuffle on with the kind's mark and a toast.
#[gpui::test]
fn the_shuffle_kinds_turn_it_on(cx: &mut TestAppContext) {
    let t = open(cx, 50, 1280.);
    act(cx, &t, |m, w, cx| m.play_list(Some(0), false, w, cx));
    act(cx, &t, |m, w, cx| m.player_action(PlayerAction::ShuffleMenu(point(px(600.), px(780.))), w, cx));
    let ns = nodes(cx, t.h);
    for k in ["random", "smart", "album", "artist"] {
        assert!(has(&ns, &format!("shuffle-{k}")), "{k}");
    }
    click(cx, t.h, "shuffle-album");
    let st = t.player.state();
    assert!(st.shuffle && st.shuffle_kind == Some(ShuffleKind::Album));
    let toasts: Vec<String> = cx.update(|cx| t.v.read(cx).mus.toasts.items().iter().map(|x| x.text.to_string()).collect());
    assert!(toasts.contains(&"Aleatorio: por álbum.".to_string()), "{toasts:?}");
    // «Aleatorio ⌄» plays the list with a kind
    act(cx, &t, |m, w, cx| m.set_shuffle_kind(ShuffleKind::Smart, true, w, cx));
    assert_eq!(t.player.state().shuffle_kind, Some(ShuffleKind::Smart));
    assert_eq!(last_cmd(&t.player, "load").unwrap()["tracks"].as_array().unwrap().len(), 50);
}

static SEED: AtomicU64 = AtomicU64::new(0x9e37_79b9_7f4a_7c15);

fn rnd(n: usize) -> usize {
    let mut x = SEED.load(Ordering::Relaxed);
    x ^= x << 13;
    x ^= x >> 7;
    x ^= x << 17;
    SEED.store(x, Ordering::Relaxed);
    (x % n as u64) as usize
}

/// C38 (iterations): lists switched quickly, in any order, always show the last one asked for.
#[gpui::test(iterations = 12)]
fn switching_lists_always_shows_the_new_one(cx: &mut TestAppContext) {
    let t = open(cx, 600, 1280.);
    let places = [
        Entry::View("songs"),
        Entry::View("favorites"),
        Entry::View("top"),
        Entry::View("never"),
        Entry::View("added"),
        Entry::Playlist("pl-run".into()),
        Entry::Playlist("pl-sunday".into()),
        Entry::Mix("daily".into()),
        Entry::View("artists"),
        Entry::View("stats"),
    ];
    let mut last = Entry::View("songs");
    for _ in 0..8 {
        // several picks in one go (no frame between them), then one frame
        for _ in 0..1 + rnd(3) {
            last = places[rnd(places.len())].clone();
            let e = last.clone();
            let v = t.v.clone();
            cx.update_window(t.h, |_, window, cx| v.update(cx, |m, cx| m.select(e, window, cx))).unwrap();
        }
        nodes(cx, t.h);
        let (entry, kind, shown) = cx.update(|cx| {
            let m = t.v.read(cx);
            (m.music.entry.clone(), m.music_kind(), m.mus.tracks.iter().map(|x| x.id.to_string()).collect::<Vec<_>>())
        });
        assert_eq!(entry, last);
        if kind == MusicKind::Songs {
            let q = cx.update(|cx| t.v.read(cx).music_query());
            let want: Vec<String> = t.lib.music_list(&q).iter().map(|x| x.id.to_string()).collect();
            assert_eq!(shown, want, "{last:?}");
        }
    }
}

/// C59: the row's ♥ marks a favourite and doesn't play the song.
#[gpui::test]
fn the_rows_heart_doesnt_play(cx: &mut TestAppContext) {
    let t = open(cx, 40, 1280.);
    let list = ids(&t, cx);
    let id = list.iter().find(|i| !t.lib.music_list(&MusicQuery::of("favorites")).iter().any(|f| f.id.as_ref() == i.as_str())).unwrap().clone();
    nodes(cx, t.h);
    click(cx, t.h, &format!("row-{id}-fav"));
    assert!(last_cmd(&t.player, "load").is_none(), "it didn't play");
    assert!(t.lib.music_list(&MusicQuery::of("favorites")).iter().any(|f| f.id.as_ref() == id), "a favourite now");
}

/// C69 (iterations): thousands of rows, scrolled any distance: only the rows near the view
/// exist, and the end is reachable.
#[gpui::test(iterations = 8)]
fn a_long_list_scrolls_to_its_end_with_few_rows_drawn(cx: &mut TestAppContext) {
    let t = open(cx, 5200, 1280.);
    let list = ids(&t, cx);
    assert_eq!(list.len(), 5200);
    let mut vcx = VisualTestContext::from_window(t.h, cx);
    let at = point(px(700.), px(400.));
    for _ in 0..1 + rnd(4) {
        let d = 2000.0 + rnd(60_000) as f32;
        vcx.simulate_event(gpui::ScrollEvent { position: at, delta: gpui::ScrollDelta::Pixels(point(px(0.), px(-d))), ..Default::default() });
    }
    vcx.run_until_parked();
    let ns = nodes(cx, t.h);
    let rows = ns.iter().filter(|n| n.id.starts_with("row-") && !n.id.contains("-fav") && !n.id.contains("-tick") && !n.id.contains("-format")).count();
    assert!(rows > 5 && rows < 80, "virtual: {rows} rows exist");
    // to the very end
    let mut vcx = VisualTestContext::from_window(t.h, cx);
    vcx.simulate_event(gpui::ScrollEvent { position: at, delta: gpui::ScrollDelta::Pixels(point(px(0.), px(-400_000.))), ..Default::default() });
    vcx.run_until_parked();
    let ns = nodes(cx, t.h);
    let top = cx.update(|cx| t.v.read(cx).mus.list.logical_scroll_top().item_ix);
    let max = cx.update(|cx| t.v.read(cx).mus.list.max_offset_for_scrollbar());
    let vp = cx.update(|cx| t.v.read(cx).mus.list.viewport_bounds());
    assert!(top > 5000, "at the end: {top} max {max:?} vp {vp:?}");
    let last = node(&ns, &format!("row-{}", list[5199]));
    assert!(last.visible, "the last song shows at the end");
}

/// C894: the list runs to the card's bottom edge (no strip of empty card under a cut row), and at
/// the end the last song rests whole above the edge, the card's padding under it; at each width.
#[gpui::test]
fn the_list_runs_to_the_cards_edge_and_its_last_song_rests_whole(cx: &mut TestAppContext) {
    let t = open(cx, 300, 1280.);
    let list = ids(&t, cx);
    for w in [720., 980., 1280., 1920.] {
        VisualTestContext::from_window(t.h, cx).simulate_resize(size(px(w), px(820.)));
        cx.run_until_parked();
        let ns = nodes(cx, t.h);
        let (card, grid) = (node(&ns, "lib-card").bounds, node(&ns, "lib-grid").bounds);
        let gap = f32::from(card.bottom() - grid.bottom());
        assert!((0.0..=4.0).contains(&gap), "{w}: the list ends {gap} px above the card's edge");
        let mut vcx = VisualTestContext::from_window(t.h, cx);
        let at = point(grid.center().x, grid.center().y);
        vcx.simulate_event(gpui::ScrollEvent { position: at, delta: gpui::ScrollDelta::Pixels(point(px(0.), px(-100_000.))), ..Default::default() });
        vcx.run_until_parked();
        let ns = nodes(cx, t.h);
        // one fling: the last row is whole and clear of the edge already (the list learns its
        // last item's padding as it draws it; the next turn of the wheel settles the full margin)
        let first = f32::from(card.bottom() - node(&ns, &format!("row-{}", list[299])).bounds.bottom());
        assert!(first >= 6.0, "{w}: after one fling the last song is {first} px from the edge");
        let mut vcx = VisualTestContext::from_window(t.h, cx);
        vcx.simulate_event(gpui::ScrollEvent { position: at, delta: gpui::ScrollDelta::Pixels(point(px(0.), px(-100_000.))), ..Default::default() });
        vcx.run_until_parked();
        let ns = nodes(cx, t.h);
        let last = node(&ns, &format!("row-{}", list[299]));
        let under = f32::from(card.bottom() - last.bounds.bottom());
        assert!(last.visible && under >= 12.0, "{w}: the last song is {under} px from the edge");
        let mut vcx = VisualTestContext::from_window(t.h, cx);
        vcx.simulate_event(gpui::ScrollEvent { position: at, delta: gpui::ScrollDelta::Pixels(point(px(0.), px(100_000.))), ..Default::default() });
        vcx.run_until_parked();
    }
}

/// C73, C109: the heads sort both ways (▲/▼), «Todo» starts newest first; ordered views don't sort.
#[gpui::test]
fn the_heads_sort_both_ways(cx: &mut TestAppContext) {
    let t = open(cx, 200, 1280.);
    let ns = nodes(cx, t.h);
    assert!(node(&ns, "list-head-added").label.is_some());
    click(cx, t.h, "list-head-title");
    assert_eq!(cx.update(|cx| t.v.read(cx).mus.sort), Some((SortColumn::Title, SortOrder::Up)));
    let up = ids(&t, cx);
    click(cx, t.h, "list-head-title");
    assert_eq!(cx.update(|cx| t.v.read(cx).mus.sort), Some((SortColumn::Title, SortOrder::Down)));
    let down = ids(&t, cx);
    assert_ne!(up, down);
    let q = cx.update(|cx| t.v.read(cx).music_query());
    assert_eq!(q.sort.as_ref(), "title_desc");
    // «Vista compacta» (⋯), remembered
    act(cx, &t, |m, w, cx| m.toggle_compact(w, cx));
    assert!(cx.update(|cx| t.v.read(cx).mus.compact));
}

/// C81: a change (♥, delete, restore) reads the list again in place: the scroll stays.
#[gpui::test]
fn a_change_keeps_the_scroll(cx: &mut TestAppContext) {
    let t = open(cx, 2000, 1280.);
    nodes(cx, t.h);
    act(cx, &t, |m, _, _| m.mus.list.scroll_to(gpui::ListOffset { item_ix: 800, offset_in_item: px(0.) }));
    nodes(cx, t.h);
    let before = cx.update(|cx| t.v.read(cx).mus.list.logical_scroll_top().item_ix);
    let id = ids(&t, cx)[805].clone();
    act(cx, &t, |m, w, cx| m.set_favorite(vec![id.clone()], true, w, cx));
    nodes(cx, t.h);
    let after = cx.update(|cx| t.v.read(cx).mus.list.logical_scroll_top().item_ix);
    assert_eq!(before, after, "the list didn't jump");
    assert!(cx.update(|cx| t.v.read(cx).mus.reads) >= 2);
}

/// C82, C112: a search with no result offers the download; empty views say why, nothing loose.
#[gpui::test]
fn empty_lists_tell_the_truth(cx: &mut TestAppContext) {
    let t = open(cx, 30, 1280.);
    act(cx, &t, |m, _, cx| {
        m.music.q = "zzzz no existe".into();
        cx.notify()
    });
    let ns = nodes(cx, t.h);
    assert_eq!(node(&ns, "lib-empty-web").label.as_deref(), Some("Buscar «zzzz no existe» para bajar"));
    assert!(!has(&ns, "mus-play") && !has(&ns, "mus-shuffle") && !has(&ns, "list-head"), "no loose «Aleatorio ⌄» or heads");
    click(cx, t.h, "lib-empty-web");
    assert!(cx.update(|cx| t.v.read(cx).pending.is_some()), "the hub opens on the catalogue");
    // a library without music
    let e = open(cx, 0, 1280.);
    let ns = nodes(cx, e.h);
    assert!(has(&ns, "lib-empty") && has(&ns, "lib-empty-dl") && has(&ns, "lib-empty-folder"));
    // Cola, empty
    act(cx, &e, |m, w, cx| m.select(Entry::View("queue"), w, cx));
    let ns = nodes(cx, e.h);
    assert_eq!(node(&ns, "lib-empty").label.as_deref(), Some("La cola está vacía"));
}

/// C633 (B13): the search box's ✕ shows while it has text and the focus, and empties it.
#[gpui::test]
fn the_search_box_clears_with_its_x(cx: &mut TestAppContext) {
    let t = open(cx, 30, 1280.);
    act(cx, &t, |m, w, cx| {
        m.search.update(cx, |s, cx| {
            s.set_value("zz", w, cx);
            s.focus(w, cx);
        });
        m.search_changed(w, cx);
    });
    let ns = nodes(cx, t.h);
    assert!(has(&ns, "lib-q-clear"), "the ✕ is there with text and focus");
    click(cx, t.h, "lib-q-clear");
    assert_eq!(cx.update(|cx| t.v.read(cx).search.read(cx).value().to_string()), "");
    let ns = nodes(cx, t.h);
    assert!(!has(&ns, "lib-q-clear"), "an empty box has no ✕");
}

/// C94: «Repetir un tramo» (A, then B, then off) by the progress bar's right click; the lyrics
/// panel makes room and a line seeks.
#[gpui::test]
fn ab_repeat_and_the_lyrics_panel(cx: &mut TestAppContext) {
    let t = open(cx, 60, 1280.);
    act(cx, &t, |m, w, cx| m.play_list(Some(0), false, w, cx));
    let at = point(px(640.), px(780.));
    act(cx, &t, |m, w, cx| m.player_action(PlayerAction::AbMenu(10.0, at), w, cx));
    let ns = nodes(cx, t.h);
    assert!(has(&ns, "ab-a") && !has(&ns, "ab-b"));
    click(cx, t.h, "ab-a");
    act(cx, &t, |m, w, cx| m.player_action(PlayerAction::AbMenu(10.5, at), w, cx));
    let ns = nodes(cx, t.h);
    assert!(!node(&ns, "ab-b").enabled, "B within a second of A can't be chosen");
    act(cx, &t, |m, _, cx| m.ab_pick("b", 40.0, cx));
    assert_eq!(t.player.state().ab, Some((10.0, 40.0)));
    act(cx, &t, |m, _, cx| m.ab_pick("off", 0.0, cx));
    assert_eq!(t.player.state().ab, None);
    // lyrics: song s00000 has synced lines (the sample player)
    let wide = cx.update_window(t.h, |_, w, cx| t.v.read(cx).content_width(w)).unwrap();
    act(cx, &t, |m, w, cx| m.player_action(PlayerAction::Lyrics, w, cx));
    let ns = nodes(cx, t.h);
    assert!(has(&ns, "lyrics"));
    let narrow = cx.update_window(t.h, |_, w, cx| t.v.read(cx).content_width(w)).unwrap();
    assert!(narrow < wide - 300.0, "the list makes room ({wide} → {narrow})");
    click(cx, t.h, "lyrics-line2");
    assert_eq!(last_cmd(&t.player, "seek").unwrap()["time"], 17.0);
}

/// C110 / C241: the tick selects without playing, the head's tick selects all, Ctrl A, Esc, and
/// Supr asks «¿Eliminar?»; «Enviar a la Papelera» then «Deshacer» (8 s) brings them back.
#[gpui::test]
fn selecting_and_deleting_with_undo(cx: &mut TestAppContext) {
    let t = open(cx, 50, 1280.);
    let list = ids(&t, cx);
    nodes(cx, t.h);
    click(cx, t.h, &format!("row-{}-tick", list[1]));
    assert!(last_cmd(&t.player, "load").is_none());
    let ns = nodes(cx, t.h);
    // like the web (B13, C630): the card's actions stay, only ☑ goes; «Eliminar» and «Listo» in sight
    assert!(has(&ns, "selbar") && has(&ns, "mus-play") && !has(&ns, "btn-select"), "the bar under the actions");
    for id in ["sel-play", "sel-queue", "sel-addpl", "sel-fav", "sel-tag", "sel-more", "sel-delete", "sel-done"] {
        assert!(has(&ns, id), "{id}");
    }
    keys(cx, t.h, "ctrl-a");
    assert_eq!(cx.update(|cx| t.v.read(cx).mus.selected.len()), 50);
    keys(cx, t.h, "escape");
    assert!(!cx.update(|cx| t.v.read(cx).mus.selecting));
    // two ticked, Supr
    click(cx, t.h, &format!("row-{}-tick", list[3]));
    click(cx, t.h, &format!("row-{}-tick", list[4]));
    keys(cx, t.h, "delete");
    let ns = nodes(cx, t.h);
    assert_eq!(node(&ns, "dlg-delete-text").text.as_deref(), Some("2 archivos se enviarán a la Papelera de Windows."));
    click(cx, t.h, "dlg-delete-ok");
    assert_eq!(ids(&t, cx).len(), 48);
    let toast = cx.update(|cx| t.v.read(cx).mus.toasts.items().last().cloned()).unwrap();
    assert_eq!(toast.text.as_ref(), "2 enviados a la Papelera de Windows.");
    assert_eq!(toast.action.as_deref(), Some("Deshacer"));
    assert_eq!(toast.duration, Duration::from_secs(8));
    click(cx, t.h, &format!("music-toast-{}-action", toast.id));
    assert_eq!(ids(&t, cx).len(), 50, "«Deshacer» restored them");
}

/// The row's menu has the selection bar's names (PAR §0 «Un nombre por cosa»), at the pointer.
#[gpui::test]
fn the_rows_menu_uses_the_bars_names(cx: &mut TestAppContext) {
    let t = open(cx, 20, 1280.);
    let id = ids(&t, cx)[0].clone();
    act(cx, &t, |m, _, cx| {
        m.mus.menu = Some(bakin_ui::main_window::MusicMenu::Row { at: point(px(500.), px(300.)), id: id.clone().into() });
        cx.notify()
    });
    let ns = nodes(cx, t.h);
    let label = |i: &str| node(&ns, i).label.map(|l| l.to_string()).unwrap_or_default();
    assert_eq!(label("row-play"), "▶ Reproducir");
    assert_eq!(label("row-queue"), "Agregar a la cola");
    assert_eq!(label("row-addpl"), "Agregar a playlist…");
    assert!(["♥ Favorita", "Quitar ♥"].contains(&label("row-fav").as_str()));
    assert_eq!(label("row-delete"), "Eliminar");
    click(cx, t.h, "row-radio");
    let title = node(&nodes(cx, t.h), "lib-title").text.unwrap();
    assert!(title.starts_with("Radio de «"), "{title}");
}

/// Cola (C242): from the song playing; Alt+↓ and a drop move a song, ✕/Supr take it out,
/// «Vaciar lo que sigue» leaves the one playing.
#[gpui::test]
fn the_queue_reorders_by_keyboard_and_drop(cx: &mut TestAppContext) {
    let t = open(cx, 30, 1280.);
    act(cx, &t, |m, w, cx| m.play_list(Some(0), false, w, cx));
    act(cx, &t, |m, w, cx| m.select(Entry::View("queue"), w, cx));
    let ns = nodes(cx, t.h);
    assert!(has(&ns, "queue-row-0") && has(&ns, "queue-row-1-remove"));
    let before: Vec<String> = t.player.queue().0.iter().map(|x| x["id"].as_str().unwrap().to_string()).collect();
    act(cx, &t, |m, _, cx| m.queue_edit(QueueEdit::Move { from: 2, to: 1 }, cx));
    let after: Vec<String> = t.player.queue().0.iter().map(|x| x["id"].as_str().unwrap().to_string()).collect();
    assert_eq!((after[1].as_str(), after[2].as_str()), (before[2].as_str(), before[1].as_str()));
    // nothing moves above the song playing
    act(cx, &t, |m, _, cx| m.queue_edit(QueueEdit::Move { from: 3, to: 0 }, cx));
    assert_eq!(t.player.queue().0[0]["id"], before[0].as_str());
    click(cx, t.h, "queue-row-1-remove");
    assert_eq!(t.player.queue().0.len(), 29);
    click(cx, t.h, "queue-clear");
    assert_eq!(t.player.queue().0.len(), 1);
    assert_eq!(node(&nodes(cx, t.h), "lib-title").text.as_deref(), Some("Cola · desde Todo"));
}

/// U10 (C243): a smart playlist's live count 350 ms after a change; saved, it opens.
#[gpui::test]
fn a_smart_playlist_counts_live_and_opens_when_saved(cx: &mut TestAppContext) {
    let t = open(cx, 160, 1280.);
    act(cx, &t, |m, w, cx| m.open_playlist_form(None, w, cx));
    click(cx, t.h, "pd-kind-smart");
    // a «Favorita: sí» rule
    act(cx, &t, |m, _, cx| {
        if let Some(MusicDialog::Playlist(f)) = &mut m.dialog {
            f.rules[0].field = "fav".into();
            f.rules[0].op = "is".into();
            f.rules[0].yes = true;
            let name = f.name.clone();
            m.schedule_preview(cx);
            let _ = name;
        }
    });
    cx.executor().advance_clock(Duration::from_millis(400));
    cx.run_until_parked();
    let favs = t.lib.music_list(&MusicQuery::of("favorites")).len();
    let ns = nodes(cx, t.h);
    let want = if favs == 1 { "1 tema cumple las reglas ahora.".to_string() } else { format!("{favs} temas cumplen las reglas ahora.") };
    assert_eq!(node(&ns, "pd-preview").text.as_deref(), Some(want.as_str()));
    // without a name: the web's toast, still open
    click(cx, t.h, "pd-save");
    assert!(cx.update(|cx| t.v.read(cx).dialog.is_some()));
    act(cx, &t, |m, w, cx| {
        if let Some(MusicDialog::Playlist(f)) = &m.dialog {
            f.name.update(cx, |s, cx| s.set_value("Mis favoritas", w, cx));
        }
    });
    click(cx, t.h, "pd-save");
    assert!(cx.update(|cx| t.v.read(cx).dialog.is_none()));
    assert!(matches!(cx.update(|cx| t.v.read(cx).music.entry.clone()), Entry::Playlist(_)));
    assert_eq!(ids(&t, cx).len(), favs);
}

/// «Temporizador» (C244): the chips set the player's sleep, the bar says it.
#[gpui::test]
fn the_timer_stops_the_music(cx: &mut TestAppContext) {
    let t = open(cx, 10, 1280.);
    act(cx, &t, |m, w, cx| m.play_list(Some(0), false, w, cx));
    act(cx, &t, |m, w, cx| m.player_action(PlayerAction::Timer, w, cx));
    click(cx, t.h, "timer-end");
    assert_eq!(t.player.state().sleep, Sleep::End);
    assert_eq!(cx.update(|cx| t.v.read(cx).sleep_line()).as_deref(), Some("Para al terminar el tema"));
    click(cx, t.h, "timer-off");
    assert_eq!(t.player.state().sleep, Sleep::Off);
}
