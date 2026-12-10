//! Icon: the few line icons the kit needs, drawn as paths (no SVG assets in the binary). They
//! follow DESIGN §2 «Íconos»: a 24×24 view box, stroke 2, round ends, the text color. Each one is
//! the same path as the SVG glass-midas or `index.html` uses, so they line up with the web.

use gpui::{canvas, point, prelude::*, px, App, Bounds, IntoElement, PathBuilder, PathStyle, Pixels, Point, RenderOnce, Window};
use lyon_tessellation::{LineCap, LineJoin, StrokeOptions};

use crate::{color, tokens};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IconKind {
    /// `m7 10 5 5 5-5` (gm-select)
    ChevronDown,
    /// the same, turned (a select that's open)
    ChevronUp,
    /// `M3 8.5l3.2 3L13 4.5` in a 16 box (gm-check, gm-select's chosen option)
    Check,
    /// `M4 8h8` in a 16 box (gm-check, indeterminate)
    Dash,
    /// `M6 12h12M12 6v12` (gm-quantity)
    Plus,
    /// `M6 12h12` (gm-quantity)
    Minus,
    /// circle 11,11 r 7 and `m20 20-4-4` (gm-search)
    Search,
    /// `M6 6l12 12M18 6 6 18`
    Close,
    /// three dots (Bakin's «Más acciones»)
    More,
    /// `M9 18V5l12-2v13` + two notes (Bakin's empty music list)
    Music,
    /// `M4 7h11l-3-3M20 17H9l3 3` (Bakin's empty Convertir)
    Convert,
    /// a picture: frame, sun and hill (Imágenes' empty list)
    Picture,
    /// an eye (an almond and its pupil): «Mostrar la clave»
    Eye,
    /// the eye struck through: «Ocultar la clave»
    EyeOff,
}

#[derive(IntoElement)]
pub struct Icon {
    kind: IconKind,
    size: f32,
    color: u32,
    stroke: f32,
}

impl Icon {
    /// 16 px (`--icon`), the ink, stroke 2.
    pub fn new(kind: IconKind) -> Self {
        Self { kind, size: tokens::ICON, color: tokens::GM_INK, stroke: 2.0 }
    }
    pub fn size(mut self, px: f32) -> Self {
        self.size = px;
        self
    }
    pub fn color(mut self, c: u32) -> Self {
        self.color = c;
        self
    }
    /// Stroke width in view-box units (2 by default; the empty-state art uses 1.5).
    pub fn stroke(mut self, w: f32) -> Self {
        self.stroke = w;
        self
    }
}

impl RenderOnce for Icon {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let Icon { kind, size, color: c, stroke } = self;
        canvas(|_, _, _| {}, move |bounds, _, window, _| paint(kind, bounds, c, stroke, window))
            .flex_none()
            .w(px(size))
            .h(px(size))
    }
}

