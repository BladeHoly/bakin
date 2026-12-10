//! Layer 1 for the main window's frame (PLAN-1.0 α4 U2–U4, QA C220–C224): headless, no GPU, no
//! real input. The chrome and its ids, the keys (Ctrl B / K / F / D, Esc), the drawer at 900 px and
//! under, each number once, the «+» tabs, the folder's ✕ and its dialog, the search's debounce and
//! a pasted link, what it remembers, and a background drawn only on size or tint.

use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use bakin_ui::images::{self, GeneratedThumbs, ImageCache, SharedCache};
use bakin_ui::main_window::prefs::{self, MemoryPrefs, Placement, Prefs};
use bakin_ui::main_window::{Entry, FakeLibrary, FakeStatus, Layout, MainWindow, Pending, View};
use bakin_ui::registry::{self, Node};
use gpui::{point, px, size, AnyWindowHandle, AppContext, Bounds, Entity, Modifiers, TestAppContext, VisualTestContext};

fn setup(cx: &mut TestAppContext) {
    cx.update(|cx| {
        bakin_ui::init(cx);
        if cx.try_global::<SharedCache>().is_none() {
            let c = ImageCache::new(Arc::new(GeneratedThumbs), images::CAP_BYTES, 0, cx);
            cx.set_global(SharedCache(c));
        }
    });
}

fn open(cx: &mut TestAppContext, w: f32, prefs: Rc<MemoryPrefs>) -> (AnyWindowHandle, Entity<MainWindow>) {
    setup(cx);
    cx.update(|cx| {
        let bounds = Bounds { origin: point(px(0.), px(0.)), size: size(px(w), px(840.)) };
        let mut view = None;
        let p: Rc<dyn Prefs> = prefs;
        let (handle, _) = gpui_kit::open_window(bakin_ui::window::options(bounds, "Bakin"), cx, |window, cx| {
            let v = cx.new(|cx| MainWindow::new(Rc::new(FakeLibrary::default()), Rc::new(FakeStatus::default()), p, window, cx));
            view = Some(v.clone());
            v
        })
        .expect("open window");
        (handle, view.unwrap())
    })
}

fn nodes(cx: &mut TestAppContext, h: AnyWindowHandle) -> Vec<Node> {
    cx.run_until_parked();
    cx.update_window(h, |_, window, _| window.refresh()).unwrap();
    cx.run_until_parked();
    cx.update_window(h, |_, window, _| registry::snapshot(window)).unwrap()
}

fn has(ns: &[Node], id: &str) -> bool {
    ns.iter().any(|n| n.id.as_ref() == id)
}

fn node(ns: &[Node], id: &str) -> Node {
    ns.iter().find(|n| n.id.as_ref() == id).unwrap_or_else(|| panic!("no node {id}")).clone()
}

fn keys(cx: &mut TestAppContext, h: AnyWindowHandle, k: &str) {
    let mut vcx = VisualTestContext::from_window(h, cx);
    vcx.simulate_keystrokes(k);
    vcx.run_until_parked();
}

fn click(cx: &mut TestAppContext, h: AnyWindowHandle, id: &str) {
    let at = node(&nodes(cx, h), id).bounds.center();
    let mut vcx = VisualTestContext::from_window(h, cx);
    vcx.simulate_click(at, Modifiers::default());
    vcx.run_until_parked();
}

fn resize(cx: &mut TestAppContext, h: AnyWindowHandle, w: f32) {
    let vcx = VisualTestContext::from_window(h, cx);
    vcx.simulate_resize(size(px(w), px(840.)));
    cx.run_until_parked();
}

