//! Every checkbox is the kit's `Check` (QA C181; the user's request, 2026-11-07: in the web app
//! today the rows' and tiles' ticks are Chromium's own checkboxes, because glass-midas' bundle
//! lacks `check.css`; the native app must never mix two looks).
//!
//! Two halves: (1) no source outside `components/check.rs` can draw or announce a checkbox (the
//! accessibility role, the «mixed» state, the tick or dash icons, a `check_box` helper); (2) in
//! both galleries every place that shows a tick — the select-all, each row's, each tile's, the kit
//! samples — is a node the kit's `Check` registered (`Role::Check`, or `Role::CheckMark` for the
//! look-only tick inside a row or tile).

use std::path::Path;
use std::sync::Arc;

use bakin_ui::bakin::gallery::BakinGallery;
use bakin_ui::gallery::Gallery;
use bakin_ui::images::{self, GeneratedThumbs, ImageCache, SharedCache};
use bakin_ui::registry::{self, tests_support::rust_files, Node, Role};
use bakin_ui::shell::Frame;
use gpui::{point, px, size, AnyWindowHandle, AppContext, Bounds, Entity, TestAppContext};

/// What only `components/check.rs` may write. Each exception says why it isn't a checkbox.
const FORBIDDEN: &[&str] = &["Role::CheckBox", "Toggled::Mixed", "Role::Check)", "Role::Check,", "Role::CheckMark", "IconKind::Check", "IconKind::Dash", "icons::CHECK", "icons::DASH", "fn check_box"];
const EXCEPTIONS: &[(&str, &str)] = &[
    // the icon set itself
    ("components/icon.rs", "IconKind::Check"),
    ("components/icon.rs", "IconKind::Dash"),
    // the ✓ beside a select's chosen option (`gm-select` option[aria-selected]), not a box
    ("components/select.rs", "IconKind::Check"),
    // the enum and its «interactive» list
    ("registry.rs", "Role::CheckMark"),
];

#[test]
fn no_source_draws_a_checkbox_but_the_kit() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut bad = Vec::new();
    for f in rust_files(&src) {
        let rel = f.strip_prefix(&src).unwrap().to_string_lossy().replace('\\', "/");
        if rel == "components/check.rs" {
            continue;
        }
        let text = std::fs::read_to_string(&f).unwrap();
        for pat in FORBIDDEN {
            if text.contains(pat) && !EXCEPTIONS.iter().any(|(p, what)| *p == rel && what == pat) {
                bad.push(format!("{rel}: {pat}"));
            }
        }
    }
    assert!(bad.is_empty(), "a checkbox that isn't components::Check: {bad:?}");
}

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

fn is_kit_check(n: &Node) -> bool {
    matches!(n.role, Role::Check | Role::CheckMark)
}

#[gpui::test]
fn every_tick_in_the_galleries_is_the_kits_check(cx: &mut TestAppContext) {
    setup(cx);
    // Bakin's pieces, in the comparison state (selecting: every row and tile shows its tick)
    let h = cx.update(|cx| {
        let bounds = Bounds { origin: point(px(0.), px(0.)), size: size(px(1280.), px(6000.)) };
        let handle = cx.open_window(bakin_ui::window::options(bounds, "test"), |_, cx| {
            cx.new(|_| {
                let mut g = BakinGallery::new(None);
                g.selecting = true;
                g.photo_selecting = true;
                g
            })
        });
        AnyWindowHandle::from(handle.expect("open window"))
    });
    let ns = nodes(cx, h);
    let ticks: Vec<&Node> = ns.iter().filter(|n| is_kit_check(n)).collect();
    let mut want: Vec<String> = (1..=6).map(|i| format!("row-{i}-tick-mark")).collect();
    want.extend((0..4).map(|i| format!("tile-{i}-mark")));
    want.push("head-all".into());
    for id in &want {
        assert!(ticks.iter().any(|n| n.id.as_ref() == id.as_str()), "{id} isn't a kit Check (kit checks: {:?})", ticks.iter().map(|n| n.id.to_string()).collect::<Vec<_>>());
    }

    // the base + kit gallery
    let (h2, _g): (AnyWindowHandle, Entity<Gallery>) = cx.update(|cx| {
        let bounds = Bounds { origin: point(px(0.), px(0.)), size: size(px(1100.), px(4000.)) };
        let mut view = None;
        let (handle, _) = gpui_kit::open_window(bakin_ui::window::options(bounds, "test"), cx, |window, cx| {
            let v = cx.new(|cx| Gallery::new(window, cx));
            view = Some(v.clone());
            cx.new(|_| Frame::new("test", v))
        })
        .expect("open window");
        (handle, view.unwrap())
    });
    let ns = nodes(cx, h2);
    assert!(ns.iter().filter(|n| is_kit_check(n)).count() >= 2, "the kit gallery shows its Check samples");
}
