//! Layer 1 for the second batch of Bakin's pieces (QA C184): the viewer, Wallhaven's grid, the
//! queue, the downloads' ring and banner, the catalogue, Spotify, Convertir's drop zone, the
//! covers, «Ver el registro», the password field and the toasts. Headless window, no real input.

use std::sync::Arc;

use bakin_ui::bakin::gallery::BakinGallery;
use bakin_ui::bakin::gallery_more::MORE;
use bakin_ui::images::{self, GeneratedThumbs, ImageCache, SharedCache};
use bakin_ui::registry::{self, Node};
use bakin_ui::shell::Frame;
use gpui::{point, px, size, AnyWindowHandle, AppContext, Bounds, Entity, KeyUpEvent, Keystroke, Modifiers, PlatformInput, TestAppContext, VisualTestContext};

fn piece(cx: &mut TestAppContext, name: &str, preview: bool) -> (AnyWindowHandle, Entity<BakinGallery>) {
    cx.update(|cx| {
        bakin_ui::init(cx);
        if cx.try_global::<SharedCache>().is_none() {
            let c = ImageCache::new(Arc::new(GeneratedThumbs), images::CAP_BYTES, 0, cx);
            cx.set_global(SharedCache(c));
        }
    });
    let name = name.to_string();
    cx.update(|cx| {
        let (w, h) = bakin_ui::bakin::gallery::piece_size(&name);
        let bounds = Bounds { origin: point(px(0.), px(0.)), size: size(px(w), px(h + 200.)) };
        let mut view = None;
        // inside the Frame (gpui-kit's Root): the password field is a gpui-kit Input
        let (handle, _) = gpui_kit::open_window(bakin_ui::window::options(bounds, "test"), cx, |_, cx| {
            let v = cx.new(|_| if preview { BakinGallery::new(Some(name.clone().into())) } else { BakinGallery::live(&name) });
            view = Some(v.clone());
            cx.new(|_| Frame::new("test", v))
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

fn find(ns: &[Node], id: &str) -> Node {
    ns.iter().find(|n| n.id.as_ref() == id).unwrap_or_else(|| panic!("no {id} in {:?}", ns.iter().map(|n| n.id.to_string()).collect::<Vec<_>>())).clone()
}

fn click(cx: &mut TestAppContext, h: AnyWindowHandle, id: &str) {
    let at = find(&nodes(cx, h), id).bounds.center();
    let mut vcx = VisualTestContext::from_window(h, cx);
    vcx.simulate_click(at, Modifiers::default());
    vcx.run_until_parked();
}

fn focus(cx: &mut TestAppContext, h: AnyWindowHandle, id: &str) {
    let f = find(&nodes(cx, h), id).focus.expect("a tab stop");
    cx.update_window(h, |_, window, cx| window.focus(&f, cx)).unwrap();
    cx.run_until_parked();
}

fn press(cx: &mut TestAppContext, h: AnyWindowHandle, key: &'static str) {
    let ks = Keystroke::parse(key).unwrap();
    cx.update_window(h, |_, window, cx| {
        window.dispatch_keystroke(ks.clone(), cx);
        window.dispatch_event(PlatformInput::KeyUp(KeyUpEvent { keystroke: ks }), cx);
    })
    .unwrap();
    cx.run_until_parked();
}

fn read<T>(cx: &mut TestAppContext, g: &Entity<BakinGallery>, f: impl FnOnce(&BakinGallery) -> T) -> T {
    cx.update(|cx| f(g.read(cx)))
}

#[gpui::test]
fn every_new_piece_has_ids_tab_stops_24_px_and_a_pointer(cx: &mut TestAppContext) {
    for name in MORE {
        for preview in [false, true] {
            let (h, _) = piece(cx, name, preview);
            let ns = nodes(cx, h);
            let mut ids = std::collections::HashSet::new();
            for n in ns.iter().filter(|n| n.role.interactive() && n.visible) {
                assert!(ids.insert(n.id.clone()), "{name}: duplicate {}", n.id);
                assert!(n.tab_index.is_some(), "{name}: {} has no tab index", n.id);
                let b = n.bounds.size;
                assert!(b.width >= px(23.9) && b.height >= px(23.9), "{name}: {} is {b:?}", n.id);
                assert!(!n.enabled || n.cursor.is_some(), "{name}: {} has no pointer", n.id);
            }
            cx.update_window(h, |_, w, _| w.remove_window()).unwrap();
        }
    }
}

#[gpui::test]
fn the_viewer_steps_with_the_arrows_toggles_details_and_favourite(cx: &mut TestAppContext) {
    let (h, g) = piece(cx, "viewer", false);
    focus(cx, h, "viewer-fav");
    press(cx, h, "right");
    assert_eq!(read(cx, &g, |g| g.more.viewer_index), 3);
    press(cx, h, "left");
    press(cx, h, "left");
    assert_eq!(read(cx, &g, |g| g.more.viewer_index), 1);
    press(cx, h, "i");
    assert!(read(cx, &g, |g| g.more.viewer_details));
    assert!(nodes(cx, h).iter().any(|n| n.id.as_ref() == "viewer-open"), "the details panel shows its actions");
    click(cx, h, "viewer-fav");
    assert!(!read(cx, &g, |g| g.more.viewer_fav));
    click(cx, h, "viewer-next");
    assert_eq!(read(cx, &g, |g| g.more.viewer_index), 2);
    // at the first one there's no «Anterior»
    cx.update(|cx| g.update(cx, |g, cx| {
        g.more.viewer_index = 0;
        cx.notify();
    }));
    assert!(!nodes(cx, h).iter().any(|n| n.id.as_ref() == "viewer-prev"));
}

#[gpui::test]
fn wallhaven_tiles_pick_zoom_and_one_you_have_can_be_picked_again(cx: &mut TestAppContext) {
    let (h, g) = piece(cx, "wallhaven-grid", false);
    click(cx, h, "wh-2");
    assert!(read(cx, &g, |g| g.more.wh_picked[2]));
    focus(cx, h, "wh-0");
    press(cx, h, "space");
    assert!(read(cx, &g, |g| g.more.wh_picked[0]), "Space picks it too");
    click(cx, h, "wh-4");
    // already yours: another size, or the same one replaced after asking (fondos rule 2, QA C281)
    assert!(read(cx, &g, |g| g.more.wh_picked[4]), "one you have can still be picked");
    focus(cx, h, "wh-4-zoom");
    press(cx, h, "enter");
    assert_eq!(read(cx, &g, |g| g.log.last().cloned()), Some("wh zoom 4".into()));
    // rows: every tile 112 tall, rows fill the width but the last
    let ns = nodes(cx, h);
    let tiles: Vec<&Node> = ns.iter().filter(|n| n.id.starts_with("wh-") && !n.id.ends_with("-zoom")).collect();
    assert_eq!(tiles.len(), 9);
    assert!(tiles.iter().all(|t| (f32::from(t.bounds.size.height) - 112.0).abs() < 0.5));
}

#[gpui::test]
fn the_queue_moves_with_alt_arrows_and_drops_out_with_delete(cx: &mut TestAppContext) {
    let (h, g) = piece(cx, "queue", false);
    focus(cx, h, "queue-3");
    press(cx, h, "alt-up");
    assert_eq!(read(cx, &g, |g| g.more.queue.clone()), vec![0, 1, 3, 2, 4, 5]);
    // the playing song stays first
    focus(cx, h, "queue-1");
    press(cx, h, "alt-up");
    assert_eq!(read(cx, &g, |g| g.more.queue[0]), 0);
    focus(cx, h, "queue-5");
    press(cx, h, "delete");
    assert_eq!(read(cx, &g, |g| g.more.queue.len()), 5);
    // the rows you can drag show the pointing hand too (QA C1003: GPUI on Windows draws the open
    // hand as the arrow)
    let ns = nodes(cx, h);
    assert_eq!(find(&ns, "queue-2").cursor, Some(gpui::CursorStyle::PointingHand));
    assert_eq!(find(&ns, "queue-0").cursor, Some(gpui::CursorStyle::PointingHand));
}

#[gpui::test]
fn ring_banner_catalog_and_drop_zone_answer(cx: &mut TestAppContext) {
    let (h, g) = piece(cx, "progress-ring", false);
    click(cx, h, "ring");
    assert_eq!(read(cx, &g, |g| g.log.last().cloned()), Some("ring open".into()));

    let (h, g) = piece(cx, "pause-banner", false);
    let ns = nodes(cx, h);
    assert!(!ns.iter().any(|n| n.id.as_ref() == "banner-wait-go"), "a 429 offers no «Seguir ahora»");
    click(cx, h, "banner-user-go");
    assert_eq!(read(cx, &g, |g| g.log.last().cloned()), Some("banner resume".into()));

    let (h, g) = piece(cx, "catalog", false);
    click(cx, h, "cat-1"); // a click anywhere on the row ticks it (it's a <label>)
    assert!(read(cx, &g, |g| g.more.cat_ticked[1]));
    focus(cx, h, "cat-0-check");
    press(cx, h, "space");
    assert!(read(cx, &g, |g| g.more.cat_ticked[0]));
    click(cx, h, "cat-2"); // not available: nothing
    assert!(!read(cx, &g, |g| g.more.cat_ticked[2]));
    click(cx, h, "cat-tile-1");
    assert_eq!(read(cx, &g, |g| g.log.last().cloned()), Some("cat open 1".into()));

    let (h, g) = piece(cx, "drop-zone", false);
    focus(cx, h, "drop-add");
    press(cx, h, "enter");
    assert_eq!(read(cx, &g, |g| g.log.last().cloned()), Some("drop add".into()));
}

#[gpui::test]
fn spotify_picks_another_match_with_otro(cx: &mut TestAppContext) {
    let (h, g) = piece(cx, "spotify-row", false);
    click(cx, h, "sp-0-other");
    click(cx, h, &bakin_ui::components::Select::option_id("sp-0-other", "2"));
    assert_eq!(read(cx, &g, |g| (g.more.sp_pick, g.more.sp_ticked[0])), (Some(2), true));
    let ns = nodes(cx, h);
    assert!(!find(&ns, "sp-2-check").enabled, "nothing to tick while it looks");
}

#[gpui::test]
fn the_log_opens_and_closes_with_enter(cx: &mut TestAppContext) {
    let (h, g) = piece(cx, "disclosure", false);
    assert!(!nodes(cx, h).iter().any(|n| n.id.as_ref() == "log"));
    focus(cx, h, "activity-summary");
    press(cx, h, "enter");
    assert!(read(cx, &g, |g| g.more.log_open));
    assert!(nodes(cx, h).iter().any(|n| n.id.as_ref() == "log"));
    press(cx, h, "space");
    assert!(!read(cx, &g, |g| g.more.log_open));
}

#[gpui::test]
fn the_key_is_masked_until_the_eye_shows_it(cx: &mut TestAppContext) {
    let (h, g) = piece(cx, "password", false);
    let ns = nodes(cx, h);
    assert_eq!(find(&ns, "wh-key-reveal").label.as_deref(), Some("Mostrar la clave"));
    click(cx, h, "wh-key-reveal");
    assert!(read(cx, &g, |g| g.more.pw_revealed));
    assert_eq!(find(&nodes(cx, h), "wh-key-reveal").label.as_deref(), Some("Ocultar la clave"));
    assert_eq!(find(&nodes(cx, h), "wh-key").cursor, Some(gpui::CursorStyle::IBeam));
}

#[gpui::test]
fn a_toast_with_the_same_key_updates_in_place(cx: &mut TestAppContext) {
    let (h, g) = piece(cx, "toasts", false);
    click(cx, h, "toast-key");
    click(cx, h, "toast-show");
    click(cx, h, "toast-key");
    let t = read(cx, &g, |g| g.more.toasts.items().to_vec());
    assert_eq!(t.len(), 2, "{t:?}");
    assert_eq!(t[0].text.as_ref(), "Listo: 3 fondos nuevos");
    assert_eq!(t[0].generation, 1);
    // its action runs and takes it away
    let id = t[0].id;
    click(cx, h, &format!("toast-{id}-action"));
    assert_eq!(read(cx, &g, |g| g.more.toasts.items().len()), 1);
    assert_eq!(read(cx, &g, |g| g.log.last().cloned()), Some("toast action Ver".into()));
}