/// C220: the frame is whole on its first frame (no «unassembled» window), every control has its
/// id, a name, a tab stop and ≥ 24 px, the caption buttons are there and aren't tab stops.
#[gpui::test]
fn the_frame_is_whole_from_the_first_frame(cx: &mut TestAppContext) {
    let (h, _) = open(cx, 1920., Rc::new(MemoryPrefs::default()));
    // right after open_window, before anything else ran
    let first = cx.update_window(h, |_, window, _| registry::snapshot(window)).unwrap();
    for id in ["btn-side", "btn-version", "view-music", "view-photos", "view-more", "lib-q", "btn-download", "btn-settings", "win-min", "win-max", "win-close", "top-drag", "side-library", "mv-songs", "btn-add-folder", "lib-title"] {
        assert!(has(&first, id), "{id} missing from the first frame");
    }
    let ns = nodes(cx, h);
    // the 11 views of the Música card, in order, with Mixes and Playlists
    let views: Vec<_> = ["queue", "songs", "favorites", "artists", "albums", "top", "recent", "added", "never", "stats", "deleted"].iter().map(|k| node(&ns, &format!("mv-{k}"))).collect();
    assert!(views.windows(2).all(|w| w[0].bounds.origin.y < w[1].bounds.origin.y));
    for id in ["mix-daily", "pl-pl-run", "btn-new-playlist", "col-music-main", "col-music-main-remove"] {
        assert!(has(&ns, id), "{id}");
    }
    let mut seen = std::collections::HashSet::new();
    for n in ns.iter().filter(|n| n.role.interactive() && n.visible) {
        assert!(n.label.as_ref().is_some_and(|l| !l.is_empty()), "{} has no name", n.id);
        assert!(n.tab_index.is_some(), "{} isn't a tab stop", n.id);
        assert!(f32::from(n.bounds.size.width).min(f32::from(n.bounds.size.height)) >= 23.5, "{} is small: {:?}", n.id, n.bounds.size);
        assert!(seen.insert(n.id.clone()), "{} twice", n.id);
    }
    for id in ["win-min", "win-max", "win-close"] {
        assert_eq!(node(&ns, id).tab_index, None, "{id}: caption buttons aren't tab stops");
    }
    // one height for the whole bar (C78)
    for id in ["view", "view-more", "lib-q", "btn-download", "btn-settings", "win-min"] {
        assert_eq!(f32::from(node(&ns, id).bounds.size.height).round(), 40.0, "{id}");
    }
    // a wide window: the search and «Descargar» centred in it (C74)
    let s = node(&ns, "lib-q").bounds;
    let dl = node(&ns, "btn-download").bounds;
    let mid = (f32::from(s.origin.x) + f32::from(dl.origin.x + dl.size.width)) / 2.0;
    assert!((mid - 960.0).abs() <= 4.0, "the centre is at {mid}");
}

/// C221 (C31, C32, C76; C890): Música keeps its count beside the title (like the web's «Todo»),
/// folded or not; Ctrl B folds to 58 px; ☰ stays over the folded column; remembered.
#[gpui::test]
fn ctrl_b_folds_the_sidebar_and_the_count_moves(cx: &mut TestAppContext) {
    let prefs = Rc::new(MemoryPrefs::default());
    let (h, v) = open(cx, 1280., prefs.clone());
    let ns = nodes(cx, h);
    assert_eq!(node(&ns, "lib-count").text.as_deref(), Some("5214 temas"), "«Todo» with its count (C890)");
    assert_eq!(node(&ns, "lib-title").text.as_deref(), Some("Todo"));
    keys(cx, h, "ctrl-b");
    let ns = nodes(cx, h);
    assert!(f32::from(node(&ns, "side-library").bounds.size.width) <= 60.0);
    assert_eq!(node(&ns, "lib-count").text.as_deref(), Some("5214 temas"));
    assert!(!has(&ns, "btn-new-playlist") && !has(&ns, "mix-daily"), "folded: no playlists, no mixes");
    let toggle = node(&ns, "btn-side").bounds;
    let side = node(&ns, "side-library").bounds;
    let mid = |b: Bounds<gpui::Pixels>| f32::from(b.origin.x) + f32::from(b.size.width) / 2.0;
    assert!((mid(toggle) - mid(side)).abs() <= 3.0, "☰ over the column: {} vs {}", mid(toggle), mid(side));
    assert_eq!(prefs.get(prefs::SIDE).as_deref(), Some("collapsed"));
    keys(cx, h, "ctrl-b");
    assert!(!cx.update(|cx| v.read(cx).side_collapsed));
    assert_eq!(prefs.get(prefs::SIDE).as_deref(), Some("open"));
    // an entry without a number: the title says it
    click(cx, h, "mv-recent");
    let ns = nodes(cx, h);
    assert_eq!(node(&ns, "lib-title").text.as_deref(), Some("Escuchadas hace poco"));
    assert!(has(&ns, "lib-count"));
    // Favoritas too, with its number in the sidebar beside it (C890)
    click(cx, h, "mv-favorites");
    let ns = nodes(cx, h);
    assert!(node(&ns, "lib-count").text.as_deref().is_some_and(|t| t.ends_with(" temas") || t.ends_with(" tema")), "{:?}", node(&ns, "lib-count").text);
}