/// Paints `kind` into `bounds` (square), in `c`.
pub fn paint(kind: IconKind, bounds: Bounds<Pixels>, c: u32, stroke: f32, window: &mut Window) {
    let (vb, w) = match kind {
        IconKind::Check | IconKind::Dash => (16.0, if stroke == 2.0 { 2.4 } else { stroke }),
        _ => (24.0, stroke),
    };
    let s = f32::from(bounds.size.width.min(bounds.size.height)) / vb;
    let o = bounds.origin;
    let p = move |x: f32, y: f32| -> Point<Pixels> { point(o.x + px(x * s), o.y + px(y * s)) };
    let hsla = color(c);
    let stroke_style = PathStyle::Stroke(
        StrokeOptions::default()
            .with_line_width(w * s)
            .with_line_cap(LineCap::Round)
            .with_line_join(LineJoin::Round)
            .with_tolerance(0.05),
    );
    let mut b = PathBuilder::stroke(px(w * s)).with_style(stroke_style);
    // a full circle as two arcs
    let circle = |b: &mut PathBuilder, cx: f32, cy: f32, r: f32| {
        b.move_to(p(cx + r, cy));
        b.arc_to(point(px(r * s), px(r * s)), px(0.), false, true, p(cx - r, cy));
        b.arc_to(point(px(r * s), px(r * s)), px(0.), false, true, p(cx + r, cy));
        b.close();
    };
    match kind {
        IconKind::ChevronDown => {
            b.move_to(p(7., 10.));
            b.line_to(p(12., 15.));
            b.line_to(p(17., 10.));
        }
        IconKind::ChevronUp => {
            b.move_to(p(7., 14.));
            b.line_to(p(12., 9.));
            b.line_to(p(17., 14.));
        }
        IconKind::Check => {
            b.move_to(p(3., 8.5));
            b.line_to(p(6.2, 11.5));
            b.line_to(p(13., 4.5));
        }
        IconKind::Dash => {
            b.move_to(p(4., 8.));
            b.line_to(p(12., 8.));
        }
        IconKind::Plus => {
            b.move_to(p(6., 12.));
            b.line_to(p(18., 12.));
            b.move_to(p(12., 6.));
            b.line_to(p(12., 18.));
        }
        IconKind::Minus => {
            b.move_to(p(6., 12.));
            b.line_to(p(18., 12.));
        }
        IconKind::Search => {
            circle(&mut b, 11., 11., 7.);
            b.move_to(p(20., 20.));
            b.line_to(p(16., 16.));
        }
        IconKind::Close => {
            b.move_to(p(6., 6.));
            b.line_to(p(18., 18.));
            b.move_to(p(18., 6.));
            b.line_to(p(6., 18.));
        }
        IconKind::More => {
            // filled dots: r 1.8 at 5, 12, 19
            for x in [5.0f32, 12.0, 19.0] {
                let r = 1.8 * s;
                let center = p(x, 12.);
                window.paint_quad(gpui::fill(
                    Bounds { origin: point(center.x - px(r), center.y - px(r)), size: gpui::size(px(2. * r), px(2. * r)) },
                    hsla,
                ).corner_radii(px(r)));
            }
            return;
        }
        IconKind::Music => {
            b.move_to(p(9., 18.));
            b.line_to(p(9., 5.));
            b.line_to(p(21., 3.));
            b.line_to(p(21., 16.));
            circle(&mut b, 6., 18., 3.);
            circle(&mut b, 18., 16., 3.);
        }
        IconKind::Eye | IconKind::EyeOff => {
            // the almond: two arcs of r 12.5 from (2, 12) to (22, 12); the pupil r 3
            b.move_to(p(2., 12.));
            b.arc_to(point(px(12.5 * s), px(12.5 * s)), px(0.), false, true, p(22., 12.));
            b.arc_to(point(px(12.5 * s), px(12.5 * s)), px(0.), false, true, p(2., 12.));
            b.close();
            circle(&mut b, 12., 12., 3.);
            if kind == IconKind::EyeOff {
                b.move_to(p(4., 4.));
                b.line_to(p(20., 20.));
            }
        }
        IconKind::Picture => {
            // rect 3,4 18×16 rx 3, the sun (9,10 r 2), the hill `m21 16-5-5-9 9`
            let r = point(px(3. * s), px(3. * s));
            b.move_to(p(6., 4.));
            b.line_to(p(18., 4.));
            b.arc_to(r, px(0.), false, true, p(21., 7.));
            b.line_to(p(21., 17.));
            b.arc_to(r, px(0.), false, true, p(18., 20.));
            b.line_to(p(6., 20.));
            b.arc_to(r, px(0.), false, true, p(3., 17.));
            b.line_to(p(3., 7.));
            b.arc_to(r, px(0.), false, true, p(6., 4.));
            b.close();
            circle(&mut b, 9., 10., 2.);
            b.move_to(p(21., 16.));
            b.line_to(p(16., 11.));
            b.line_to(p(7., 20.));
        }
        IconKind::Convert => {
            b.move_to(p(4., 7.));
            b.line_to(p(15., 7.));
            b.line_to(p(12., 4.));
            b.move_to(p(20., 17.));
            b.line_to(p(9., 17.));
            b.line_to(p(12., 20.));
        }
    }
    if let Ok(path) = b.build() {
        window.paint_path(path, hsla);
    }
}
