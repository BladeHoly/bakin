//! Layer 1 (PLAN-1.0 §8) for the rest of the kit: every sample of `kit_gallery` in a headless
//! window (no GPU, no real input): test ids, ≥ 24 px hit targets, tab stops, the keyboard, the
//! focus ring, Escape closing what floats. (GPUI's test text system makes every glyph one em wide:
//! sizes of text are layer 2's; the pixels are compared with the web in desktop/gui/reference.)

use std::sync::Arc;

use bakin_ui::components::{CheckState, Select};
use bakin_ui::images::{self, GeneratedThumbs, ImageCache, SharedCache};
use bakin_ui::kit_gallery::{self, Kit, Stage};
use bakin_ui::registry::{self, Node, Role};
use gpui::{point, px, size, AnyWindowHandle, AppContext, Bounds, Entity, Modifiers, TestAppContext, VisualTestContext};

fn stage(cx: &mut TestAppContext, name: &'static str) -> (AnyWindowHandle, Entity<Kit>) {
    cx.update(|cx| {
        bakin_ui::init(cx);
        if cx.try_global::<SharedCache>().is_none() {
            let c = ImageCache::new(Arc::new(GeneratedThumbs), images::CAP_BYTES, 0, cx);
            cx.set_global(SharedCache(c));
        }
    });
    let (w, h) = kit_gallery::sample_size(name);
    cx.update(|cx| {
        let bounds = Bounds { origin: point(px(0.), px(0.)), size: size(px(w), px(h)) };
        let mut options = bakin_ui::window::options(bounds, "test");
        options.window_min_size = None;
        let mut kit = None;
        let (handle, _) = gpui_kit::open_window(options, cx, |window, cx| {
            let s = cx.new(|cx| Stage::new(name, window, cx));
            kit = Some(s.read(cx).kit.clone());
            s
        })
        .expect("open window");
        (handle, kit.unwrap())
    })
}

/// The last frame's nodes, after everything settled and one more frame.
fn nodes(cx: &mut TestAppContext, h: AnyWindowHandle) -> Vec<Node> {
    cx.run_until_parked();
    cx.update_window(h, |_, window, _| window.refresh()).unwrap();
    cx.run_until_parked();
    cx.update_window(h, |_, window, _| registry::snapshot(window)).unwrap()
}

fn find(nodes: &[Node], id: &str) -> Node {
    nodes
        .iter()
        .find(|n| n.id.as_ref() == id)
        .unwrap_or_else(|| panic!("no node {id}: {:?}", nodes.iter().map(|n| n.id.to_string()).collect::<Vec<_>>()))
        .clone()
}

fn has(nodes: &[Node], id: &str) -> bool {
    nodes.iter().any(|n| n.id.as_ref() == id)
}

/// Keyboard focus on `id` (as the shots do: keyboard modality, then its own handle).
fn focus(cx: &mut TestAppContext, h: AnyWindowHandle, id: &'static str) {
    nodes(cx, h);
    let ok = cx.update_window(h, |_, window, cx| kit_gallery::apply(&kit_gallery::ShotState::Focus(id), window, cx)).unwrap();
    assert!(ok, "{id} has a focus handle");
    let ns = nodes(cx, h);
    assert!(find(&ns, id).focused, "{id} focused");
}

/// A key pressed and released (simulate_keystrokes only sends the down).
fn press(cx: &mut TestAppContext, h: AnyWindowHandle, key: &'static str) {
    let mut vcx = VisualTestContext::from_window(h, cx);
    let k = gpui::Keystroke::parse(key).unwrap();
    vcx.simulate_event(gpui::KeyDownEvent { keystroke: k.clone(), is_held: false, prefer_character_input: false });
    vcx.simulate_event(gpui::KeyUpEvent { keystroke: k });
    vcx.run_until_parked();
}

fn click(cx: &mut TestAppContext, h: AnyWindowHandle, id: &str) {
    let ns = nodes(cx, h);
    let at = find(&ns, id).bounds.center();
    let mut vcx = VisualTestContext::from_window(h, cx);
    vcx.simulate_click(at, Modifiers::default());
    vcx.run_until_parked();
}