/// C222 (C34, C76 parts, C105): at 900 px and under the sidebar is a drawer: ☰ / Ctrl B opens it,
/// picking something, Esc or crossing 900 px closes it; nothing goes past the right edge.
#[gpui::test]
fn the_drawer_at_900_and_under(cx: &mut TestAppContext) {
    let (h, v) = open(cx, 1280., Rc::new(MemoryPrefs::default()));
    for w in [1280., 980., 720., 520.] {
        resize(cx, h, w);
        let ns = nodes(cx, h);
        let vw = cx.update_window(h, |_, window, _| f32::from(window.viewport_size().width)).unwrap();
        for n in ns.iter().filter(|n| n.visible) {
            assert!(f32::from(n.bounds.origin.x + n.bounds.size.width) <= vw + 1.0, "{w}: {} past the edge ({:?})", n.id, n.bounds);
        }
        let narrow = Layout::for_width(vw).narrow;
        assert_eq!(has(&ns, "side-library"), !narrow, "{w}");
        assert_eq!(has(&ns, "btn-version"), !narrow, "{w}: the brand only above 900");
        assert_eq!(has(&ns, "view-more"), vw > 640.0, "{w}: «+» only above 640");
        if narrow {
            assert!(has(&ns, "lib-count"), "{w}: no sidebar, the count in the title");
        }
    }
    resize(cx, h, 720.);
    keys(cx, h, "ctrl-b");
    assert!(cx.update(|cx| v.read(cx).drawer_open));
    let ns = nodes(cx, h);
    assert!(has(&ns, "side-library") && has(&ns, "lib-count"), "Música keeps its count (C890)");
    assert!(f32::from(node(&ns, "side-library").bounds.origin.x) >= -1.0);
    keys(cx, h, "escape");
    assert!(!cx.update(|cx| v.read(cx).drawer_open), "Esc closes the drawer");
    keys(cx, h, "ctrl-b");
    click(cx, h, "mv-favorites");
    assert!(!cx.update(|cx| v.read(cx).drawer_open), "picking closes the drawer");
    assert_eq!(cx.update(|cx| v.read(cx).music.entry.clone()), Entry::View("favorites"));
    keys(cx, h, "ctrl-b");
    resize(cx, h, 1280.);
    assert!(!cx.update(|cx| v.read(cx).drawer_open), "crossing 900 px closes it");
    assert!(!cx.update(|cx| v.read(cx).side_collapsed), "and the wide sidebar didn't fold");
}

