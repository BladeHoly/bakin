//! QA C810 (B13 final pass): the colour filter's «Cualquiera» follows the interface's language.
//! Its own test binary: it switches the process-wide language, which would race other tests.

use std::sync::Arc;

use bakin_ui::bakin::gallery::BakinGallery;
use bakin_ui::images::{self, GeneratedThumbs, ImageCache, SharedCache};
use bakin_ui::registry::{self, Node};
use gpui::{point, px, size, AnyWindowHandle, AppContext, Bounds, Modifiers, TestAppContext, VisualTestContext};

fn nodes(cx: &mut TestAppContext, h: AnyWindowHandle) -> Vec<Node> {
    cx.run_until_parked();
    cx.update_window(h, |_, window, _| window.refresh()).unwrap();
    cx.run_until_parked();
    cx.update_window(h, |_, window, _| registry::snapshot(window)).unwrap()
}

#[gpui::test]
fn any_colour_speaks_english_when_bakin_does(cx: &mut TestAppContext) {
    bakin_core::i18n::set_lang(bakin_core::i18n::Lang::En);
    cx.update(|cx| {
        bakin_ui::init(cx);
        if cx.try_global::<SharedCache>().is_none() {
            let c = ImageCache::new(Arc::new(GeneratedThumbs), images::CAP_BYTES, 0, cx);
            cx.set_global(SharedCache(c));
        }
    });
    let h: AnyWindowHandle = cx.update(|cx| {
        let (w, hh) = bakin_ui::bakin::gallery::piece_size("color-dots");
        let bounds = Bounds { origin: point(px(0.), px(0.)), size: size(px(w), px(hh + 200.)) };
        cx.open_window(bakin_ui::window::options(bounds, "test"), |_, cx| cx.new(|_| BakinGallery::live("color-dots")))
            .expect("open window")
            .into()
    });
    // the piece starts with a colour picked: × clears it, then the chip opens the popover
    for id in ["color-clear", "color-chip"] {
        let at = nodes(cx, h).into_iter().find(|n| n.id.as_ref() == id).unwrap_or_else(|| panic!("no {id}")).bounds.center();
        let mut vcx = VisualTestContext::from_window(h, cx);
        vcx.simulate_click(at, Modifiers::default());
        vcx.run_until_parked();
    }
    let ns = nodes(cx, h);
    let any = ns.iter().find(|n| n.id.as_ref() == "color-any").unwrap_or_else(|| panic!("no color-any in {:?}", ns.iter().map(|n| n.id.to_string()).collect::<Vec<_>>()));
    assert_eq!(any.label.as_ref().map(|l| l.to_string()).as_deref(), Some("Any"));
    bakin_core::i18n::set_lang(bakin_core::i18n::Lang::Es);
}