fn kit<R>(cx: &mut TestAppContext, k: &Entity<Kit>, f: impl FnOnce(&Kit) -> R) -> R {
    cx.update(|cx| f(k.read(cx)))
}

#[gpui::test]
fn every_sample_has_ids_tab_stops_and_24_px_targets(cx: &mut TestAppContext) {
    for name in kit_gallery::NAMES {
        let (h, _) = stage(cx, name);
        let ns = nodes(cx, h);
        let mut ids = std::collections::HashSet::new();
        for n in &ns {
            assert!(!n.id.is_empty(), "{name}: a node without id");
            assert!(ids.insert(n.id.clone()), "{name}: duplicate test id {}", n.id);
            if n.role.interactive() {
                assert!(n.tab_index.is_some(), "{name}: {} has no tab index", n.id);
                let b = n.bounds.size;
                assert!(b.width >= px(24.) && b.height >= px(24.), "{name}: {} is {:?}: under --hit-min", n.id, b);
            }
            if n.role == Role::Option {
                assert!(n.bounds.size.height >= px(24.), "{name}: option {} under 24 px", n.id);
            }
        }
        // every state's target is drawn, with a focus handle when it's a focus shot
        for s in kit_gallery::states(name) {
            if let Some(t) = s.target() {
                let n = find(&ns, t);
                if matches!(s, kit_gallery::ShotState::Focus(_)) {
                    assert!(n.focus.is_some(), "{name}: {t} can't take focus");
                }
            }
        }
        cx.update_window(h, |_, window, _| window.remove_window()).unwrap();
    }
}

#[gpui::test]
fn the_select_opens_with_the_keyboard_moves_types_and_picks(cx: &mut TestAppContext) {
    let (h, k) = stage(cx, "select");
    // the open one (the sample starts it open): Escape closes it
    let ns = nodes(cx, h);
    assert!(has(&ns, &Select::list_id("select-period")));
    focus(cx, h, "select-period");
    press(cx, h, "escape");
    assert!(!has(&nodes(cx, h), &Select::list_id("select-period")), "Escape closed it");

    // the closed one: ↓ opens it on the first option, ↓ moves, Enter picks
    focus(cx, h, "select-quality");
    press(cx, h, "down");
    let ns = nodes(cx, h);
    assert!(has(&ns, &Select::option_id("select-quality", "best")));
    press(cx, h, "down");
    press(cx, h, "enter");
    assert_eq!(kit(cx, &k, |k| k.quality.clone()).as_deref(), Some("mp3"));
    assert!(!has(&nodes(cx, h), &Select::list_id("select-quality")), "picking closes it");
    assert!(find(&nodes(cx, h), "select-quality").focused, "focus stays on the button");

    // typing jumps to the option that starts with it; the disabled one is skipped by the arrows
    press(cx, h, "space");
    press(cx, h, "1");
    press(cx, h, "down");
    press(cx, h, "enter");
    assert_eq!(kit(cx, &k, |k| k.quality.clone()).as_deref(), Some("1080"), "4K is disabled");

    // a click on an option picks it; the disabled select doesn't open
    click(cx, h, "select-quality");
    click(cx, h, &Select::option_id("select-quality", "best"));
    assert_eq!(kit(cx, &k, |k| k.quality.clone()).as_deref(), Some("best"));
    click(cx, h, "select-off");
    assert!(!has(&nodes(cx, h), &Select::list_id("select-off")));
}

#[gpui::test]
fn the_slider_steps_with_the_keys(cx: &mut TestAppContext) {
    let (h, k) = stage(cx, "slider");
    focus(cx, h, "slider-volume");
    press(cx, h, "right");
    assert_eq!(kit(cx, &k, |k| k.volume), 81.);
    press(cx, h, "pagedown");
    assert_eq!(kit(cx, &k, |k| k.volume), 71.);
    press(cx, h, "end");
    assert_eq!(kit(cx, &k, |k| k.volume), 100.);
    press(cx, h, "home");
    assert_eq!(kit(cx, &k, |k| k.volume), 0.);
    // a click on the track jumps there (the middle of the seek bar: 500 of 1000)
    click(cx, h, "slider-seek");
    assert!((kit(cx, &k, |k| k.seek) - 500.).abs() <= 4., "{}", kit(cx, &k, |k| k.seek));
}

