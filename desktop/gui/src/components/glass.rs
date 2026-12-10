//! glass-midas' glass, layer by layer, for every glass element of the kit (B13 (e),
//! docs/research/2026-11-13-b13-glass.md). One place decides what a surface, a floating panel, the
//! segmented control or a toast draws, so they all follow Apariencia the same way:
//!
//! * the **tier** (`@glass-midas/core` `detectTier` + `glassOptions`): `Refract` is what WebView2
//!   (Chromium) gives every glass element; a *lite* one (`variant="lite"`, dialogs) steps down to
//!   `Blur`; `Solid` has no backdrop effect at all («Sobrio», game mode);
//! * the **frost**: the window's pre-blurred background under the element ([`backdrop`]); none
//!   for `Solid`;
//! * the **tint** (`--gm-frost-tint`, or `--gm-tint-solid`) and the **rim** (`--gm-rim`);
//! * the **rim light** of the refraction tier (`core/displacement.js`): a hairline peaking 1.25 px
//!   inside the edge, as bright as (n·L)² for a light at −60°, drawn in white at the specular
//!   opacity (0.2). That's what makes the edge of glass-midas' glass catch the light (brightest at
//!   the top-right and bottom-left corners). Drawn as four tiny corner tiles (cached per radius and
//!   scale) and straight 1-device-pixel rows: no shader, nothing rebuilt while a surface moves.
//!
//! What GPUI can't do (no custom shaders, PLAN-1.0 «Glass = pre-blurred background»): the bezel's
//! bend (`feDisplacementMap`) and the saturated copy of the bent backdrop under the rim. See the
//! research note for how much each one shows.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

use gpui::{canvas, div, point, prelude::*, px, size, AnyElement, App, Bounds, Corners, Pixels, RenderImage, Window};

use super::RIM;
use crate::look::Glass;
use crate::{backdrop, color, tokens};

/// glass-midas' tiers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tier {
    Refract,
    Blur,
    Solid,
}

/// The tier a glass element draws with now: Apariencia's glass (game mode is already Sobrio in
/// the look in effect); without a look (galleries, the kit's comparisons) glass-midas' own default
/// in WebView2: refraction, or blur for a lite element.
pub fn tier(lite: bool, cx: &App) -> Tier {
    tier_for(crate::look::current(cx).map(|l| l.glass), lite)
}

/// [`tier`] for a look's glass (None: no look).
pub fn tier_for(glass: Option<Glass>, lite: bool) -> Tier {
    match glass.unwrap_or(Glass::Refraction) {
        Glass::Solid => Tier::Solid,
        Glass::Frost => Tier::Blur,
        Glass::Refraction if lite => Tier::Blur,
        Glass::Refraction => Tier::Refract,
    }
}

/// Whether a floating panel (menu, popover, dialog) stands on the window's base colour: only when
/// the window is see-through (Cristal) and the panel has glass over it, since the native frost
/// can't blur the page under the panel (C772). Sobrio's panels never do: they keep glass-midas'
/// solid tint, 88 %, and never go fully opaque (the user's decision, 2026-12-07, QA C840).
pub fn panel_backed(cx: &App) -> bool {
    panel_backed_for(crate::look::current(cx).as_ref())
}

/// [`panel_backed`] for a look (None: no look, the kit's galleries).
pub fn panel_backed_for(look: Option<&crate::look::Look>) -> bool {
    look.is_some_and(|l| tier_for(Some(l.glass), false) != Tier::Solid && l.fill_alpha() < 1.0)
}