/// C223 (C33, C74): Ctrl K / Ctrl F focus the search, Ctrl D opens «Descargar» on the link and Esc
/// closes it; the «+» shows Convertir without closing and remembers it; tabs switch spaces.
#[gpui::test]
fn keys_tabs_and_the_plus_menu(cx: &mut TestAppContext) {
    let prefs = Rc::new(MemoryPrefs::default());
    let (h, v) = open(cx, 1280., prefs.clone());
    keys(cx, h, "ctrl-k");
    assert!(node(&nodes(cx, h), "lib-q").focused);
    keys(cx, h, "tab");
    keys(cx, h, "ctrl-f");
    assert!(node(&nodes(cx, h), "lib-q").focused);
    // Ctrl B works from inside the search too
    keys(cx, h, "ctrl-b");
    assert!(cx.update(|cx| v.read(cx).side_collapsed));
    keys(cx, h, "ctrl-b");
    keys(cx, h, "ctrl-d");
    assert_eq!(cx.update(|cx| v.read(cx).pending.clone()), Some(Pending::Hub { section: "link".into(), text: None }));
    assert!(has(&nodes(cx, h), "hub"), "the hub, on «Un enlace»");
    // no shortcuts under a dialog
    keys(cx, h, "ctrl-b");
    assert!(!cx.update(|cx| v.read(cx).side_collapsed));
    keys(cx, h, "escape");
    assert!(cx.update(|cx| v.read(cx).pending.is_none()), "Esc closes the dialog");
    // «Descargar» opens the last section used
    click(cx, h, "btn-download");
    assert_eq!(cx.update(|cx| v.read(cx).pending.clone()), Some(Pending::Hub { section: "link".into(), text: None }));
    keys(cx, h, "escape");
    // the «+»: Pestañas arriba › Convertir, twice in a row without closing
    click(cx, h, "view-more");
    assert!(has(&nodes(cx, h), "view-menu"));
    click(cx, h, "view-menu-convert");
    assert!(cx.update(|cx| v.read(cx).tabs_menu), "the menu stays open");
    click(cx, h, "view-menu-downloads");
    assert_eq!(prefs.get(prefs::TABS).as_deref(), Some("downloads,convert"));
    keys(cx, h, "escape");
    let ns = nodes(cx, h);
    assert!(has(&ns, "view-convert") && has(&ns, "view-downloads"));
    // Imágenes: its own sidebar and search; remembered
    click(cx, h, "view-photos");
    let ns = nodes(cx, h);
    assert!(has(&ns, "scope-all") && has(&ns, "tags-card") && !has(&ns, "mv-songs"));
    assert_eq!(prefs.get(prefs::VIEW).as_deref(), Some("photos"));
    assert_eq!(cx.update(|cx| v.read(cx).view), View::Photos);
}

/// C224 (C111 parts): a folder's ✕ asks first; «Quitar» forgets it (its files untouched), a
/// Bakin collection has no ✕.
#[gpui::test]
fn removing_a_folder_asks_first(cx: &mut TestAppContext) {
    let (h, v) = open(cx, 1280., Rc::new(MemoryPrefs::default()));
    let ns = nodes(cx, h);
    assert!(!has(&ns, "col-music-dl-remove"), "Bakin's own collection has no ✕");
    click(cx, h, "col-music-main");
    assert_eq!(cx.update(|cx| v.read(cx).music.entry.clone()), Entry::Collection("music-main".into()));
    click(cx, h, "col-music-main-remove");
    let ns = nodes(cx, h);
    assert!(has(&ns, "dlg-remove-folder"));
    assert!(node(&ns, "dlg-remove-text").text.as_deref().unwrap().starts_with("Música ("));
    click(cx, h, "dlg-remove-cancel");
    assert!(has(&nodes(cx, h), "col-music-main"));
    click(cx, h, "col-music-main-remove");
    click(cx, h, "dlg-remove-ok");
    let ns = nodes(cx, h);
    assert!(!has(&ns, "col-music-main") && !has(&ns, "dlg-remove-folder"));
    assert_eq!(cx.update(|cx| v.read(cx).music.entry.clone()), Entry::View("songs"), "a removed folder isn't selected");
}

/// The search waits 250 ms; a link pasted into it opens «Descargar» on «Un enlace»; Esc empties it.
#[gpui::test]
fn the_search_debounces_and_a_link_opens_the_hub(cx: &mut TestAppContext) {
    let (h, v) = open(cx, 1280., Rc::new(MemoryPrefs::default()));
    keys(cx, h, "ctrl-k");
    let mut vcx = VisualTestContext::from_window(h, cx);
    vcx.simulate_input("luces");
    assert_eq!(cx.update(|cx| v.read(cx).music.q.clone()), "", "not before 250 ms");
    cx.executor().advance_clock(Duration::from_millis(300));
    cx.run_until_parked();
    assert_eq!(cx.update(|cx| v.read(cx).music.q.clone()), "luces");
    let ns = nodes(cx, h);
    assert_eq!(node(&ns, "lib-title").text.as_deref(), Some("Resultados de «luces»"));
    assert!(has(&ns, "lib-count"), "filtered: the count shows");
    keys(cx, h, "escape");
    cx.executor().advance_clock(Duration::from_millis(300));
    cx.run_until_parked();
    assert_eq!(cx.update(|cx| v.read(cx).music.q.clone()), "");
    cx.update(|cx| cx.write_to_clipboard(gpui::ClipboardItem::new_string("https://example.com/watch?v=abc".into())));
    keys(cx, h, "ctrl-v");
    assert_eq!(
        cx.update(|cx| v.read(cx).pending.clone()),
        Some(Pending::Hub { section: "link".into(), text: Some("https://example.com/watch?v=abc".into()) })
    );
}

