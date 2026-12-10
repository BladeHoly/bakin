//! Layer 1: Enter and Space fire a control **exactly once** (QA C180).
//!
//! The native smoke reported «Enter: Clics: 2» after the kit landed. The cause was the smoke, not
//! the button: it Tab-bed at most 20 times to come back to «Agregar una carpeta…», the gallery now
//! has far more stops than that, and Enter landed on another control (so the count stayed at 2).
//! GPUI clicks a focused element on the key *up* of Enter/Space; a piece that also handled the key
//! *down* would fire twice (the old placeholder Toggle did). These tests press keys the way the
//! probe does (`dispatch_keystroke` + its `KeyUp`) and count.

use std::sync::Arc;

use bakin_ui::bakin::gallery::{BakinGallery, PIECES};
use bakin_ui::gallery::Gallery;
use bakin_ui::images::{self, GeneratedThumbs, ImageCache, SharedCache};
use bakin_ui::registry::{self, Node, Role};
use bakin_ui::shell::Frame;
use gpui::{point, px, size, AnyWindowHandle, AppContext, Bounds, Entity, KeyUpEvent, Keystroke, PlatformInput, TestAppContext};

fn setup(cx: &mut TestAppContext) {
    cx.update(|cx| {
        bakin_ui::init(cx);
        if cx.try_global::<SharedCache>().is_none() {
            let c = ImageCache::new(Arc::new(GeneratedThumbs), images::CAP_BYTES, 0, cx);
            cx.set_global(SharedCache(c));
        }
    });
}

fn nodes(cx: &mut TestAppContext, h: AnyWindowHandle) -> Vec<Node> {
    cx.run_until_parked();
    cx.update_window(h, |_, window, _| window.refresh()).unwrap();
    cx.run_until_parked();
    cx.update_window(h, |_, window, _| registry::snapshot(window)).unwrap()
}

/// Focuses the node with this id inside the window (its own focus handle; nothing of the system's).
fn focus(cx: &mut TestAppContext, h: AnyWindowHandle, id: &str) -> bool {
    let Some(f) = nodes(cx, h).into_iter().find(|n| n.id.as_ref() == id).and_then(|n| n.focus) else { return false };
    cx.update_window(h, |_, window, cx| window.focus(&f, cx)).unwrap();
    cx.run_until_parked();
    true
}

/// A key the way the probe's `/keys` sends it: down (with GPUI's own handling) and up.
fn press(cx: &mut TestAppContext, h: AnyWindowHandle, key: &'static str) {
    let ks = Keystroke::parse(key).unwrap();
    cx.update_window(h, |_, window, cx| {
        window.dispatch_keystroke(ks.clone(), cx);
        window.dispatch_event(PlatformInput::KeyUp(KeyUpEvent { keystroke: ks }), cx);
    })
    .unwrap();
    cx.run_until_parked();
}

#[gpui::test]
fn enter_and_space_click_a_button_once_each(cx: &mut TestAppContext) {
    setup(cx);
    let (h, g) = cx.update(|cx| {
        let bounds = Bounds { origin: point(px(0.), px(0.)), size: size(px(900.), px(900.)) };
        let mut view = None;
        let (handle, _) = gpui_kit::open_window(bakin_ui::window::options(bounds, "test"), cx, |window, cx| {
            let v: Entity<Gallery> = cx.new(|cx| Gallery::new(window, cx));
            view = Some(v.clone());
            cx.new(|_| Frame::new("test", v))
        })
        .expect("open window");
        (handle, view.unwrap())
    });
    assert!(focus(cx, h, "btn-add-folder"));
    for (key, want) in [("enter", 1), ("space", 2), ("enter", 3)] {
        press(cx, h, key);
        assert_eq!(cx.update(|cx| g.read(cx).clicks), want, "after {key}");
    }
    // a chip too: Enter picks it once (the filter moves, nothing else)
    assert!(focus(cx, h, "chip-2"));
    press(cx, h, "enter");
    assert_eq!(cx.update(|cx| g.read(cx).filter), 2);
    assert_eq!(cx.update(|cx| g.read(cx).clicks), 3);
}

/// Every stop of every Bakin piece: one key never does two things. (What a piece does is logged
/// once per action in `BakinGallery::log`.)
#[gpui::test]
fn no_piece_fires_twice_on_one_key(cx: &mut TestAppContext) {
    setup(cx);
    for name in PIECES.iter().chain(bakin_ui::bakin::gallery_more::MORE.iter()) {
        let name = name.to_string();
        let (h, g) = cx.update(|cx| {
            let (w, ht) = bakin_ui::bakin::gallery::piece_size(&name);
            let bounds = Bounds { origin: point(px(0.), px(0.)), size: size(px(w), px(ht + 200.)) };
            let mut view = None;
            let handle = cx
                .open_window(bakin_ui::window::options(bounds, "test"), |_, cx| {
                    let v = cx.new(|_| BakinGallery::live(&name));
                    view = Some(v.clone());
                    v
                })
                .expect("open window");
            (AnyWindowHandle::from(handle), view.unwrap())
        });
        let stops: Vec<String> = nodes(cx, h).into_iter().filter(|n| n.role.interactive() && n.focus.is_some()).map(|n| n.id.to_string()).collect();
        if stops.is_empty() {
            continue; // only shows something (the cover stand-in)
        }
        for id in stops {
            for key in ["enter", "space"] {
                if !focus(cx, h, &id) {
                    continue; // gone after an earlier key (a menu closed)
                }
                let before = cx.update(|cx| g.read(cx).log.len());
                press(cx, h, key);
                let after = cx.update(|cx| g.read(cx).log.clone());
                assert!(after.len() - before <= 1, "{name}: {key} on {id} fired {}: {:?}", after.len() - before, &after[before..]);
            }
        }
        cx.update_window(h, |_, window, _| window.remove_window()).unwrap();
    }
}

/// A checkbox and a switch: Space toggles once, Enter doesn't (as `<input type=checkbox>`).
#[gpui::test]
fn space_toggles_a_check_once_and_enter_does_not(cx: &mut TestAppContext) {
    setup(cx);
    let (h, g) = cx.update(|cx| {
        let bounds = Bounds { origin: point(px(0.), px(0.)), size: size(px(1180.), px(400.)) };
        let mut view = None;
        let handle = cx
            .open_window(bakin_ui::window::options(bounds, "test"), |_, cx| {
                let v = cx.new(|_| {
                    let mut g = BakinGallery::live("list-header");
                    g.selecting = true;
                    g
                });
                view = Some(v.clone());
                v
            })
            .expect("open window");
        (AnyWindowHandle::from(handle), view.unwrap())
    });
    let all = nodes(cx, h).into_iter().find(|n| n.id.as_ref() == "head-all").expect("select-all");
    assert_eq!(all.role, Role::Check, "the select-all tick is the kit's Check");
    assert!(focus(cx, h, "head-all"));
    press(cx, h, "enter");
    assert_eq!(cx.update(|cx| g.read(cx).selected.len()), 0, "Enter doesn't tick");
    press(cx, h, "space");
    assert_eq!(cx.update(|cx| g.read(cx).selected.len()), 6, "Space ticks all, once");
    press(cx, h, "space");
    assert_eq!(cx.update(|cx| g.read(cx).selected.len()), 0, "and again unticks");
}