/// What a floating panel lets through, for the probe (`/state` › `panel`): its tint's alpha and
/// the alpha it ends up with (1 when it stands on the base colour).
#[cfg(feature = "probe")]
pub fn publish_panel(kind: &str, cx: &App) {
    let look = crate::look::current(cx);
    let tier = tier(false, cx);
    let tint = match (tier, look.as_ref()) {
        (Tier::Solid, _) => tokens::GM_TINT_SOLID,
        (_, Some(l)) => l.tint(),
        (_, None) => tokens::GM_FROST_TINT,
    };
    let tint_alpha = ((tint & 0xff) as f64 / 255.0 * 100.0).round() / 100.0;
    let backed = panel_backed_for(look.as_ref());
    crate::probe::publish(
        "panel",
        serde_json::json!({
            "kind": kind,
            "tier": format!("{tier:?}").to_lowercase(),
            // the tier the panel really draws with: a dialog is always lite (glass-midas'
            // `variant="lite"`, never refraction under a big dialog: QA C56)
            "drawn": format!("{:?}", self::tier(kind == "dialog", cx)).to_lowercase(),
            "glass": format!("{:?}", look.as_ref().map(|l| l.glass)).to_lowercase(),
            "tint_alpha": tint_alpha,
            "backed": backed,
            "alpha": if backed || tier != Tier::Solid { 1.0 } else { tint_alpha },
        }),
    );
}

/// `--gm-specular` (glass.js `specular ?? 0.2`): the rim light's white.
pub const SPECULAR: f32 = 0.2;
/// How much of the vivid (`saturate(4)`) frost the rim ring shows: the hairline's strength over
/// its two device rows on the top and bottom edges (0.4375 and 0.9375 × sin²60°), which is where a
/// panel's rim is long; measured against WebView2 in docs/research/2026-11-13-b13-glass.md.
pub const VIVID: f32 = 0.5;
/// The vivid ring's width: the hairline lives in the first 2.25 px.
pub const RING: f32 = 2.0;
/// glass.js `lightAngle ?? -60` (degrees; y grows down).
pub const LIGHT_ANGLE: f32 = -60.0;
/// glass.js `bezel ?? 20`: the default bezel (gm-surface, gm-search).
pub const BEZEL: f32 = 20.0;

/// The rim light's strength (0–1, before [`SPECULAR`]) at a point `inset` px inside the edge
/// whose outward normal is (nx, ny): `displacement.js` — `(1 − (inset − 1.25)²) · (n·L)²`.
pub fn rim_light(inset: f32, nx: f32, ny: f32) -> f32 {
    let line = 1.0 - (inset - 1.25) * (inset - 1.25);
    if line <= 0.0 {
        return 0.0;
    }
    let a = LIGHT_ANGLE.to_radians();
    let d = nx * a.cos() + ny * a.sin();
    line * d * d
}

/// The rim light of a `w`×`h` rounded rectangle (corner `radius`, `bezel`) at a point (x, y)
/// measured from its top-left corner: the exact geometry of `displacementMap` (true rounded
/// rectangle for the inset, normals of a rectangle rounded by at least the bezel).
pub fn rim_light_at(x: f32, y: f32, w: f32, h: f32, radius: f32, bezel: f32) -> f32 {
    let bezel = bezel.min(w / 2.0).min(h / 2.0).max(1.0);
    let r = radius.min(w / 2.0).min(h / 2.0);
    let rn = r.max(bezel).min(w / 2.0).min(h / 2.0);
    let (px_, py_) = (x - w / 2.0, y - h / 2.0);
    let (ax, ay) = (px_.abs(), py_.abs());
    let (qx, qy) = (ax - (w / 2.0 - r), ay - (h / 2.0 - r));
    let inset = r - qx.max(0.0).hypot(qy.max(0.0)) - qx.max(qy).min(0.0);
    if inset < 0.0 || inset >= bezel {
        return 0.0;
    }
    let (cx, cy) = (ax - (w / 2.0 - rn), ay - (h / 2.0 - rn));
    let (mut nx, mut ny) = (0.0, 0.0);
    if cx > 0.0 && cy > 0.0 {
        let len = cx.hypot(cy);
        nx = cx / len;
        ny = cy / len;
    } else if cx > cy {
        nx = 1.0;
    } else {
        ny = 1.0;
    }
    rim_light(inset, nx * px_.signum(), ny * py_.signum())
}

/// The corner radius and the size of the corner tiles of an element: (r, rn).
fn corner(w: f32, h: f32, radius: f32, bezel: f32) -> (f32, f32) {
    let bezel = bezel.min(w / 2.0).min(h / 2.0).max(1.0);
    let r = radius.min(w / 2.0).min(h / 2.0);
    (r, r.max(bezel).min(w / 2.0).min(h / 2.0))
}

