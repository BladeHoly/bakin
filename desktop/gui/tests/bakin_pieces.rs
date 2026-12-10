//! Layer 1 (PLAN-1.0 §8) for Bakin's own pieces (`bakin_ui::bakin`, QA C160): each one in a
//! headless window, no GPU, no real input. Test ids, tab stops, ≥ 24 px, clicks, keys, states.

use std::sync::Arc;

use bakin_ui::bakin::gallery::{BakinGallery, MenuKind, PIECES};
use bakin_ui::bakin::list_header::{SortColumn, SortOrder};
use bakin_ui::bakin::player_bar::{Repeat, ShuffleKind};
use bakin_ui::images::{self, GeneratedThumbs, ImageCache, SharedCache};
use bakin_ui::registry::{self, Node};
use bakin_ui::shell::Frame;
use gpui::{
    point, px, size, AnyWindowHandle, AppContext, Bounds, Entity, Modifiers, MouseButton, Point, TestAppContext,
    VisualTestContext,
};

fn setup(cx: &mut TestAppContext) {
    cx.update(|cx| {
        bakin_ui::init(cx);
        if cx.try_global::<SharedCache>().is_none() {
            let c = ImageCache::new(Arc::new(GeneratedThumbs), images::CAP_BYTES, 0, cx);
            cx.set_global(SharedCache(c));
        }
    });
}

/// One piece alone, live (its own root: it starts the registry's frame itself).
fn piece(cx: &mut TestAppContext, name: &str, preview: bool) -> (AnyWindowHandle, Entity<BakinGallery>) {
    setup(cx);
    let name = name.to_string();
    cx.update(|cx| {
        let (w, h) = bakin_ui::bakin::gallery::piece_size(&name);
        let bounds = Bounds { origin: point(px(0.), px(0.)), size: size(px(w), px(h + 200.)) };
        let mut view = None;
        let handle = cx
            .open_window(bakin_ui::window::options(bounds, "test"), |_, cx| {
                let v = cx.new(|_| if preview { BakinGallery::new(Some(name.clone().into())) } else { BakinGallery::live(&name) });
                view = Some(v.clone());
                v
            })
            .expect("open window");
        (handle.into(), view.unwrap())
    })
}