#[gpui::test]
fn space_toggles_a_switch_enter_does_not_and_the_row_toggles_anywhere(cx: &mut TestAppContext) {
    let (h, k) = stage(cx, "toggle");
    focus(cx, h, "toggle-off");
    press(cx, h, "space");
    assert!(kit(cx, &k, |k| k.toggles[0]));
    press(cx, h, "enter");
    assert!(kit(cx, &k, |k| k.toggles[0]), "Enter doesn't toggle a checkbox");
    click(cx, h, "row-notify-row");
    assert!(kit(cx, &k, |k| k.rows[1]));
    // the disabled one doesn't move
    click(cx, h, "toggle-disabled");
}

/// A press on `id` held while the window draws a frame, then released (a slow click: the user's).
fn slow_click(cx: &mut TestAppContext, h: AnyWindowHandle, id: &str) {
    let at = find(&nodes(cx, h), id).bounds.center();
    let mut vcx = VisualTestContext::from_window(h, cx);
    vcx.simulate_mouse_down(at, gpui::MouseButton::Left, Modifiers::default());
    vcx.run_until_parked();
    nodes(cx, h);
    let mut vcx = VisualTestContext::from_window(h, cx);
    vcx.simulate_mouse_up(at, gpui::MouseButton::Left, Modifiers::default());
    vcx.run_until_parked();
}

/// QA C960 (the user, α·6: «le doy click y se apaga instantáneo… a veces queda activo»): a click
/// on a settings row's switch changes it once and it stays changed, quick or slow, on the switch
/// or on the row's text, many times in a row.
#[gpui::test]
fn a_rows_switch_changes_once_per_click_quick_or_slow(cx: &mut TestAppContext) {
    let (h, k) = stage(cx, "toggle");
    let mut want = kit(cx, &k, |k| k.rows[1]);
    let mut changes = 0;
    for round in 0..4 {
        for (slow, target) in [(true, "row-notify"), (false, "row-notify"), (true, "row-notify-row"), (false, "row-notify-row")] {
            if slow {
                slow_click(cx, h, target);
            } else {
                click(cx, h, target);
            }
            want = !want;
            changes += 1;
            nodes(cx, h);
            assert_eq!(kit(cx, &k, |k| k.rows[1]), want, "round {round}: {} click on {target}", if slow { "slow" } else { "quick" });
            assert_eq!(kit(cx, &k, |k| k.row_changes), changes, "round {round}: one click, one change ({target}, slow {slow})");
        }
    }
    // the other row never moved
    assert!(kit(cx, &k, |k| k.rows[0]));
}

#[gpui::test]
fn a_check_with_some_goes_on_and_space_toggles(cx: &mut TestAppContext) {
    let (h, k) = stage(cx, "check");
    click(cx, h, "check-some");
    assert_eq!(kit(cx, &k, |k| k.checks[2]), CheckState::On);
    focus(cx, h, "check-on");
    press(cx, h, "space");
    assert_eq!(kit(cx, &k, |k| k.checks[1]), CheckState::Off);
    // 20 px box, 24 px to hit
    let n = find(&nodes(cx, h), "check-off");
    assert_eq!(n.bounds.size, size(px(24.), px(24.)));
}

#[gpui::test]
fn the_quantity_steps_types_and_stops_at_its_ends(cx: &mut TestAppContext) {
    let (h, k) = stage(cx, "quantity");
    focus(cx, h, "quantity-quality");
    press(cx, h, "up");
    assert_eq!(kit(cx, &k, |k| k.image_quality), 95.);
    press(cx, h, "end");
    assert_eq!(kit(cx, &k, |k| k.image_quality), 100.);
    press(cx, h, "up");
    assert_eq!(kit(cx, &k, |k| k.image_quality), 100.);
    click(cx, h, "quantity-quality-less");
    assert_eq!(kit(cx, &k, |k| k.image_quality), 95.);
    focus(cx, h, "quantity-quality");
    press(cx, h, "4");
    press(cx, h, "0");
    assert_eq!(kit(cx, &k, |k| k.image_quality), 40.);
    // Tab order: less, the number, more
    let ns = nodes(cx, h);
    let t = |id: &str| find(&ns, id).tab_index.unwrap();
    assert!(t("quantity-quality-less") < t("quantity-quality") && t("quantity-quality") < t("quantity-quality-more"));
}