thread_local! {
    /// Corner tiles: (r, rn in quarter px, scale in 1/100, corner 0–3) → white with the rim light
    /// as alpha. A handful of radii in a whole app; capped anyway.
    static TILES: RefCell<HashMap<(u32, u32, u32, u8), Arc<RenderImage>>> = RefCell::new(HashMap::new());
}
const TILES_MAX: usize = 96;

/// The tile of one corner (0 top-left, 1 top-right, 2 bottom-right, 3 bottom-left): `rn`×`rn`
/// logical px at `scale`, the rim light of a 2·rn square (whose corners are the element's).
fn tile(r: f32, rn: f32, scale: f32, which: u8) -> image::RgbaImage {
    let n = (rn * scale).ceil().max(1.0) as u32;
    let mut img = image::RgbaImage::new(n, n);
    let side = 2.0 * rn;
    for j in 0..n {
        for i in 0..n {
            // the pixel's centre in the tile, then in the 2·rn square
            let (tx, ty) = ((i as f32 + 0.5) / scale, (j as f32 + 0.5) / scale);
            let (x, y) = match which {
                0 => (tx, ty),
                1 => (rn + tx, ty),
                2 => (rn + tx, rn + ty),
                _ => (tx, rn + ty),
            };
            let a = (SPECULAR * rim_light_at(x, y, side, side, r, rn.max(1.0))).clamp(0.0, 1.0);
            img.put_pixel(i, j, image::Rgba([255, 255, 255, (a * 255.0).round() as u8]));
        }
    }
    img
}

/// Paints the refraction tier's rim light over an element at `bounds` (from a canvas over its tint).
pub fn paint_rim_light(bounds: Bounds<Pixels>, radius: f32, bezel: f32, window: &mut Window, cx: &mut App) {
    let (w, h) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
    if w < 4.0 || h < 4.0 {
        return;
    }
    let scale = window.scale_factor();
    let (r, rn) = corner(w, h, radius, bezel);
    let o = bounds.origin;
    // the four corners
    for which in 0..4u8 {
        let key = ((r * 4.0).round() as u32, (rn * 4.0).round() as u32, (scale * 100.0).round() as u32, which);
        let img = TILES.with(|t| {
            let mut t = t.borrow_mut();
            if let Some(i) = t.get(&key) {
                return Some(i.clone());
            }
            if t.len() >= TILES_MAX {
                for (_, old) in t.drain() {
                    cx.drop_image(old, Some(window));
                }
            }
            let i = backdrop::render_image(tile(r, rn, scale, which));
            t.insert(key, i.clone());
            Some(i)
        });
        let Some(img) = img else { continue };
        let at = match which {
            0 => point(o.x, o.y),
            1 => point(o.x + px(w - rn), o.y),
            2 => point(o.x + px(w - rn), o.y + px(h - rn)),
            _ => point(o.x, o.y + px(h - rn)),
        };
        let b = Bounds { origin: at, size: size(px(rn), px(rn)) };
        let _ = window.paint_image(b, b, Corners::default(), img, 0, false);
    }
    // the straight parts: one row per device pixel, each at its strength (top and bottom
    // (n·L)² = sin²60° = 0.75, the sides cos²60° = 0.25)
    let a = LIGHT_ANGLE.to_radians();
    let (side_k, top_k) = (a.cos() * a.cos(), a.sin() * a.sin());
    let rows = (2.25 * scale).ceil() as i32;
    for k in 0..rows {
        let inset = (k as f32 + 0.5) / scale;
        let line = 1.0 - (inset - 1.25) * (inset - 1.25);
        if line <= 0.0 {
            continue;
        }
        let d = k as f32 / scale;
        let t = 1.0 / scale;
        let white = |s: f32| gpui::hsla(0., 0., 1., (SPECULAR * line * s).clamp(0.0, 1.0));
        if w > 2.0 * rn {
            let span = px(w - 2.0 * rn);
            for y in [d, h - d - t] {
                window.paint_quad(gpui::fill(Bounds { origin: point(o.x + px(rn), o.y + px(y)), size: size(span, px(t)) }, white(top_k)));
            }
        }
        if h > 2.0 * rn {
            let span = px(h - 2.0 * rn);
            for x in [d, w - d - t] {
                window.paint_quad(gpui::fill(Bounds { origin: point(o.x + px(x), o.y + px(rn)), size: size(px(t), span) }, white(side_k)));
            }
        }
    }
}

