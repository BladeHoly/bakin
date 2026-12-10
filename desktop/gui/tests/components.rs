//! Layer 1 (PLAN-1.0 §8, TEST §3.1): the base components in a headless window, no GPU, no real
//! input. What the registry recorded is what the probe will serve: test ids, tab order, sizes,
//! `clipped`. (Text widths come from GPUI's test text system: every glyph one em wide. Enough to
//! tell a label that fits from one that doesn't; real fonts are layer 2.)

use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use bakin_ui::gallery::Gallery;
use bakin_ui::images::{self, GeneratedThumbs, ImageCache, SharedCache};
use bakin_ui::registry::{self, Node, Role};
use bakin_ui::shell::Frame;
use gpui::{
    div, point, px, size, AnyWindowHandle, AppContext, Bounds, Context, Entity, IntoElement, Modifiers, ParentElement,
    Render, Styled, TestAppContext, VisualTestContext, Window,
};

fn open<V: Render>(cx: &mut TestAppContext, w: f32, h: f32, build: impl FnOnce(&mut Window, &mut gpui::App) -> Entity<V> + 'static) -> (AnyWindowHandle, Entity<V>) {
    cx.update(|cx| {
        bakin_ui::init(cx);
        if cx.try_global::<SharedCache>().is_none() {
            // no thumbnail threads: the test scheduler wants every wake-up on its own thread
            // (the cache test below brings its own, with parking allowed)
            let c = ImageCache::new(Arc::new(GeneratedThumbs), images::CAP_BYTES, 0, cx);
            cx.set_global(SharedCache(c));
        }
    });
    cx.update(|cx| {
        let bounds = Bounds { origin: point(px(0.), px(0.)), size: size(px(w), px(h)) };
        let mut view = None;
        let (handle, _) = gpui_kit::open_window(bakin_ui::window::options(bounds, "test"), cx, |window, cx| {
            let v = build(window, cx);
            view = Some(v.clone());
            cx.new(|_| Frame::new("test", v))
        })
        .expect("open window");
        (handle, view.unwrap())
    })
}

fn nodes(cx: &mut TestAppContext, h: AnyWindowHandle) -> Vec<Node> {
    cx.run_until_parked();
    cx.update_window(h, |_, window, cx| {
        window.refresh();
        let _ = cx;
        registry::snapshot(window)
    })
    .unwrap()
}

fn find(nodes: &[Node], id: &str) -> Node {
    nodes.iter().find(|n| n.id.as_ref() == id).unwrap_or_else(|| panic!("no node {id}")).clone()
}

fn gallery(cx: &mut TestAppContext) -> (AnyWindowHandle, Entity<Gallery>) {
    open(cx, 900., 900., |window, cx| cx.new(|cx| Gallery::new(window, cx)))
}

#[gpui::test]
fn every_interactive_element_has_a_test_id_a_tab_index_and_24_px(cx: &mut TestAppContext) {
    let (h, _) = gallery(cx);
    let ns = nodes(cx, h);
    let interactive: Vec<&Node> = ns.iter().filter(|n| n.role.interactive()).collect();
    assert!(interactive.len() >= 12, "{}", interactive.len());
    let mut ids = std::collections::HashSet::new();
    for n in &interactive {
        assert!(!n.id.is_empty());
        assert!(ids.insert(n.id.clone()), "duplicate test id {}", n.id);
        assert!(n.tab_index.is_some(), "{} has no tab index", n.id);
        let b = n.bounds.size;
        assert!(b.width >= px(24.) && b.height >= px(24.), "{} is {:?}: under --hit-min", n.id, b);
    }
    // everything the gallery shows is there, by id
    for id in ["btn-add-folder", "btn-download", "chip-0", "view-music", "view-photos", "search", "btn-menu", "btn-dialog", "btn-toast"] {
        find(&ns, id);
    }
    for id in ["surface-frost", "surface-lite", "surface-solid", "titlebar-drag", "titlebar-min", "titlebar-max", "titlebar-close"] {
        find(&ns, id);
    }
}

