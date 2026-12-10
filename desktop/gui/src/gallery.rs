//! `bakin --gallery`: every base component, to look at them (and for the layer-1 tests to drive).
//! Sample content only: generated pictures, made-up texts.

use gpui::{anchored, deferred, div, prelude::*, px, Context, Entity, FontWeight, IntoElement, Render, SharedString, Task, Window};
use gpui_kit::component::input::InputState;

use crate::components::{Button, Chip, Dialog, Label, Material, Menu, MenuItem, Segmented, Surface, TextField, Toast};
use crate::{images, motion, tokens};

/// The gallery's state: what's chosen and what's open.
pub struct Gallery {
    pub view: SharedString,
    pub filter: usize,
    pub clicks: usize,
    pub menu_open: bool,
    pub dialog_open: bool,
    pub toast: Option<SharedString>,
    pub last_menu: Option<SharedString>,
    pub search: Entity<InputState>,
    /// The rest of the kit (kit_gallery.rs), after the base components.
    pub kit: Entity<crate::kit_gallery::Kit>,
    toast_timer: Option<Task<()>>,
}

impl Gallery {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self {
            view: "music".into(),
            filter: 0,
            clicks: 0,
            menu_open: false,
            dialog_open: false,
            toast: None,
            last_menu: None,
            search: cx.new(|cx| InputState::new(window, cx).placeholder("Busca un tema, un artista o un álbum")),
            kit: cx.new(|cx| crate::kit_gallery::Kit::new(None, window, cx)),
            toast_timer: None,
        }
    }

    pub fn show_toast(&mut self, text: impl Into<SharedString>, cx: &mut Context<Self>) {
        let text = text.into();
        let wait = Toast::duration(&text);
        self.toast = Some(text);
        self.toast_timer = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(wait).await;
            let _ = this.update(cx, |g, cx| {
                g.toast = None;
                cx.notify();
            });
        }));
        cx.notify();
    }
}

fn section(title: &'static str) -> impl IntoElement {
    div()
        .text_size(px(tokens::FS_11))
        .text_color(gpui::rgba(tokens::GM_INK_MUTED))
        .font_weight(FontWeight::SEMIBOLD)
        .child(title)
}

fn row() -> gpui::Div {
    div().flex().flex_wrap().items_center().gap(px(tokens::SP_8))
}

impl Render for Gallery {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let this = cx.entity();
        let filters = ["Todo", "Favoritos", "Recientes"];

        let surfaces = row().children([(Material::Frost, "frost", "Frost"), (Material::Lite, "lite", "Lite"), (Material::Solid, "solid", "Sólido")].map(
            |(m, id, name)| {
                Surface::new(SharedString::from(format!("surface-{id}")))
                    .material(m)
                    .radius(tokens::R_16)
                    .padding(tokens::SP_12)
                    .w(px(150.))
                    .h(px(72.))
                    .child(Label::new(SharedString::from(format!("surface-{id}-name")), name).weight(FontWeight::SEMIBOLD))
                    .child(Label::new(SharedString::from(format!("surface-{id}-hint")), "Vidrio de Bakin").muted().size(tokens::FS_12))
            },
        ));

        let buttons = row()
            .child(Button::new("btn-add-folder", 1, "Agregar una carpeta…").on_click({
                let this = this.clone();
                move |_, _, cx| this.update(cx, |g, cx| {
                    g.clicks += 1;
                    cx.notify();
                })
            }))
            .child(Button::new("btn-download", 2, "Descargar").primary(true))
            .child(Button::new("btn-disabled", 3, "No disponible").disabled(true))
            .children(filters.iter().enumerate().map(|(i, f)| {
                let this = this.clone();
                Chip::new(SharedString::from(format!("chip-{i}")), 4 + i as isize, *f)
                    .selected(self.filter == i)
                    .on_click(move |_, _, cx| this.update(cx, |g, cx| {
                        g.filter = i;
                        cx.notify();
                    }))
            }));

        let segmented = Segmented::new(
            "view",
            10,
            "Vista",
            [("music", "Música"), ("photos", "Imágenes"), ("downloads", "Descargas")].map(|(v, t)| (SharedString::from(v), SharedString::from(t))),
            self.view.clone(),
        )
        .on_change({
            let this = this.clone();
            move |v, _, cx| this.update(cx, |g, cx| {
                g.view = v.clone();
                cx.notify();
            })
        });

        let labels = div()
            .flex()
            .flex_col()
            .gap(px(tokens::SP_4))
            .child(Label::new("label-fits", "Massive Attack — Teardrop"))
            .child(
                div()
                    .w(px(160.))
                    .child(Label::new("label-long", "Una canción con un nombre larguísimo que no entra en la columna").w_full()),
            )
            .child(Label::new("label-hint", format!("Clics: {} · animaciones: {}", self.clicks, if motion::enabled() { "sí" } else { "no" })).muted().size(tokens::FS_12));

        let input = div().w(px(320.)).child(TextField::new("search", 20, "Buscar en tu biblioteca", &self.search));