fn nodes(cx: &mut TestAppContext, h: AnyWindowHandle) -> Vec<Node> {
    cx.run_until_parked();
    cx.update_window(h, |_, window, _| {
        window.refresh();
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(h, |_, window, _| registry::snapshot(window)).unwrap()
}

fn find(nodes: &[Node], id: &str) -> Node {
    nodes.iter().find(|n| n.id.as_ref() == id).unwrap_or_else(|| panic!("no node {id} in {:?}", nodes.iter().map(|n| n.id.to_string()).collect::<Vec<_>>())).clone()
}

fn click(cx: &mut TestAppContext, h: AnyWindowHandle, id: &str, mods: Modifiers) {
    let ns = nodes(cx, h);
    let at = find(&ns, id).bounds.center();
    let mut vcx = VisualTestContext::from_window(h, cx);
    vcx.simulate_click(at, mods);
    vcx.run_until_parked();
}

fn right_click(cx: &mut TestAppContext, h: AnyWindowHandle, id: &str) -> Point<gpui::Pixels> {
    let ns = nodes(cx, h);
    let at = find(&ns, id).bounds.center();
    let mut vcx = VisualTestContext::from_window(h, cx);
    vcx.simulate_mouse_down(at, MouseButton::Right, Modifiers::default());
    vcx.simulate_mouse_up(at, MouseButton::Right, Modifiers::default());
    vcx.run_until_parked();
    at
}

/// Focuses a node by Tab-ing to it (no real input reaches the system).
fn tab_to(cx: &mut TestAppContext, h: AnyWindowHandle, id: &str) {
    for _ in 0..200 {
        if nodes(cx, h).iter().any(|n| n.id.as_ref() == id && n.focused) {
            return;
        }
        cx.update_window(h, |_, window, cx| window.focus_next(cx)).unwrap();
    }
    panic!("Tab never reached {id}");
}

fn keys(cx: &mut TestAppContext, h: AnyWindowHandle, k: &str) {
    let mut vcx = VisualTestContext::from_window(h, cx);
    if matches!(k, "enter" | "space") {
        // a key «click» is down + up (simulate_keystrokes only sends the down)
        let ks = gpui::Keystroke::parse(if k == "enter" { "enter" } else { "space" }).unwrap();
        vcx.simulate_event(gpui::KeyDownEvent { keystroke: ks.clone(), is_held: false, prefer_character_input: false });
        vcx.simulate_event(gpui::KeyUpEvent { keystroke: ks });
    } else {
        vcx.simulate_keystrokes(k);
    }
    vcx.run_until_parked();
}

fn read<T>(cx: &mut TestAppContext, g: &Entity<BakinGallery>, f: impl FnOnce(&BakinGallery) -> T) -> T {
    cx.update(|cx| f(g.read(cx)))
}

#[gpui::test]
fn every_piece_has_test_ids_tab_stops_and_24_px_targets(cx: &mut TestAppContext) {
    for name in PIECES {
        for preview in [false, true] {
            let (h, _) = piece(cx, name, preview);
            let ns = nodes(cx, h);
            let interactive: Vec<&Node> = ns.iter().filter(|n| n.role.interactive()).collect();
            assert!(!interactive.is_empty(), "{name}: nothing to act on");
            let mut ids = std::collections::HashSet::new();
            for n in &interactive {
                assert!(ids.insert(n.id.clone()), "{name}: duplicate test id {}", n.id);
                assert!(n.tab_index.is_some(), "{name}: {} has no tab index", n.id);
                let b = n.bounds.size;
                assert!(b.width >= px(23.9) && b.height >= px(23.9), "{name}: {} is {:?}, under 24 px", n.id, b);
            }
            // the mouse shortcuts inside rows and tiles (tick, ♥) are 24 px too
            for n in ns.iter().filter(|n| n.id.ends_with("-tick") || n.id.ends_with("-fav") && !n.id.starts_with("player")) {
                assert!(n.bounds.size.width >= px(23.9) && n.bounds.size.height >= px(23.9), "{name}: {} is {:?}", n.id, n.bounds.size);
            }
            cx.update_window(h, |_, w, _| w.remove_window()).unwrap();
        }
    }
}

#[gpui::test]
fn the_whole_gallery_renders_in_a_window(cx: &mut TestAppContext) {
    setup(cx);
    let h = cx.update(|cx| {
        let bounds = Bounds { origin: point(px(0.), px(0.)), size: size(px(1240.), px(900.)) };
        let h = cx
            .open_window(bakin_ui::window::options(bounds, "test"), |_, cx| {
                let v = cx.new(|_| BakinGallery::new(None));
                cx.new(|_| Frame::new("test", v))
            })
            .unwrap();
        AnyWindowHandle::from(h)
    });
    let ns = nodes(cx, h);
    for id in ["view-music", "side", "head-title", "row-1"] {
        find(&ns, id);
    }
}

#[gpui::test]
fn music_rows_play_select_tick_fav_and_open_their_menu(cx: &mut TestAppContext) {
    let (h, g) = piece(cx, "music-row", false);
    click(cx, h, "row-2", Modifiers::default());
    assert_eq!(read(cx, &g, |g| g.playing_id), Some(2));
    click(cx, h, "row-5", Modifiers::control());
    assert!(read(cx, &g, |g| g.selecting && g.selected.contains(&5)));
    click(cx, h, "row-1-tick", Modifiers::default());
    assert!(read(cx, &g, |g| g.selected.contains(&1)));
    // the ♥ doesn't play the song
    let before = read(cx, &g, |g| g.songs[1].fav);
    click(cx, h, "row-2-fav", Modifiers::default());
    assert_eq!(read(cx, &g, |g| (g.songs[1].fav, g.playing_id)), (!before, Some(2)));
    right_click(cx, h, "row-3");
    assert_eq!(read(cx, &g, |g| g.menu.map(|m| m.1)), Some(MenuKind::Row));
    let ns = nodes(cx, h);
    let item = find(&ns, "ctx-queue");
    let mut vcx = VisualTestContext::from_window(h, cx);
    vcx.simulate_click(item.bounds.center(), Modifiers::default());
    vcx.run_until_parked();
    assert!(read(cx, &g, |g| g.menu.is_none() && g.log.iter().any(|l| l == "pick ctx-queue")));
    // keyboard: Enter on a row is its click (while selecting: it ticks it)
    tab_to(cx, h, "row-4");
    keys(cx, h, "enter");
    assert!(read(cx, &g, |g| g.selected.contains(&4)));
}

#[gpui::test]
fn the_list_header_sorts_both_ways_and_selects_all(cx: &mut TestAppContext) {
    let (h, g) = piece(cx, "list-header", false);
    assert_eq!(read(cx, &g, |g| g.sort), Some((SortColumn::Title, SortOrder::Up)));
    click(cx, h, "head-title", Modifiers::default());
    assert_eq!(read(cx, &g, |g| g.sort), Some((SortColumn::Title, SortOrder::Down)));
    click(cx, h, "head-added", Modifiers::default());
    assert_eq!(read(cx, &g, |g| g.sort), Some((SortColumn::Added, SortOrder::Down)));
    tab_to(cx, h, "head-duration");
    keys(cx, h, "space");
    assert_eq!(read(cx, &g, |g| g.sort), Some((SortColumn::Duration, SortOrder::Up)));
    click(cx, h, "head-all", Modifiers::default());
    assert!(read(cx, &g, |g| g.selected.len() == g.songs.len()));
    // the header names its sort for screen readers
    let ns = nodes(cx, h);
    assert_eq!(find(&ns, "head-duration").label.as_deref(), Some("Clic: al revés"));
    assert_eq!(find(&ns, "head-title").label.as_deref(), Some("Ordenar por título"));
}

#[gpui::test]
fn photo_tiles_open_select_and_ask_for_their_menu(cx: &mut TestAppContext) {
    let (h, g) = piece(cx, "photo-tile", false);
    click(cx, h, "tile-0", Modifiers::default());
    assert!(read(cx, &g, |g| g.log.last().map(String::as_str) == Some("tile open 0")));
    click(cx, h, "tile-1-tick", Modifiers::default());
    assert!(read(cx, &g, |g| g.photo_selecting && g.photo_selected.contains(&1)));
    // while selecting, a click selects
    click(cx, h, "tile-2", Modifiers::default());
    assert!(read(cx, &g, |g| g.photo_selected.contains(&2)));
    right_click(cx, h, "tile-3");
    assert_eq!(read(cx, &g, |g| g.menu.map(|m| m.1)), Some(MenuKind::Photo));
    find(&nodes(cx, h), "ph-frame");
}

#[gpui::test]
fn the_player_bar_buttons_keys_and_progress(cx: &mut TestAppContext) {
    let (h, g) = piece(cx, "player-bar", false);
    click(cx, h, "player-play", Modifiers::default());
    assert!(!read(cx, &g, |g| g.playing));
    click(cx, h, "player-repeat", Modifiers::default());
    assert_eq!(read(cx, &g, |g| g.repeat), Repeat::Off);
    click(cx, h, "player-repeat", Modifiers::default());
    assert_eq!(read(cx, &g, |g| g.repeat), Repeat::All);
    click(cx, h, "player-shuffle", Modifiers::default());
    assert_eq!(read(cx, &g, |g| g.shuffle), None);
    click(cx, h, "player-timer", Modifiers::default());
    assert!(read(cx, &g, |g| g.timer.is_none()));
    // ⏭ click: +10 s
    let p0 = read(cx, &g, |g| g.position);
    click(cx, h, "player-next", Modifiers::default());
    assert!((read(cx, &g, |g| g.position) - (p0 + 10.0)).abs() < 0.01);
    // the progress bar: a click jumps, the arrows move, a right click opens A–B at the pointer
    tab_to(cx, h, "player-seek");
    let p1 = read(cx, &g, |g| g.position);
    keys(cx, h, "right");
    assert!(read(cx, &g, |g| g.position) > p1);
    let at = right_click(cx, h, "player-seek");
    let menu = read(cx, &g, |g| g.menu);
    assert!(matches!(menu, Some((p, MenuKind::Ab, _)) if p == at), "{menu:?}");
    find(&nodes(cx, h), "ab-a");
    // keyboard on the play button
    tab_to(cx, h, "player-play");
    keys(cx, h, "enter");
    assert!(read(cx, &g, |g| g.playing));
}

#[gpui::test]
fn aleatorio_opens_its_kinds_and_picks_one(cx: &mut TestAppContext) {
    let (h, g) = piece(cx, "split-button", false);
    click(cx, h, "shuffle-split-main", Modifiers::default());
    assert_eq!(read(cx, &g, |g| g.shuffle), Some(ShuffleKind::Smart));
    click(cx, h, "shuffle-split-more", Modifiers::default());
    assert!(read(cx, &g, |g| g.split_open));
    click(cx, h, "shuffle-split-album", Modifiers::default());
    assert_eq!(read(cx, &g, |g| (g.split_kind, g.split_open)), (ShuffleKind::Album, false));
    // Escape closes it
    click(cx, h, "shuffle-split-more", Modifiers::default());
    tab_to(cx, h, "shuffle-split-random");
    keys(cx, h, "escape");
    assert!(!read(cx, &g, |g| g.split_open));
}

#[gpui::test]
fn the_sidebar_selects_and_folds(cx: &mut TestAppContext) {
    let (h, g) = piece(cx, "sidebar", false);
    click(cx, h, "side-albums", Modifiers::default());
    assert_eq!(read(cx, &g, |g| g.side_current.to_string()), "side-albums");
    click(cx, h, "side-add-folder", Modifiers::default());
    assert!(read(cx, &g, |g| g.log.last().is_some_and(|l| l.contains("side-add-folder"))));
    let wide = find(&nodes(cx, h), "side").bounds.size.width;
    cx.update(|cx| g.update(cx, |g, cx| {
        g.side_folded = true;
        cx.notify()
    }));
    let ns = nodes(cx, h);
    assert_eq!(find(&ns, "side").bounds.size.width, px(58.));
    assert!(wide > px(200.));
    // folded: the playlists hide, the views stay, each with its name
    assert!(!ns.iter().any(|n| n.id.as_ref() == "side-pl-0"));
    assert_eq!(find(&ns, "side-albums").label.as_deref(), Some("Álbumes"));
}

#[gpui::test]
fn the_top_tabs_switch_and_the_plus_shows_tabs_without_closing(cx: &mut TestAppContext) {
    let (h, g) = piece(cx, "top-tabs", false);
    click(cx, h, "view-photos", Modifiers::default());
    assert_eq!(read(cx, &g, |g| g.view.to_string()), "photos");
    click(cx, h, "view-more", Modifiers::default());
    assert!(read(cx, &g, |g| g.tabs_menu));
    click(cx, h, "view-menu-convert", Modifiers::default());
    assert!(read(cx, &g, |g| g.show_convert && g.tabs_menu), "a check item keeps the menu open");
    find(&nodes(cx, h), "view-convert");
    assert_eq!(find(&nodes(cx, h), "view-downloads").label.as_deref(), Some("Descargas (descargando)"));
}

#[gpui::test]
fn download_rows_run_their_actions(cx: &mut TestAppContext) {
    let (h, g) = piece(cx, "download-row", false);
    click(cx, h, "dl-now-cancel", Modifiers::default());
    assert!(read(cx, &g, |g| g.log.last().map(String::as_str) == Some("dl dl-now-cancel")));
    // a row's actions work from the keyboard (they show while focused)
    tab_to(cx, h, "dl-err-retry");
    keys(cx, h, "enter");
    assert!(read(cx, &g, |g| g.log.last().map(String::as_str) == Some("dl dl-err-retry")));
}

#[gpui::test]
fn the_equalizer_presets_switch_and_bands(cx: &mut TestAppContext) {
    let (h, g) = piece(cx, "eq", false);
    click(cx, h, "eq-vocal", Modifiers::default());
    assert_eq!(read(cx, &g, |g| (g.gains, g.eq_on)), (bakin_ui::bakin::eq::PRESETS[2].2, true));
    click(cx, h, "eq-flat", Modifiers::default());
    assert_eq!(read(cx, &g, |g| (g.gains, g.eq_on)), ([0; 10], false));
    click(cx, h, "eq-on", Modifiers::default());
    assert!(read(cx, &g, |g| g.eq_on));
    tab_to(cx, h, "eq-band3");
    keys(cx, h, "up");
    assert_eq!(read(cx, &g, |g| g.gains[3]), 1);
    // the bands stay inside the piece (R32)
    let ns = nodes(cx, h);
    let panel = find(&ns, "eq").bounds;
    for i in 0..10 {
        let b = find(&ns, &format!("eq-band{i}")).bounds;
        assert!(panel.contains(&b.origin) && b.bottom() <= panel.bottom(), "band {i}");
    }
}

#[gpui::test]
fn a_lyrics_line_jumps_there(cx: &mut TestAppContext) {
    let (h, g) = piece(cx, "lyrics", false);
    // the line playing (centred) is in view: a click jumps to its start
    click(cx, h, "lyrics-line7", Modifiers::default());
    assert_eq!(read(cx, &g, |g| g.position), 38.5);
    click(cx, h, "lyrics-close", Modifiers::default());
    assert!(!read(cx, &g, |g| g.lyrics_open));
}

#[gpui::test]
fn the_colour_filter_picks_unpicks_and_clears(cx: &mut TestAppContext) {
    let (h, g) = piece(cx, "color-dots", false);
    click(cx, h, "color-clear", Modifiers::default());
    assert_eq!(read(cx, &g, |g| (g.color, g.color_open)), (None, false), "× clears without opening");
    click(cx, h, "color-chip", Modifiers::default());
    assert!(read(cx, &g, |g| g.color_open));
    assert_eq!(nodes(cx, h).iter().filter(|n| n.id.starts_with("color-") && n.id.len() == 12).count(), 29);
    click(cx, h, "color-cc0000", Modifiers::default());
    assert_eq!(read(cx, &g, |g| g.color), Some(0xcc0000));
    // open it again by the swatch (the chip's middle is its «×» now)
    let chip = find(&nodes(cx, h), "color-chip").bounds;
    let mut vcx = VisualTestContext::from_window(h, cx);
    vcx.simulate_click(point(chip.origin.x + px(20.), chip.center().y), Modifiers::default());
    vcx.run_until_parked();
    click(cx, h, "color-cc0000", Modifiers::default());
    assert_eq!(read(cx, &g, |g| g.color), None, "the same colour again: any colour");
}

#[gpui::test]
fn the_crop_box_moves_with_arrows_and_drag_only_on_the_cut_axis(cx: &mut TestAppContext) {
    let (h, g) = piece(cx, "crop-box", false);
    tab_to(cx, h, "crop-box");
    keys(cx, h, "right");
    let (x, y) = read(cx, &g, |g| g.crop);
    assert!((x - 0.32).abs() < 1e-4 && y == 0.5);
    keys(cx, h, "shift-left");
    keys(cx, h, "down");
    let (x2, y2) = read(cx, &g, |g| g.crop);
    assert!((x2 - 0.22).abs() < 1e-4 && y2 == 0.5, "{x2} {y2}");
    // a drag to the right
    let b = find(&nodes(cx, h), "crop-box").bounds;
    let from = b.center();
    let mut vcx = VisualTestContext::from_window(h, cx);
    vcx.simulate_mouse_down(from, MouseButton::Left, Modifiers::default());
    vcx.simulate_mouse_move(point(from.x + px(60.), from.y), Some(MouseButton::Left), Modifiers::default());
    vcx.simulate_mouse_up(point(from.x + px(60.), from.y), MouseButton::Left, Modifiers::default());
    vcx.run_until_parked();
    let (x3, _) = read(cx, &g, |g| g.crop);
    assert!(x3 > x2 + 0.1, "{x3}");
}

#[gpui::test]
fn the_hotkey_recorder_records_asks_for_a_modifier_and_cancels(cx: &mut TestAppContext) {
    let (h, g) = piece(cx, "hotkey", false);
    click(cx, h, "hk-1-key", Modifiers::default());
    assert_eq!(read(cx, &g, |g| g.recording), Some(1));
    assert!(find(&nodes(cx, h), "hk-1-key").label.unwrap().contains("Presiona la combinación…"));
    tab_to(cx, h, "hk-1-key");
    keys(cx, h, "k");
    assert_eq!(read(cx, &g, |g| g.hotkey_hint.clone()).as_deref(), Some("Con Ctrl, Alt o Shift…"));
    keys(cx, h, "ctrl-shift-k");
    assert_eq!(read(cx, &g, |g| (g.recording, g.hotkeys[1].combo.clone())), (None, Some("ctrl+shift+KeyK".into())));
    assert!(find(&nodes(cx, h), "hk-1-key").label.unwrap().contains("Ctrl + Shift + K"));
    click(cx, h, "hk-0-key", Modifiers::default());
    tab_to(cx, h, "hk-0-key");
    keys(cx, h, "escape");
    assert_eq!(read(cx, &g, |g| (g.recording, g.hotkeys[0].combo.clone())), (None, Some("ctrl+shift+KeyG".into())));
}

#[gpui::test]
fn the_qr_block_changes_the_code(cx: &mut TestAppContext) {
    let (h, g) = piece(cx, "qr", false);
    click(cx, h, "lan-new-code", Modifiers::default());
    assert!(read(cx, &g, |g| g.log.last().map(String::as_str) == Some("lan new code")));
}

#[gpui::test]
fn the_context_menu_dims_what_cant_be_done_yet(cx: &mut TestAppContext) {
    let (h, _) = piece(cx, "context-menu", false);
    let ns = nodes(cx, h);
    // «Hasta (B)» before A + 1 s: shown, not a tab stop
    assert!(find(&ns, "ab-b").tab_index.is_none());
    assert!(find(&ns, "ab-a").tab_index.is_some());
    let row = find(&ns, "ctx-row").bounds;
    assert!(row.size.width >= px(176.));
}