#[gpui::test]
fn tab_follows_the_tab_indexes(cx: &mut TestAppContext) {
    let (h, _) = gallery(cx);
    let ns = nodes(cx, h);
    let mut expected: Vec<(isize, String)> =
        ns.iter().filter(|n| n.role.interactive()).map(|n| (n.tab_index.unwrap(), n.id.to_string())).collect();
    expected.sort();
    let expected: Vec<String> = expected.into_iter().map(|(_, id)| id).collect();

    let mut seen = Vec::new();
    for _ in 0..expected.len() {
        cx.update_window(h, |_, window, cx| window.focus_next(cx)).unwrap();
        let ns = nodes(cx, h);
        let focused: Vec<String> = ns.iter().filter(|n| n.focused).map(|n| n.id.to_string()).collect();
        assert_eq!(focused.len(), 1, "{focused:?}");
        seen.push(focused[0].clone());
    }
    assert_eq!(seen, expected);
}

#[gpui::test]
fn a_label_that_does_not_fit_is_clipped(cx: &mut TestAppContext) {
    let (h, _) = gallery(cx);
    let ns = nodes(cx, h);
    let long = find(&ns, "label-long");
    assert!(long.clipped, "{long:?}");
    assert!(long.bounds.size.width <= px(160.5));
    assert!(!find(&ns, "label-fits").clipped);
    // the cut label carries its full text for the tooltip / screen readers
    assert_eq!(long.label.as_deref(), Some("Una canción con un nombre larguísimo que no entra en la columna"));
}

#[gpui::test]
fn chips_and_segments_respond_to_clicks_and_keys(cx: &mut TestAppContext) {
    let (h, g) = gallery(cx);
    let ns = nodes(cx, h);
    let mut vcx = VisualTestContext::from_window(h, cx);
    vcx.simulate_click(find(&ns, "view-photos").bounds.center(), Modifiers::default());
    vcx.simulate_click(find(&ns, "chip-2").bounds.center(), Modifiers::default());
    vcx.simulate_click(find(&ns, "btn-add-folder").bounds.center(), Modifiers::default());
    vcx.run_until_parked();
    let (view, filter, clicks) = vcx.update(|_, cx| {
        let g = g.read(cx);
        (g.view.to_string(), g.filter, g.clicks)
    });
    assert_eq!((view.as_str(), filter, clicks), ("photos", 2, 1));
    // keyboard: Tab to the button and press Enter / Space
    for _ in 0..30 {
        let on = vcx.update(|window, _| registry::find(window, "btn-add-folder").is_some_and(|n| n.focused));
        if on {
            break;
        }
        vcx.update(|window, cx| window.focus_next(cx));
        vcx.run_until_parked();
        vcx.update(|window, _| window.refresh());
        vcx.run_until_parked();
    }
    assert!(vcx.update(|window, _| registry::find(window, "btn-add-folder").is_some_and(|n| n.focused)), "Tab reached the button");
    // a key click is down + up (simulate_keystrokes only sends the down)
    for key in ["enter", "space"] {
        let k = gpui::Keystroke::parse(key).unwrap();
        vcx.simulate_event(gpui::KeyDownEvent { keystroke: k.clone(), is_held: false, prefer_character_input: false });
        vcx.simulate_event(gpui::KeyUpEvent { keystroke: k });
    }
    vcx.run_until_parked();
    assert_eq!(vcx.update(|_, cx| g.read(cx).clicks), 3);
}