/// What it remembers comes back: the space, the folded sidebar, the extra tabs.
#[gpui::test]
fn it_opens_as_it_was_left(cx: &mut TestAppContext) {
    let prefs = Rc::new(MemoryPrefs::with(&[("view", "photos"), ("side", "collapsed"), ("tabs", "convert")]));
    let (h, v) = open(cx, 1280., prefs);
    let ns = nodes(cx, h);
    assert_eq!(cx.update(|cx| v.read(cx).view), View::Photos);
    assert!(has(&ns, "tags-fold"), "folded Imágenes: the tags are one button");
    assert!(has(&ns, "view-convert") && !has(&ns, "view-downloads"));
    click(cx, h, "tags-fold");
    assert!(!cx.update(|cx| v.read(cx).side_collapsed), "the tags button opens the sidebar");
    // the window's place survives the round trip
    let p = Placement { bounds: Bounds { origin: point(px(30.), px(40.)), size: size(px(1000.), px(700.)) }, maximized: false };
    assert_eq!(Placement::decode(&p.encode()), Some(p));
}

/// U3: the background is built once, again only for a new size (after it settles) or a new tint;
/// re-rendering never rebuilds it.
#[gpui::test]
fn the_background_is_drawn_only_on_size_or_tint(cx: &mut TestAppContext) {
    let (h, v) = open(cx, 1280., Rc::new(MemoryPrefs::with(&[("bg.tint", "on")])));
    for _ in 0..5 {
        nodes(cx, h);
    }
    assert_eq!(cx.update(|cx| v.read(cx).backdrop_state().builds), 1);
    resize(cx, h, 980.);
    cx.executor().advance_clock(Duration::from_millis(400));
    cx.run_until_parked();
    nodes(cx, h);
    assert_eq!(cx.update(|cx| v.read(cx).backdrop_state().builds), 2);
    cx.update(|cx| v.update(cx, |m, cx| {
        assert!(m.set_cover_tint(Some(bakin_ui::backdrop::Tint::of([0.6, 0.12, 20.0])), cx));
        assert!(!m.set_cover_tint(Some(bakin_ui::backdrop::Tint::of([0.61, 0.125, 22.0])), cx), "a small change doesn't redraw");
    }));
    cx.run_until_parked();
    nodes(cx, h);
    assert_eq!(cx.update(|cx| v.read(cx).backdrop_state().builds), 3);
}

/// C182: Tab to a stop low in the sidebar of a short window: the column scrolls to it.
#[gpui::test]
fn the_sidebar_scrolls_to_the_focus(cx: &mut TestAppContext) {
    let (h, _) = open(cx, 1100., Rc::new(MemoryPrefs::default()));
    let vcx = VisualTestContext::from_window(h, cx);
    vcx.simulate_resize(size(px(1100.), px(560.)));
    cx.run_until_parked();
    for _ in 0..200 {
        let ns = nodes(cx, h);
        if ns.iter().any(|n| n.id.as_ref() == "col-music-dl" && n.focused) {
            for _ in 0..6 {
                nodes(cx, h);
            }
            let ns = nodes(cx, h);
            let n = node(&ns, "col-music-dl");
            assert!(n.visible, "{:?}", n.bounds);
            return;
        }
        cx.update_window(h, |_, window, cx| window.focus_next(cx)).unwrap();
    }
    panic!("Tab never reached col-music-dl");
}