#[gpui::test]
fn tabs_follow_the_arrows_and_take_focus_with_them(cx: &mut TestAppContext) {
    let (h, k) = stage(cx, "tabs");
    focus(cx, h, "tabs-music");
    press(cx, h, "right");
    assert_eq!(kit(cx, &k, |k| k.tab.to_string()), "images");
    assert!(find(&nodes(cx, h), "tabs-images").focused);
    press(cx, h, "end");
    assert_eq!(kit(cx, &k, |k| k.tab.to_string()), "downloads");
    press(cx, h, "right");
    assert_eq!(kit(cx, &k, |k| k.tab.to_string()), "general", "wraps around");
}

#[gpui::test]
fn the_search_moves_picks_and_escape_closes_its_results(cx: &mut TestAppContext) {
    let (h, k) = stage(cx, "search");
    assert!(has(&nodes(cx, h), "search-go-result-2"));
    focus(cx, h, "search-go");
    press(cx, h, "down");
    press(cx, h, "down");
    assert_eq!(kit(cx, &k, |k| k.search_selected), 2);
    press(cx, h, "up");
    assert_eq!(kit(cx, &k, |k| k.search_selected), 1);
    press(cx, h, "escape");
    assert!(!kit(cx, &k, |k| k.search_open));
    assert!(!has(&nodes(cx, h), "search-go-results"));
    cx.update(|cx| k.update(cx, |k, cx| {
        k.search_open = true;
        cx.notify();
    }));
    focus(cx, h, "search-go");
    press(cx, h, "enter");
    assert_eq!(kit(cx, &k, |k| (k.search_open, k.clicks)), (false, 1));
}

#[gpui::test]
fn the_popover_takes_focus_and_closes_on_escape_or_a_click_outside(cx: &mut TestAppContext) {
    let (h, k) = stage(cx, "popover");
    let ns = nodes(cx, h);
    assert!(find(&ns, "popover").bounds.size.width > px(0.));
    // centered under its chip
    let (p, c) = (find(&ns, "popover").bounds, find(&ns, "popover-open").bounds);
    assert!((p.center().x - c.center().x).abs() <= px(1.), "{p:?} {c:?}");
    assert!(p.origin.y >= c.origin.y + c.size.height + px(7.));
    press(cx, h, "escape");
    assert!(!kit(cx, &k, |k| k.popover_open), "Escape closed it");
    click(cx, h, "popover-open");
    assert!(kit(cx, &k, |k| k.popover_open));
    let mut vcx = VisualTestContext::from_window(h, cx);
    vcx.simulate_click(point(px(4.), px(200.)), Modifiers::default());
    vcx.run_until_parked();
    assert!(!kit(cx, &k, |k| k.popover_open), "a click outside closed it");
}

#[gpui::test]
fn the_focus_ring_shows_for_the_keyboard_only(cx: &mut TestAppContext) {
    let (h, _) = stage(cx, "actionbar");
    focus(cx, h, "sel-done");
    let ring = cx.update_window(h, |_, window, _| window.last_input_was_keyboard()).unwrap();
    assert!(ring, "keyboard focus: the ring shows");
    // a click moves focus and the ring goes (mouse modality)
    click(cx, h, "sel-tag");
    let ring = cx.update_window(h, |_, window, _| window.last_input_was_keyboard()).unwrap();
    assert!(!ring);
}

#[gpui::test]
fn the_scroll_area_has_its_bar_in_its_own_column(cx: &mut TestAppContext) {
    let (h, _) = stage(cx, "scrollbar");
    let ns = nodes(cx, h);
    let content = find(&ns, "scroll-songs").bounds;
    let bar = find(&ns, "scroll-songs-bar").bounds;
    assert!(bar.origin.x >= content.origin.x + content.size.width, "the bar doesn't sit over the list");
    assert_eq!(bar.size.width, px(11.), "Chromium's thin bar");
}