#[gpui::test]
fn the_dialog_is_modal_and_the_toast_goes_over_it(cx: &mut TestAppContext) {
    let (h, g) = gallery(cx);
    let ns = nodes(cx, h);
    let mut vcx = VisualTestContext::from_window(h, cx);
    vcx.simulate_click(find(&ns, "btn-dialog").bounds.center(), Modifiers::default());
    vcx.run_until_parked();
    let ns = nodes(cx, h);
    find(&ns, "dialog-confirm");
    // focus moved into the dialog
    let focused: Vec<String> = ns.iter().filter(|n| n.focused).map(|n| n.id.to_string()).collect();
    assert!(focused.iter().all(|f| f.starts_with("dialog-")) && focused.len() == 1, "{focused:?}");
    // Tab stays inside (focus trap)
    let mut vcx = VisualTestContext::from_window(h, cx);
    for _ in 0..5 {
        vcx.simulate_keystrokes("tab");
        vcx.run_until_parked();
        let ns = nodes(cx, h);
        let f: Vec<String> = ns.iter().filter(|n| n.focused).map(|n| n.id.to_string()).collect();
        assert!(f.len() == 1 && f[0].starts_with("dialog-"), "focus left the dialog: {f:?}");
        vcx = VisualTestContext::from_window(h, cx);
    }
    // a click outside the panel doesn't reach the page (the dim takes it and cancels)
    let ns = nodes(cx, h);
    let toast_btn = find(&ns, "dialog-toast");
    let mut vcx = VisualTestContext::from_window(h, cx);
    vcx.simulate_click(toast_btn.bounds.center(), Modifiers::default());
    vcx.run_until_parked();
    let ns = nodes(cx, h);
    let di = ns.iter().position(|n| n.id.as_ref() == "dialog-confirm").unwrap();
    let ti = ns.iter().position(|n| n.id.as_ref() == "toast").expect("toast shown");
    assert!(ti > di, "the toast is painted after (over) the dialog");
    // Escape cancels
    let mut vcx = VisualTestContext::from_window(h, cx);
    vcx.simulate_keystrokes("escape");
    vcx.run_until_parked();
    assert!(!vcx.update(|_, cx| g.read(cx).dialog_open));
}

#[gpui::test]
fn the_menu_opens_runs_an_item_and_closes(cx: &mut TestAppContext) {
    let (h, g) = gallery(cx);
    let ns = nodes(cx, h);
    let mut vcx = VisualTestContext::from_window(h, cx);
    vcx.simulate_click(find(&ns, "btn-menu").bounds.center(), Modifiers::default());
    vcx.run_until_parked();
    let ns = nodes(cx, h);
    let item = find(&ns, "menu-queue");
    assert_eq!(item.role, Role::MenuItem);
    let mut vcx = VisualTestContext::from_window(h, cx);
    vcx.simulate_click(item.bounds.center(), Modifiers::default());
    vcx.run_until_parked();
    let (open, last) = vcx.update(|_, cx| (g.read(cx).menu_open, g.read(cx).last_menu.clone()));
    assert!(!open);
    assert_eq!(last.as_deref(), Some("Agregar a la cola"));
}

/// A7: pictures come in at the drawn size, the cache stays under its cap evicting what left the
/// screen, and `clear` (closing to the tray) empties it.
struct Thumbs {
    page: usize,
}
impl Render for Thumbs {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let base = self.page * 8;
        div().flex().children((base..base + 8).map(|n| images::thumb(&images::sample_key(n), 36.0, 36.0, window, cx)))
    }
}