        let thumbs = row().children((0..6).map(|n| {
            div()
                .rounded(px(tokens::R_8))
                .overflow_hidden()
                .child(images::thumb(&images::sample_key(n), 36.0, 36.0, window, cx))
        }))
        .child(div().rounded(px(tokens::R_12)).overflow_hidden().child(images::thumb(&images::sample_key(9), 96.0, 96.0, window, cx)));

        let menu_button = div()
            .relative()
            .child(Button::new("btn-menu", 30, "Más opciones").on_click({
                let this = this.clone();
                move |_, _, cx| this.update(cx, |g, cx| {
                    g.menu_open = !g.menu_open;
                    cx.notify();
                })
            }))
            .when(self.menu_open, |d| {
                let pick = |id: &'static str, text: &'static str| {
                    let this = this.clone();
                    MenuItem::new(id, text, move |_, cx| {
                        this.update(cx, |g, cx| {
                            g.last_menu = Some(text.into());
                            cx.notify();
                        })
                    })
                };
                let close = this.clone();
                d.child(deferred(
                    anchored().snap_to_window().child(
                        div().mt(px(tokens::SP_4)).child(
                            Menu::new("menu-more", 31)
                                .group("Lista")
                                .item(pick("menu-play", "Reproducir"))
                                .item(pick("menu-queue", "Agregar a la cola"))
                                .separator()
                                .item(pick("menu-folder", "Mostrar en la carpeta"))
                                .on_dismiss(move |_, cx| close.update(cx, |g, cx| {
                                    g.menu_open = false;
                                    cx.notify();
                                })),
                        ),
                    ),
                ))
            });

        let overlays = row()
            .child(menu_button)
            .child(Button::new("btn-dialog", 40, "Abrir un diálogo").on_click({
                let this = this.clone();
                move |_, _, cx| this.update(cx, |g, cx| {
                    g.dialog_open = true;
                    cx.notify();
                })
            }))
            .child(Button::new("btn-toast", 41, "Mostrar un aviso").on_click({
                let this = this.clone();
                move |_, _, cx| this.update(cx, |g, cx| g.show_toast("Se guardó la lista.", cx))
            }));

        let scroll = crate::components::kit::keyed(&"gallery-scroll".into(), "scroll", window, cx, gpui::ScrollHandle::new).read(cx).clone();
        crate::components::follow_focus(&"gallery-scroll".into(), &scroll, window, cx);
        let page = Surface::new("gallery-card")
            .flex_1()
            .min_h(px(0.))
            .child(
                div()
                    .id("gallery-scroll")
                    .flex()
                    .flex_col()
                    .gap(px(tokens::SP_12))
                    .flex_1()
                    .min_h(px(0.))
                    .overflow_y_scroll()
                    .track_scroll(&scroll)
                    .child(section("SUPERFICIES"))
                    .child(surfaces)
                    .child(section("BOTONES Y CHIPS"))
                    .child(buttons)
                    .child(section("SEGMENTADO"))
                    .child(row().child(segmented))
                    .child(section("TEXTO"))
                    .child(labels)
                    .child(section("CAMPO"))
                    .child(input)
                    .child(section("MINIATURAS (GENERADAS, POR LA CACHÉ)"))
                    .child(thumbs)
                    .child(section("MENÚ, DIÁLOGO Y AVISO"))
                    .child(overlays)
                    .when_some(self.last_menu.clone(), |d, m| d.child(Label::new("menu-last", format!("Elegiste «{m}»")).muted()))
                    .child(self.kit.clone()),
            );

        let mut root = div().relative().size_full().flex().p(px(tokens::SP_10)).pt(px(0.)).child(page);
        if self.dialog_open {
            let close = this.clone();
            let cancel = this.clone();
            let notify = this.clone();
            root = root.child(
                Dialog::new("dialog-confirm", "¿Borrar la lista?")
                    .body("Se quita de Bakin; tus archivos quedan donde están. Puedes deshacerlo unos segundos.")
                    .button(Button::new("dialog-toast", 50, "Avisar").on_click(move |_, _, cx| notify.update(cx, |g, cx| g.show_toast("El aviso queda por encima del diálogo.", cx))))
                    .button(Button::new("dialog-cancel", 51, "Cancelar").on_click({
                        let c = close.clone();
                        move |_, _, cx| c.update(cx, |g, cx| {
                            g.dialog_open = false;
                            cx.notify();
                        })
                    }))
                    .button(Button::new("dialog-ok", 52, "Borrar").primary(true).on_click(move |_, _, cx| close.update(cx, |g, cx| {
                        g.dialog_open = false;
                        g.show_toast("Se borró la lista.", cx);
                    })))
                    .on_cancel(move |_, cx| cancel.update(cx, |g, cx| {
                        g.dialog_open = false;
                        cx.notify();
                    })),
            );
        }
        if let Some(text) = self.toast.clone() {
            let undo = this.clone();
            root = root.child(
                Toast::new("toast", text).action(Chip::new("toast-undo", 60, "Deshacer").on_click(move |_, _, cx| undo.update(cx, |g, cx| {
                    g.toast = None;
                    cx.notify();
                }))),
            );
        }
        root
    }
}
