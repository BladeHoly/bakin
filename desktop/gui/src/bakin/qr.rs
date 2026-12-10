//! «En tu casa»'s pairing block (`#lan-pair`): the QR on white (132 px, 8 px of margin, the code
//! 116 px) and, beside it, what to type in a Subsonic app: Dirección, Usuario «bakin» and the
//! Contraseña (the LAN code, monospaced), with «Cambiar el código». The QR is made here (the
//! `qrcode` crate the shell already uses, `home.rs`), from the address + `/app/`.

use std::rc::Rc;

use gpui::{canvas, div, point, prelude::*, px, size, App, Bounds, IntoElement, RenderOnce, SharedString, Window};
use qrcode::{Color as QrColor, QrCode};

use crate::components::{focus_handle, focus_ring, ui_font};
use crate::registry::{self, Meta, Role};
use crate::{color, tokens};

/// `.lan-qr`: 132 px with 8 px of padding.
pub const QR_BOX: f32 = 132.0;
pub const QR_SIDE: f32 = QR_BOX - 2.0 * tokens::SP_8;

/// The QR's modules (true = dark), row by row, and its width in modules. `None` for an empty or
/// impossible address.
pub fn modules(url: &str) -> Option<(Vec<bool>, usize)> {
    if url.is_empty() {
        return None;
    }
    let code = QrCode::new(format!("{url}/app/").as_bytes()).ok()?;
    let w = code.width();
    Some((code.to_colors().into_iter().map(|c| c == QrColor::Dark).collect(), w))
}

/// The same QR as an SVG (for the web reference page): one path, a unit per module.
pub fn svg(url: &str) -> Option<String> {
    let (m, w) = modules(url)?;
    let mut d = String::new();
    for y in 0..w {
        for x in 0..w {
            if m[y * w + x] {
                d.push_str(&format!("M{x} {y}h1v1h-1z"));
            }
        }
    }
    Some(format!(r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {w} {w}" shape-rendering="crispEdges"><path d="{d}" fill="#000"/></svg>"##))
}

type OnUnit = Rc<dyn Fn(&mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct QrBlock {
    test_id: SharedString,
    tab_index: isize,
    url: SharedString,
    code: SharedString,
    on_new_code: Option<OnUnit>,
}

impl QrBlock {
    pub fn new(test_id: impl Into<SharedString>, tab_index: isize, url: impl Into<SharedString>, code: impl Into<SharedString>) -> Self {
        Self { test_id: test_id.into(), tab_index, url: url.into(), code: code.into(), on_new_code: None }
    }
    /// «Cambiar el código» (the owner asks first: «¿Cambiar el código?»).
    pub fn on_new_code(mut self, f: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_new_code = Some(Rc::new(f));
        self
    }
}

impl RenderOnce for QrBlock {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let mods = modules(&self.url);
        let qr = canvas(|_, _, _| {}, move |b, _, window, _| {
            let Some((m, w)) = &mods else { return };
            let unit = f32::from(b.size.width) / *w as f32;
            for y in 0..*w {
                for x in 0..*w {
                    if m[y * w + x] {
                        let o = point(b.origin.x + px(x as f32 * unit), b.origin.y + px(y as f32 * unit));
                        window.paint_quad(gpui::fill(Bounds { origin: o, size: size(px(unit), px(unit)) }, gpui::black()));
                    }
                }
            }
        })
        .size(px(QR_SIDE));
        let qr_box = div()
            .flex_none()
            .size(px(QR_BOX))
            .p(px(tokens::SP_8))
            .rounded(px(tokens::R_12))
            .bg(color(tokens::C_WHITE))
            .child(qr);

        let field = |dt: &'static str, dd: gpui::AnyElement| [
            div().text_color(color(tokens::GM_INK_MUTED)).child(dt).into_any_element(),
            dd,
        ];
        let code = div()
            .font_family("Consolas")
            .text_size(px(tokens::FS_16))
            .child(self.code.clone())
            .into_any_element();
        let rows = [
            field("Dirección", div().child(self.url.clone()).into_any_element()),
            field("Usuario", div().child("bakin").into_any_element()),
            field("Contraseña", code),
        ];
        let mut dl = div().flex().flex_col().gap(px(tokens::SP_4)).mb(px(tokens::SP_8));
        for [dt, dd] in rows {
            dl = dl.child(div().flex().items_baseline().gap(px(tokens::SP_12)).child(div().w(px(80.)).flex_none().child(dt)).child(dd));
        }
        let id: SharedString = format!("{}-new-code", self.test_id).into();
        let focus = focus_handle(&id, self.tab_index, window, cx);
        let mut chip = div()
            .id(id.clone())
            .accessibility_id(id.clone())
            .role(gpui::Role::Button)
            .aria_label("Cambiar el código")
            .track_focus(&focus)
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .min_h(px(1.9 * 16.0))
            .px(px(tokens::SP_10))
            .rounded(px(tokens::R_PILL))
            .bg(color(tokens::GM_CHIP_FILL))
            .text_size(px(tokens::FS_13))
            .cursor_pointer()
            .hover(|s| s.bg(color(tokens::GM_CHIP_FILL_HOVER)))
            .focus_visible(|s| s.shadow(focus_ring()))
            .child("Cambiar el código");
        if let Some(f) = self.on_new_code.clone() {
            chip = chip.on_click(move |_, w, cx| f(w, cx));
        }
        let chip = chip.child(registry::overlay(Meta::new(id, Role::Button).tab(self.tab_index, &focus).label("Cambiar el código")));
        let how = div()
            .flex()
            .flex_col()
            .min_w(px(0.))
            .flex_1()
            .child(div().mb(px(tokens::SP_6)).child(
                "En una app de Subsonic del celular (Symfonium, Tempo, Ultrasonic, DSub, substreamer…), agrega un servidor con:",
            ))
            .child(dl)
            .child(div().flex().child(chip));
        div()
            .id(self.test_id.clone())
            .relative()
            .flex()
            .items_start()
            .gap(px(tokens::SP_16))
            .font(ui_font())
            .text_color(color(tokens::GM_INK))
            .child(qr_box)
            .child(how)
            .child(registry::overlay(Meta::new(self.test_id, Role::Region).label("Emparejar un celular")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_qr_holds_the_app_address_and_has_an_svg_twin() {
        let (m, w) = modules(super::super::sample::LAN_URL).unwrap();
        assert_eq!(m.len(), w * w);
        assert!(w >= 21);
        let s = svg(super::super::sample::LAN_URL).unwrap();
        assert!(s.starts_with("<svg") && s.contains(&format!("0 0 {w} {w}")));
        assert!(modules("").is_none());
    }
}
