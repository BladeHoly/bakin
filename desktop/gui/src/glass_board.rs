//! The glass comparison's native board (B13 (e), `bakin --glass-board`, `reference/glass.ps1`):
//! the kit's glass components at the very places `reference/glass-board.html` puts glass-midas'
//! own ones, over a picture (glass-midas' docs stage, or Bakin's backdrop), with a look of
//! Apariencia or none. Generated content only (made-up names).

use std::rc::Rc;

use gpui::{canvas, div, prelude::*, px, Context, Entity, FontWeight, IntoElement, Render, SharedString, Window};
use gpui_kit::component::input::InputState;

use crate::backdrop::{self, Images};
use crate::components::{kit, Badge, Chip, Dialog, Label, Material, Menu, MenuItem, Meter, Segmented, Slider, Surface, TextField, Toast, Toggle, Tone};
use crate::{color, registry, tokens};

pub const W: f32 = 960.;
pub const H: f32 = 540.;

pub struct GlassBoard {
    images: Rc<Images>,
    input: Entity<InputState>,
    dialog: bool,
}

impl GlassBoard {
    pub fn new(images: Images, dialog: bool, window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self {
            images: Rc::new(images),
            input: cx.new(|cx| InputState::new(window, cx).placeholder("Busca un tema")),
            dialog,
        }
    }
}

/// Opens the board, hidden and without focus (then `kit_gallery::place` shows it off screen).
pub fn open(images: Images, dialog: bool, cx: &mut gpui::App) -> gpui::Result<gpui::AnyWindowHandle> {
    let bounds = crate::window::centered(cx, W, H);
    let mut options = crate::window::options(bounds, "Bakin · vidrio");
    options.window_min_size = None;
    options.show = false;
    let (handle, _) = gpui_kit::open_window(options, cx, move |window, cx| cx.new(|cx| GlassBoard::new(images, dialog, window, cx)))?;
    Ok(handle)
}

fn at(x: f32, y: f32) -> gpui::Div {
    div().absolute().left(px(x)).top(px(y))
}

fn surface(id: &'static str, m: Material, r: f32, name: &'static str, hint: &'static str) -> Surface {
    Surface::new(id)
        .material(m)
        .radius(r)
        .padding(tokens::SP_16)
        .w(px(216.))
        .h(px(120.))
        .child(Label::new(SharedString::from(format!("{id}-name")), name).weight(FontWeight::SEMIBOLD))
        .child(div().mt(px(4.)).child(Label::new(SharedString::from(format!("{id}-hint")), hint).muted().size(tokens::FS_12)))
}

impl Render for GlassBoard {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        registry::begin_frame(window);
        backdrop::install(window, self.images.clone());
        let swatches = ["#cc3333", "#ffcc33", "#77cc33", "#0099cc", "#663399"];
        let popover = div()
            .relative()
            .w(px(216.))
            .rounded(px(18.))
            .shadow(crate::components::lift())
            .children(kit::frost_layers(18.))
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .p(px(12.))
                    .child(div().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).child("Filtrar por color"))
                    .child(div().flex().gap(px(6.)).children(swatches.map(|c| {
                        let v = u32::from_str_radix(&c[1..], 16).unwrap_or(0);
                        div().size(px(24.)).rounded(px(999.)).bg(color((v << 8) | 0xff))
                    })))
                    .child(div().text_size(px(12.)).text_color(color(tokens::GM_INK_MUTED)).child("Muestra las fotos con ese color.")),
            );
        let menu = Menu::new("b-menu", 30)
            .group("Lista")
            .item(MenuItem::plain("b-menu-play", "Reproducir"))
            .item(MenuItem::plain("b-menu-queue", "Agregar a la cola"))
            .separator()
            .item(MenuItem::plain("b-menu-folder", "Mostrar en la carpeta"))
            .min_width(216.);
        let mut root = div()
            .relative()
            .size_full()
            .font(crate::components::ui_font())
            .text_size(px(14.))
            .text_color(color(tokens::GM_INK))
            .child(canvas(|_, _, _| {}, |_, _, window, _| backdrop::paint_background(window)).absolute().top_0().left_0().size_full())
            .child(at(24., 24.).child(surface("b-frost", Material::Frost, 24., "Frost", "Vidrio de Bakin")))
            .child(at(256., 24.).child(surface("b-lite", Material::Lite, 28., "Lite", "Vidrio de Bakin")))
            .child(at(488., 24.).child(surface("b-solid", Material::Solid, 24., "Sólido", "Vidrio de Bakin")))
            .child(at(720., 24.).w(px(216.)).h(px(120.)).p(px(16.)).child(Label::new("b-clear", "Claro: Bakin no lo usa").muted().size(tokens::FS_12)))
            .child(at(24., 168.).child(Segmented::new(
                "b-seg",
                10,
                "Vista",
                [("music", "Música"), ("photos", "Imágenes"), ("downloads", "Descargas")].map(|(v, t)| (SharedString::from(v), SharedString::from(t))),
                SharedString::from("music"),
            )))
            .child(
                at(488., 172.)
                    .flex()
                    .gap(px(8.))
                    .child(Chip::new("b-chip", 20, "Todo"))
                    .child(Chip::new("b-chip-on", 21, "Favoritos").selected(true))
                    .child(Chip::new("b-chip-primary", 22, "Descargar").primary(true)),
            )
            .child(at(24., 232.).child(popover))
            .child(at(256., 232.).child(menu.build(window, cx)))
            .child(at(488., 232.).child(Toast::new("b-toast", "Se guardó la lista.").action(Chip::new("b-toast-undo", 40, "Deshacer")).inline()))
            .child(
                at(24., 440.)
                    .flex()
                    .gap(px(12.))
                    .items_center()
                    .child(Toggle::new("b-off", 50, "Apagado", false))
                    .child(Toggle::new("b-on", 51, "Prendido", true)),
            )
            .child(at(140., 440.).w(px(200.)).child(Slider::new("b-slider", 52, "Volumen", 40., 0., 100.)))
            .child(at(360., 436.).w(px(216.)).child(TextField::new("b-input", 53, "Buscar", &self.input)))
            .child(
                at(596., 444.)
                    .flex()
                    .gap(px(6.))
                    .child(Badge::new("b-badge", "3"))
                    .child(Badge::new("b-badge-w", "revisar").tone(Tone::Warning))
                    .child(Badge::new("b-badge-s", "listo").tone(Tone::Success)),
            )
            .child(at(760., 450.).w(px(176.)).child(Meter::new("b-meter", "Progreso", Some(0.6))));
        if self.dialog {
            root = root.child(
                Dialog::new("b-dialog", "¿Borrar la lista?")
                    .body("Se quita de Bakin; tus archivos quedan donde están. Puedes deshacerlo unos segundos.")
                    .button(Chip::new("b-dialog-cancel", 60, "Cancelar"))
                    .button(Chip::new("b-dialog-ok", 61, "Borrar").primary(true)),
            );
        }
        root
    }
}