/// The layers of a glass element with corner `radius` and glass-midas' `bezel`, in the order they
/// go under its content: [the frost, the tint + rim (+ the rim light)]. Put them first in a
/// `relative()` element. `lite`: glass-midas' lite (dialogs, `variant="lite"` surfaces).
pub fn layers(radius: f32, bezel: f32, lite: bool, cx: &App) -> [AnyElement; 2] {
    layers_at(radius, bezel, tier(lite, cx), cx)
}

/// [`layers`] for a panel over the page (a dialog): its frost stays whole when Apariencia makes
/// the window see-through (Cristal), so the page under it doesn't show sharp through the panel
/// (B13 final, QA C812). The desktop still shows around it.
pub fn overlay_layers(radius: f32, bezel: f32, lite: bool, cx: &App) -> [AnyElement; 2] {
    layers_with(radius, bezel, tier(lite, cx), false, cx)
}

/// [`layers`] at a given tier (a `tier="solid"` element).
pub fn layers_at(radius: f32, bezel: f32, tier: Tier, cx: &App) -> [AnyElement; 2] {
    layers_with(radius, bezel, tier, true, cx)
}

fn layers_with(radius: f32, bezel: f32, tier: Tier, see_through: bool, cx: &App) -> [AnyElement; 2] {
    let look = crate::look::current(cx);
    let alpha = if see_through { look.map(|l| l.fill_alpha()).unwrap_or(1.0) } else { 1.0 };
    let tint = match (tier, look) {
        (Tier::Solid, _) => tokens::GM_TINT_SOLID,
        (_, Some(l)) => l.tint(),
        (_, None) => tokens::GM_FROST_TINT,
    };
    let frost = div()
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .when(alpha < 1.0, |d| d.opacity(alpha))
        .when(tier != Tier::Solid, |d| {
            d.child(
                // the refraction tier doesn't saturate (`blur() url(#…)`); the blur tier does
                canvas(|_, _, _| {}, move |bounds, _, window, _| {
                    backdrop::paint_frost_as(bounds, px(radius), tier == Tier::Blur, window);
                })
                .size_full(),
            )
        })
        // the refraction tier lights its rim with a `saturate(4)` copy of the backdrop under the
        // hairline: GPUI can't mask a picture by another, so it's a ring of the vivid frost two
        // device-independent px wide at the hairline's mean strength (see VIVID)
        // (GPUI's opacity multiplies each thing painted, it doesn't group them: so the vivid copy
        // goes at VIVID and the plain frost inside the ring at full strength, apart)
        .when(tier == Tier::Refract, |d| {
            d.child(
                div().absolute().top_0().left_0().size_full().opacity(VIVID).child(
                    canvas(|_, _, _| {}, move |bounds, _, window, _| {
                        backdrop::paint_vivid(bounds, px(radius), window);
                    })
                    .size_full(),
                ),
            )
            .child(
                canvas(|_, _, _| {}, move |bounds, _, window, _| {
                    let w = px(RING);
                    let inner = Bounds {
                        origin: point(bounds.origin.x + w, bounds.origin.y + w),
                        size: size(bounds.size.width - w * 2.0, bounds.size.height - w * 2.0),
                    };
                    backdrop::paint_frost_as(inner, (px(radius) - w).max(px(0.)), false, window);
                })
                .absolute()
                .top_0()
                .left_0()
                .size_full(),
            )
        })
        .into_any_element();
    let skin = div()
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .rounded(px(radius))
        .bg(color(tint))
        .border_1()
        .border_color(color(RIM))
        .when(tier == Tier::Refract, |d| {
            d.child(
                canvas(|_, _, _| {}, move |bounds, _, window, cx| paint_rim_light(bounds, radius, bezel, window, cx))
                    .absolute()
                    .top(px(-1.))
                    .left(px(-1.))
                    .right(px(-1.))
                    .bottom(px(-1.)),
            )
        })
        .into_any_element();
    [frost, skin]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_rim_light_is_glass_midas_hairline() {
        // a hairline peaking 1.25 px inside, gone past 2.25 px
        assert!(rim_light(1.25, 0.0, -1.0) > rim_light(0.5, 0.0, -1.0));
        assert_eq!(rim_light(2.4, 0.0, -1.0), 0.0);
        // top and bottom 0.75, sides 0.25 at the peak
        assert!((rim_light(1.25, 0.0, -1.0) - 0.75).abs() < 1e-5);
        assert!((rim_light(1.25, 0.0, 1.0) - 0.75).abs() < 1e-5);
        assert!((rim_light(1.25, 1.0, 0.0) - 0.25).abs() < 1e-5);
        // the light comes from the top right: that corner (and its opposite) shine, the other two don't
        let s = std::f32::consts::FRAC_1_SQRT_2;
        assert!(rim_light(1.25, s, -s) > 0.9 && rim_light(1.25, -s, s) > 0.9);
        assert!(rim_light(1.25, -s, -s) < 0.1 && rim_light(1.25, s, s) < 0.1);
    }

    #[test]
    fn the_corner_tiles_join_the_straight_rows() {
        // where a corner tile ends, the straight part has the same strength (no seam)
        let (w, h, r, b) = (216.0, 120.0, 24.0, 20.0);
        let (_, rn) = corner(w, h, r, b);
        let at_tile_edge = rim_light_at(rn - 0.01, 1.5, w, h, r, b);
        let straight = rim_light_at(rn + 5.0, 1.5, w, h, r, b);
        assert!((at_tile_edge - straight).abs() < 1e-3, "{at_tile_edge} vs {straight}");
        // a pill: radius 999 is half the height
        assert_eq!(corner(300.0, 36.0, 999.0, 14.0), (18.0, 18.0));
        // the tile is the same picture a full element would have at its corner
        let t = tile(r, rn, 1.0, 1);
        for (i, j) in [(23u32, 1u32), (20, 3), (10, 0)] {
            let want = (SPECULAR * rim_light_at(w - rn + i as f32 + 0.5, j as f32 + 0.5, w, h, r, b) * 255.0).round() as u8;
            assert_eq!(t.get_pixel(i, j)[3], want, "({i}, {j})");
        }
    }

    #[test]
    fn tiers_follow_apariencia() {
        use crate::look::{Look, Preset};
        let at = |l: Option<Look>, lite: bool| tier_for(l.map(|l| l.glass), lite);
        assert_eq!(at(Some(Look::preset(Preset::Sobrio)), false), Tier::Solid);
        assert_eq!(at(Some(Look::preset(Preset::Original)), false), Tier::Refract);
        assert_eq!(at(Some(Look::preset(Preset::Original)), true), Tier::Blur);
        assert_eq!(at(Some(Look::preset(Preset::Cristal)), false), Tier::Refract);
        assert_eq!(at(None, false), Tier::Refract);
    }

    #[test]
    fn sobrio_panels_stay_at_glass_midas_solid_tint() {
        // C840: Sobrio's menus, popovers and dialogs keep `--gm-tint-solid` (0.88), never a base
        // colour under them; only Cristal's see-through window backs them (C772)
        use crate::look::{Look, Preset};
        assert_eq!(((tokens::GM_TINT_SOLID & 0xff) as f32 / 255.0 * 100.0).round(), 88.0);
        assert!(!panel_backed_for(Some(&Look::preset(Preset::Sobrio))));
        assert!(!panel_backed_for(Some(&Look::preset(Preset::Original))));
        assert!(panel_backed_for(Some(&Look::preset(Preset::Cristal))));
        assert!(!panel_backed_for(None));
        // a see-through window with no glass (Personalizado) still keeps the tint
        let custom = Look { glass: crate::look::Glass::Solid, ..Look::preset(Preset::Cristal) };
        assert!(!panel_backed_for(Some(&custom)));
    }
}