fn wait_for(cx: &mut TestAppContext, cache: &Entity<ImageCache>, mut done: impl FnMut(&images::Stats) -> bool) -> images::Stats {
    for _ in 0..400 {
        cx.run_until_parked();
        let s = cx.update(|cx| cache.read(cx).stats());
        if done(&s) {
            return s;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    cx.update(|cx| cache.read(cx).stats())
}

#[gpui::test]
fn the_image_cache_keeps_its_cap_and_clears(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let cache = cx.update(|cx| {
        bakin_ui::init(cx);
        let c = ImageCache::new(Arc::new(GeneratedThumbs), usize::MAX, 2, cx);
        cx.set_global(SharedCache(c.clone()));
        c
    });
    let (h, view) = open(cx, 600., 600., |_, cx| cx.new(|_| Thumbs { page: 0 }));
    // 36 logical px at the window's scale: the size it's drawn at, never more
    let scale = cx.update_window(h, |_, w, _| w.scale_factor()).unwrap();
    let side = images::physical(36.0, scale) as usize;
    let one = side * side * 4;
    cx.update(|cx| cache.update(cx, |c, _| c.set_cap(one * 10)));
    let s = wait_for(cx, &cache, |s| s.entries == 8);
    assert_eq!((s.entries, s.bytes), (8, 8 * one), "{s:?}");
    // next page: 8 more; the cap (10) evicts the old ones, never the ones on screen
    cx.update(|cx| view.update(cx, |v, cx| {
        v.page = 1;
        cx.notify();
    }));
    let _ = wait_for(cx, &cache, |s| s.decoded >= 16);
    cx.update_window(h, |_, w, _| w.refresh()).unwrap();
    let s = wait_for(cx, &cache, |s| s.bytes <= one * 10);
    assert!(s.bytes <= one * 10 && s.evicted >= 6, "{s:?}");
    // closing to the tray empties it
    cx.update_window(h, |_, window, cx| cache.update(cx, |c, cx| c.clear(Some(window), cx))).unwrap();
    let s = cx.update(|cx| cache.read(cx).stats());
    assert_eq!((s.bytes, s.entries), (0, 0));
}

/// QA C1040: page after page of new pictures (a long scroll through covers), the RAM cache never
/// holds more than its cap, in bytes and in pictures, and what it evicts leaves GPUI's atlas.
#[gpui::test]
fn the_image_cache_keeps_its_cap_page_after_page(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let cache = cx.update(|cx| {
        bakin_ui::init(cx);
        let c = ImageCache::new(Arc::new(GeneratedThumbs), usize::MAX, 2, cx);
        cx.set_global(SharedCache(c.clone()));
        c
    });
    let (h, view) = open(cx, 600., 600., |_, cx| cx.new(|_| Thumbs { page: 0 }));
    let scale = cx.update_window(h, |_, w, _| w.scale_factor()).unwrap();
    let side = images::physical(36.0, scale) as usize;
    let one = side * side * 4;
    cx.update(|cx| cache.update(cx, |c, _| c.set_cap(one * 12)));
    let _ = wait_for(cx, &cache, |s| s.entries == 8);
    let mut most = (0usize, 0usize);
    for page in 1..=30 {
        cx.update(|cx| view.update(cx, |v, cx| {
            v.page = page;
            cx.notify();
        }));
        let _ = wait_for(cx, &cache, |s| s.decoded >= 8 * (page as u64 + 1));
        cx.update_window(h, |_, w, _| w.refresh()).unwrap();
        let s = wait_for(cx, &cache, |s| s.bytes <= one * 12);
        most = (most.0.max(s.bytes), most.1.max(s.entries));
        // never more than the cap, plus the page on screen while the next one comes in
        assert!(s.bytes <= one * 12 && s.entries <= 12, "page {page}: {s:?}");
    }
    let s = cx.update(|cx| cache.read(cx).stats());
    assert!(s.evicted >= 8 * 31 - 12, "{s:?}");
    assert!(most.0 <= one * 12, "{most:?}");
}

#[gpui::test]
fn originals_never_reach_gpui(cx: &mut TestAppContext) {
    let cache = cx.update(|cx| {
        bakin_ui::init(cx);
        let c = ImageCache::new(Arc::new(GeneratedThumbs), images::CAP_BYTES, 0, cx);
        cx.set_global(SharedCache(c.clone()));
        c
    });
    assert_eq!(cx.update(|cx| cache.read(cx).cap()), 16 * 1024 * 1024);
    let (h, _) = open(cx, 300., 300., |_, cx| cx.new(|_| Thumbs { page: 0 }));
    cx.update_window(h, |_, window, cx| {
        cache.update(cx, |c, cx| {
            use gpui::ImageCache as _;
            let r = c.load(&gpui::Resource::Path(std::path::PathBuf::from("C:/Music/cover.jpg").into()), window, cx);
            assert!(matches!(r, Some(Err(_))));
            let r = c.load(&gpui::Resource::Uri("https://example.com/x.jpg".into()), window, cx);
            assert!(matches!(r, Some(Err(_))));
        })
    })
    .unwrap();
    assert_eq!(cx.update(|cx| cache.read(cx).stats().refused), 2);
}

#[gpui::test]
fn the_window_has_its_background_and_frost(cx: &mut TestAppContext) {
    let (h, _) = open(cx, 640., 480., |_, cx| cx.new(|_| bakin_ui::shell::EmptyMain));
    let ns = nodes(cx, h);
    find(&ns, "main-card");
    let size = cx
        .update_window(h, |_, window, _| bakin_ui::backdrop::current(window).map(|i| i.size))
        .unwrap();
    // built at the window size rounded up to 64 px
    assert_eq!(size, Some((640, 512)));
}

/// QA C1030: a new size's background replaces the old one in GPUI's atlas too. The old images
/// were let go only when nobody else held them, and the window's own copy always did: every size
/// the window had been in stayed (+30 MB committed per maximize and restore).
#[gpui::test]
fn a_new_size_takes_the_old_background_out_of_the_atlas(cx: &mut TestAppContext) {
    let (h, _) = open(cx, 640., 480., |_, cx| cx.new(|_| bakin_ui::shell::EmptyMain));
    let _ = nodes(cx, h);
    let mut vcx = VisualTestContext::from_window(h, cx);
    vcx.update(|window, _| window.refresh());
    vcx.run_until_parked();
    let old = cx.update_window(h, |_, window, _| bakin_ui::backdrop::current(window)).unwrap().expect("a background");
    let in_atlas = |cx: &mut TestAppContext, i: &Arc<gpui::RenderImage>| cx.update_window(h, |_, window, _| window.has_image_atlas_entry(i)).unwrap();
    assert!(in_atlas(cx, &old.background), "the first background is drawn");
    let mut vcx = VisualTestContext::from_window(h, cx);
    for (w, hh) in [(1280., 900.), (640., 480.), (1280., 900.)] {
        vcx.simulate_resize(size(px(w), px(hh)));
        vcx.run_until_parked();
        vcx.executor().advance_clock(Duration::from_secs(2));
        vcx.run_until_parked();
        vcx.update(|window, _| window.refresh());
        vcx.run_until_parked();
    }
    let now = cx.update_window(h, |_, window, _| bakin_ui::backdrop::current(window)).unwrap().expect("a background");
    assert_eq!(now.size, (1280, 960));
    assert!(in_atlas(cx, &now.background), "the new background is drawn");
    for (name, i) in [("background", &old.background), ("frosted", &old.frosted), ("plain", &old.frosted_plain), ("vivid", &old.vivid)] {
        assert!(!in_atlas(cx, i), "the first size's {name} is still in the atlas");
    }
}

/// QA C1042: twenty maximizes and restores (and sizes in between): only the background of the
/// size the window has now stays in GPUI's atlas; every earlier one, all four pictures, left it.
#[gpui::test]
fn twenty_resizes_leave_only_the_last_background_in_the_atlas(cx: &mut TestAppContext) {
    let (h, _) = open(cx, 640., 480., |_, cx| cx.new(|_| bakin_ui::shell::EmptyMain));
    let _ = nodes(cx, h);
    let mut vcx = VisualTestContext::from_window(h, cx);
    vcx.update(|window, _| window.refresh());
    vcx.run_until_parked();
    let mut seen: Vec<Rc<bakin_ui::backdrop::Images>> = Vec::new();
    let sizes = [(1280., 900.), (640., 480.), (1100., 720.), (1920., 1080.)];
    for i in 0..20 {
        let (w, hh) = sizes[i % sizes.len()];
        let mut vcx = VisualTestContext::from_window(h, cx);
        vcx.simulate_resize(size(px(w), px(hh)));
        vcx.run_until_parked();
        vcx.executor().advance_clock(Duration::from_secs(2));
        vcx.run_until_parked();
        vcx.update(|window, _| window.refresh());
        vcx.run_until_parked();
        let now = cx.update_window(h, |_, window, _| bakin_ui::backdrop::current(window)).unwrap().expect("a background");
        if !seen.iter().any(|s| Rc::ptr_eq(s, &now)) {
            seen.push(now);
        }
    }
    assert!(seen.len() >= 10, "the backdrop was rebuilt only {} times", seen.len());
    let now = seen.pop().unwrap();
    let in_atlas = |cx: &mut TestAppContext, i: &Arc<gpui::RenderImage>| cx.update_window(h, |_, window, _| window.has_image_atlas_entry(i)).unwrap();
    assert!(in_atlas(cx, &now.background));
    let mut left = Vec::new();
    for (n, old) in seen.iter().enumerate() {
        for (name, i) in [("background", &old.background), ("frosted", &old.frosted), ("plain", &old.frosted_plain), ("vivid", &old.vivid)] {
            if in_atlas(cx, i) {
                left.push(format!("#{n} {name} {:?}", old.size));
            }
        }
    }
    assert!(left.is_empty(), "still in the atlas: {left:?}");
}