//! Drawing Imágenes (PLAN-1.0 α7 P4–P6): the card (heading, ☑ and ↻, the filters or the selection
//! bar, the grid of 16:9 tiles or «Eliminadas»), and over everything the tile's menu, the viewer,
//! «Ajustar encuadre…» and «Volver a bajar en otra medida…». The state is in [`super::photos`].

use std::rc::Rc;

use gpui::{div, list, prelude::*, px, AnyElement, Context, MouseButton, SharedString, Window};

use super::photo_data::{kind_label, Photo};
use super::photos::{wallhaven_line, PhotoMenu, TILE_GAP};
use super::{t, Layout, MainWindow};
use crate::bakin::color_dots::ColorFilter;
use crate::bakin::context_menu::{under, ContextMenu};
use crate::bakin::crop_box::{CropBox};
use crate::bakin::photo_tile::PhotoTile;
use crate::bakin::viewer::PhotoViewer;
use crate::bakin::{icon, icons};
use crate::components::{Action, ActionBar, Button, Chip, Dialog, EmptyState, IconButton, IconKind, Label, Menu, MenuItem, Segmented, Select, Surface};
use crate::registry::{self, Meta, Role};
use crate::{color, tokens};

pub const TAB_ACTIONS: isize = 1000;
pub const TAB_LIST: isize = 1100;
pub const TAB_MENU: isize = 4000;
pub const TAB_VIEWER: isize = 5000;

impl MainWindow {
    /// The Imágenes card (`.lib-card`): heading, actions, the filters or the selection bar, the grid.
    pub fn render_photos_card(&mut self, layout: Layout, heading: AnyElement, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        self.photos_sync(window, cx);
        let deleted = self.photos_scope() == "deleted";
        // while selecting only ☑ goes (the web keeps ↻ there, so the heading doesn't move: B13)
        let head = div()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap(px(tokens::SP_12))
            .min_w(px(0.))
            .child(div().flex().items_center().min_w(px(0.)).child(heading))
            .child(self.render_photo_actions(deleted, window, cx));
        let mut card = Surface::new("lib-card").radius(28.0).padding(tokens::SP_16).flex_1().child(head);
        if self.ph.selecting {
            card = card.child(self.render_photo_selbar(cx));
        } else if !deleted {
            card = card.child(self.render_photo_filters(layout, cx));
        }
        let body = if deleted { self.render_photo_trash(cx) } else { self.render_photo_grid(window, cx) };
        card.child(div().flex().flex_col().flex_1().min_h(px(0.)).mt(px(tokens::SP_10)).child(body)).into_any_element()
    }

    /// ☑ «Seleccionar» and ↻ «Volver a leer la biblioteca».
    fn render_photo_actions(&mut self, deleted: bool, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let mut row = div().flex().items_center().gap(px(tokens::SP_8));
        if !deleted && !self.ph.items.is_empty() && !self.ph.selecting {
            let me = cx.entity();
            let tab = TAB_ACTIONS + 1;
            let focus = crate::components::focus_handle(&SharedString::from("btn-select"), tab, window, cx);
            row = row.child(
                crate::bakin::chip_hover(crate::bakin::round_button("btn-select", 2.5 * 16.0).aria_label(t("Seleccionar")))
                    .track_focus(&focus)
                    .child(icon(icons::SELECT, 18.0, tokens::GM_INK))
                    .tooltip(crate::components::hint(t("Seleccionar varios (también Ctrl+clic)")))
                    .on_click(move |_, _, cx| {
                        me.update(cx, |m, cx| {
                            m.ph.selecting = true;
                            m.photos_publish();
                            cx.notify()
                        })
                    })
                    .child(registry::overlay(Meta::new("btn-select", Role::Button).tab(tab, &focus).label(t("Seleccionar")))),
            );
        }
        let me = cx.entity();
        let tab = TAB_ACTIONS + 2;
        let focus = crate::components::focus_handle(&SharedString::from("btn-lib-refresh"), tab, window, cx);
        row.child(
            crate::bakin::chip_hover(crate::bakin::round_button("btn-lib-refresh", 2.5 * 16.0).aria_label(t("Volver a leer la biblioteca")))
                .track_focus(&focus)
                .child(icon(icons::REFRESH, 18.0, tokens::GM_INK))
                .tooltip(crate::components::hint(t("Volver a leer la biblioteca (si cambiaste archivos fuera de Bakin)")))
                .on_click(move |_, _, cx| {
                    me.update(cx, |m, cx| {
                        let _ = m.library.photo_call("library_refresh", serde_json::json!({}));
                        m.photos_reload(cx)
                    })
                })
                .child(registry::overlay(Meta::new("btn-lib-refresh", Role::Button).tab(tab, &focus).label(t("Volver a leer la biblioteca")))),
        )
        .into_any_element()
    }

    /// Tipo, the «Fondos» filters (forma, tamaño, color) and Ordenar.
    fn render_photo_filters(&mut self, _layout: Layout, cx: &mut Context<Self>) -> AnyElement {
        let f = self.ph.filters.clone();
        let e = || cx.entity();
        let (a, b, c, d, g, h, k) = (e(), e(), e(), e(), e(), e(), e());
        let kinds: Vec<(SharedString, SharedString)> = vec![("".into(), t("Todo")), ("image".into(), t("Fotos")), ("video".into(), t("Videos")), ("other".into(), t("Otros"))];
        // `.lib-filters`: 10 px apart, the segments 12 px to the sides at 13 px, Ordenar right after
        // the others (not pushed to the end)
        let mut row = div().flex().flex_wrap().items_center().gap(px(tokens::SP_10)).mt(px(tokens::SP_10)).child(
            Segmented::new("lib-kind", TAB_ACTIONS + 10, t("Tipo"), kinds, f.kind.clone()).compact().on_change(move |v, _, cx| {
                let v = v.to_string();
                a.update(cx, |m, cx| m.set_photo_filter("kind", &v, cx))
            }),
        );
        if f.wallpaper_filters() {
            row = row
                .child(
                    Select::new("lib-orient", TAB_ACTIONS + 15, t("Forma"))
                        .value(f.orient.clone())
                        .option("", t("Cualquier forma"))
                        .option("landscape", t("Horizontales"))
                        .option("portrait", t("Verticales"))
                        .option("square", t("Cuadradas"))
                        .on_change(move |v, _, cx| {
                            let v = v.to_string();
                            b.update(cx, |m, cx| m.set_photo_filter("orient", &v, cx))
                        }),
                )
                .child(
                    Select::new("lib-minpx", TAB_ACTIONS + 16, t("Resolución mínima"))
                        .value(SharedString::from(f.min_px.to_string()))
                        .option("0", t("Cualquier tamaño"))
                        .option("1080", t("1080p o más"))
                        .option("1440", t("1440p o más"))
                        .option("2160", t("4K o más"))
                        .on_change(move |v, _, cx| {
                            let v = v.to_string();
                            c.update(cx, |m, cx| m.set_photo_filter("minpx", &v, cx))
                        }),
                )
                .child(
                    ColorFilter::new("lib-color", TAB_ACTIONS + 17, f.color)
                        .open(self.ph.color_open)
                        .on_open(move |_, cx| {
                            d.update(cx, |m, cx| {
                                m.ph.color_open = !m.ph.color_open;
                                cx.notify()
                            })
                        })
                        .on_pick(move |c, _, cx| {
                            let v = c.map(|c| format!("{c:06x}")).unwrap_or_default();
                            g.update(cx, |m, cx| m.set_photo_filter("color", &v, cx))
                        })
                        .on_dismiss(move |_, cx| {
                            h.update(cx, |m, cx| {
                                m.ph.color_open = false;
                                cx.notify()
                            })
                        }),
                );
        }
        row.child(
                Select::new("lib-sort", TAB_ACTIONS + 20, t("Ordenar"))
                    .value(f.sort.clone())
                    .option("new", t("Más recientes"))
                    .option("old", t("Más antiguas"))
                    .option("name", t("Nombre"))
                    .option("size", t("Tamaño"))
                    .on_change(move |v, _, cx| {
                        let v = v.to_string();
                        k.update(cx, |m, cx| m.set_photo_filter("sort", &v, cx))
                    }),
            )
            .into_any_element()
    }

    /// `#selbar` for photos: «n seleccionadas», ♥, «Etiquetar…», ⋯, «Eliminar», «Listo».
    fn render_photo_selbar(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let n = self.ph.selected.len();
        let none = n == 0;
        let count = bakin_core::i18n::tn("{n} seleccionada", "{n} seleccionadas", n as i64, &[]);
        let tab = TAB_ACTIONS + 50;
        let favs = !none && self.ph.items.iter().filter(|p| self.ph.selected.contains(&p.id)).all(|p| p.fav);
        let e = || cx.entity();
        let (a, b, c, d, f) = (e(), e(), e(), e(), e());
        let bar = ActionBar::new("selbar", count)
            .action(Action::new("sel-fav", tab, if favs { t("Quitar ♥") } else { t("♥ Favorita") }).on_click(move |_, _, cx| {
                a.update(cx, |m, cx| {
                    let ids = m.photo_selected_ids();
                    m.photos_set_favorite(ids, !favs, cx)
                })
            }))
            .action(Action::new("sel-tag", tab + 1, t("Etiquetar…")).on_click(move |_, w, cx| {
                b.update(cx, |m, cx| {
                    let ids = m.photo_selected_ids();
                    m.photos_open_tags(ids, w, cx)
                })
            }))
            .icon(IconButton::new("sel-more", tab + 2, IconKind::More, t("Más acciones")).on_click(move |_, _, cx| {
                c.update(cx, |m, cx| {
                    m.ph.menu = if m.ph.menu == Some(PhotoMenu::SelMore) { None } else { Some(PhotoMenu::SelMore) };
                    m.photos_publish();
                    cx.notify()
                })
            }))
            .action(Action::new("sel-delete", tab + 3, t("Eliminar")).danger().on_click(move |_, w, cx| {
                d.update(cx, |m, cx| {
                    let ids = m.photo_selected_ids();
                    m.photos_ask_delete(ids, w, cx)
                })
            }))
            .action(Action::new("sel-done", tab + 4, t("Listo")).primary().on_click(move |_, _, cx| f.update(cx, |m, cx| m.photos_exit_selecting(cx))));
        let mut wrap = div().relative().mt(px(tokens::SP_10)).child(bar);
        if self.ph.menu == Some(PhotoMenu::SelMore) {
            let all = n == self.ph.items.len();
            let (a, b, c, d) = (e(), e(), e(), e());
            let mut menu = Menu::new("sel-menu", TAB_MENU);
            if !all {
                menu = menu.item(MenuItem::new("sel-all", t("Seleccionar todo"), move |_, cx| a.update(cx, |m, cx| m.photos_select_all(cx))));
            }
            menu = menu
                .item(
                    MenuItem::new("sel-unfav", t("Quitar ♥"), move |_, cx| {
                        b.update(cx, |m, cx| {
                            let ids = m.photo_selected_ids();
                            m.photos_set_favorite(ids, false, cx)
                        })
                    })
                    .disabled(none),
                )
                .item(
                    MenuItem::new("sel-none", t("No seleccionar ninguna"), move |_, cx| {
                        c.update(cx, |m, cx| {
                            m.ph.selected.clear();
                            m.ph.menu = None;
                            m.photos_publish();
                            cx.notify()
                        })
                    })
                    .disabled(none),
                )
                .on_dismiss(move |_, cx| {
                    d.update(cx, |m, cx| {
                        if m.ph.menu == Some(PhotoMenu::SelMore) {
                            m.ph.menu = None;
                        }
                        cx.notify()
                    })
                });
            wrap = wrap.child(div().absolute().right(px(120.)).bottom_0().size_0().child(under(menu)));
        }
        wrap.into_any_element()
    }

    /// The grid: rows of 16:9 tiles, virtual (thousands of photos stay smooth).
    fn render_photo_grid(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        if self.ph.items.is_empty() {
            return self.render_photo_empty(cx);
        }
        let items = self.ph.items.clone();
        let cols = self.ph.cols.max(1);
        let w = self.photo_width(window);
        let tile_w = ((w - (cols as f32 - 1.0) * TILE_GAP) / cols as f32).floor();
        let selecting = self.ph.selecting;
        let selected = Rc::new(self.ph.selected.clone());
        let shown = Rc::new(self.ph.shown.clone());
        // a tile's tooltip would sit over the menu or the viewer (GPUI keeps a tooltip whose
        // element got covered after it showed): none while something is over the grid (B13)
        let quiet = self.ph.menu.is_some() || self.ph.viewer.is_some() || self.ph.framing.is_some() || self.ph.redl.is_some() || self.dialog.is_some() || self.ph.color_open;
        let me = cx.entity();
        let el = list(self.ph.list.clone(), move |r, _window, _cx| {
            let mut row = div().flex().gap(px(TILE_GAP)).pb(px(TILE_GAP));
            for i in r * cols..((r + 1) * cols).min(items.len()) {
                let p = &items[i];
                let (a, b, c) = (me.clone(), me.clone(), me.clone());
                let mons = shown.get(&p.path.to_lowercase()).cloned().unwrap_or_default();
                let tip: SharedString = {
                    let dims = p.dims.map(|(w, h)| format!(" · {w}×{h}")).unwrap_or_default();
                    let tags = if p.tags.is_empty() { String::new() } else { format!("\n#{}", p.tags.iter().map(|t| t.to_string()).collect::<Vec<_>>().join(" #")) };
                    format!("{}\n{}{dims} · {}{tags}", p.name, t(kind_label(&p.kind)), super::music_more::bytes_text(p.size as f64)).into()
                };
                row = row.child(
                    div().id(SharedString::from(format!("ph-{i}-wrap"))).when(!quiet, |d| d.tooltip(crate::components::hint(tip))).child(
                        PhotoTile::new(SharedString::from(format!("ph-{i}")), TAB_LIST + 10 + i as isize, p.thumb.clone().unwrap_or_default(), p.name.clone(), tile_w)
                            .size_label(p.size_label())
                            .fav(p.fav)
                            .wallpaper(mons)
                            .selecting(selecting)
                            .selected(selected.contains(&p.id))
                            .on_click(move |e, _, cx| {
                                let m = e.modifiers();
                                let n = e.click_count();
                                a.update(cx, |me, cx| me.tile_click_n(i, m.control, m.shift, false, n, cx))
                            })
                            .on_tick(move |_, _, cx| b.update(cx, |me, cx| me.tile_click(i, false, false, true, cx)))
                            .on_menu(move |at, _, cx| c.update(cx, |me, cx| me.open_tile_menu(i, at, cx))),
                    ),
                );
            }
            row.into_any_element()
        })
        .size_full();
        div()
            .id("lib-grid")
            .flex_1()
            .min_h(px(0.))
            .size_full()
            .relative()
            .child(el)
            .child(registry::overlay(Meta::new("lib-grid", Role::Region).label(t("Archivos"))))
            .into_any_element()
    }

    /// Each empty list says why and what to do (C112).
    fn render_photo_empty(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let filtered = self.ph.filters.active() > 0 || !self.photos.tags.is_empty();
        let me = cx.entity();
        let e = if !self.photos.q.is_empty() {
            EmptyState::new("lib-empty", bakin_core::i18n::tr_vars("No tienes nada de «{q}»", &[("q", &self.photos.q)])).text(t("Esta búsqueda es de tu biblioteca: prueba con otras palabras o con un tag."))
        } else if filtered {
            EmptyState::new("lib-empty", t("Nada coincide con el filtro")).text(t("Prueba quitando algún filtro.")).action(Chip::new("lib-empty-clear", TAB_LIST, t("Quitar los filtros")).text_size(tokens::FS_16, 40.0).on_click(move |_, _, cx| me.update(cx, |m, cx| m.clear_photo_filters(cx))))
        } else if self.photos_scope() == "favorites" {
            EmptyState::new("lib-empty", t("Todavía no tienes favoritas")).text(t("Abre una imagen y toca el ♥, o selecciona varias y usa «♥ Favorita»."))
        } else {
            // the web's words and buttons (B13): the main one filled, «Agregar una carpeta…» plain; at the
            // empty card's 16 px like Música's (`.gm-chip` inherits the font; B13 final, C847)
            let (a, b) = (me.clone(), me.clone());
            EmptyState::new("lib-empty", t("Tu biblioteca está vacía"))
                .text(t("Baja fondos de Wallhaven o agrega una carpeta tuya con fotos: Bakin no la mueve ni la cambia."))
                .action(Chip::new("lib-empty-dl", TAB_LIST, t("Bajar fondos de Wallhaven")).primary(true).text_size(tokens::FS_16, 40.0).on_click(move |_, _, cx| {
                    a.update(cx, |m, cx| m.open_pending(super::Pending::Hub { section: "wallhaven".into(), text: None }, cx))
                }))
                .action(Chip::new("lib-empty-folder", TAB_LIST + 1, t("Agregar una carpeta…")).plain(true).text_size(tokens::FS_16, 40.0).on_click(move |_, _, cx| b.update(cx, |m, cx| m.add_folder(cx))))
        };
        // `.gm-empty-art.photos-only`: the picture over every empty list of Imágenes
        div().flex_1().child(e.art(crate::components::IconKind::Picture)).into_any_element()
    }

    /// «Eliminadas» of Imágenes: restore or forget each one.
    fn render_photo_trash(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let items = self.ph.trash.clone();
        if items.is_empty() {
            // the picture too, like every empty list of Imágenes (B13 final, C842)
            return div()
                .flex_1()
                .child(
                    EmptyState::new("lib-empty", t("No hay nada eliminado"))
                        .art(crate::components::IconKind::Picture)
                        .text(t("Lo que elimines desde la biblioteca aparecerá aquí para poder recuperarlo.")),
                )
                .into_any_element();
        }
        let mut col = div().id("ptrash").flex().flex_col().gap(px(tokens::SP_8)).overflow_y_scroll().child(Label::new("trash-hint", t("Están en la Papelera de Windows: «Restaurar» las devuelve a su lugar.")).muted().size(tokens::FS_12));
        for (i, d) in items.iter().enumerate() {
            let rid: SharedString = format!("ptrash-{i}").into();
            let tab = TAB_LIST + 10 + 2 * i as isize;
            let (a, b) = (cx.entity(), cx.entity());
            let (i1, i2) = (d.id.clone(), d.id.clone());
            col = col.child(
                div()
                    .id(rid.clone())
                    .flex()
                    .items_center()
                    .gap(px(tokens::SP_12))
                    .px(px(tokens::SP_12))
                    .py(px(tokens::SP_8))
                    .rounded(px(tokens::R_16))
                    .bg(color(tokens::C_FILL_2))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w(px(0.))
                            .child(div().overflow_hidden().whitespace_nowrap().text_ellipsis().font_weight(gpui::FontWeight::SEMIBOLD).child(d.name.clone()))
                            .child(div().overflow_hidden().whitespace_nowrap().text_ellipsis().text_size(px(tokens::FS_12)).text_color(color(tokens::GM_INK_MUTED)).child(d.meta.clone())),
                    )
                    .child(Chip::new(format!("{rid}-restore"), tab, t("Restaurar")).disabled(!d.in_bin).on_click(move |_, _, cx| {
                        let id = i1.clone();
                        a.update(cx, |m, cx| m.photo_trash_restore(id, cx))
                    }))
                    .child(Chip::new(format!("{rid}-forget"), tab + 1, t("Quitar de la lista")).plain(true).on_click(move |_, _, cx| {
                        let id = i2.clone();
                        b.update(cx, |m, cx| m.photo_trash_forget(id, cx))
                    })),
            );
        }
        col.into_any_element()
    }

    // ------------------------------------------------------------------ over everything

    /// The tile's menu, the viewer, «Ajustar encuadre…» and «Volver a bajar en otra medida…».
    pub fn render_photo_overlays(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut out = vec![];
        if self.view != super::View::Photos {
            return out;
        }
        if let Some(v) = self.render_viewer(window, cx) {
            out.push(v);
        }
        if let Some(m) = self.render_tile_menu(cx) {
            out.push(m);
        }
        if let Some(f) = self.render_framing(cx) {
            out.push(f);
        }
        if let Some(r) = self.render_redownload(cx) {
            out.push(r);
        }
        out
    }

    fn render_tile_menu(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let Some(PhotoMenu::Tile { at, index, monitors, lock }) = self.ph.menu.clone() else { return None };
        let p = self.ph.items.get(index)?.clone();
        let fav = p.fav;
        let mut cm = ContextMenu::new("ph-menu", TAB_MENU, at)
            .item(MenuItem::plain("ph-menu-fav", if fav { t("Quitar ♥") } else { t("♥ Favorita") }))
            .item(MenuItem::plain("ph-menu-tag", t("Etiquetar…")))
            .item(MenuItem::plain("ph-menu-reveal", t("Mostrar en la carpeta")))
            .item(MenuItem::plain("ph-menu-delete", t("Eliminar")));
        if p.wallhaven().is_some() {
            let queues = self.library.queues("wh_queue");
            let mut it = MenuItem::plain("ph-menu-redl", t("Volver a bajar en otra medida…")).disabled(!queues);
            if !queues {
                it = it.second_line(t("Necesita la cola de descargas de esta ventana"));
            }
            cm = cm.item(it);
        }
        if p.is_image() && !monitors.is_empty() {
            cm = cm.separator().label(t("Poner de fondo en"));
            for m in &monitors {
                cm = cm.item(MenuItem::plain(SharedString::from(format!("ph-menu-mon-{}", m.number)), m.label()));
            }
            // a line before each group, like the web's menu (B13)
            if monitors.len() > 1 {
                cm = cm.separator().item(MenuItem::plain("ph-menu-all", t("Todos los monitores")));
            }
            cm = cm.separator().item(MenuItem::plain("ph-menu-frame", t("Ajustar encuadre…")));
            if lock {
                cm = cm.separator().item(MenuItem::plain("ph-menu-lock", t("Pantalla de bloqueo")));
            }
        }
        let (a, b) = (cx.entity(), cx.entity());
        let mons = monitors.clone();
        Some(
            cm.on_pick(move |id, w, cx| {
                let id = id.to_string();
                let mons = mons.clone();
                a.update(cx, |m, cx| {
                    let pid = m.ph.items.get(index).map(|p| p.id.to_string()).unwrap_or_default();
                    match id.as_str() {
                        "ph-menu-fav" => m.photos_set_favorite(vec![pid], !fav, cx),
                        "ph-menu-tag" => m.photos_open_tags(vec![pid], w, cx),
                        "ph-menu-reveal" => m.photo_reveal(index, cx),
                        "ph-menu-delete" => m.photos_ask_delete(vec![pid], w, cx),
                        "ph-menu-redl" => m.open_redownload(index, mons, cx),
                        "ph-menu-all" => m.photo_wallpaper(index, None, cx),
                        "ph-menu-frame" => m.open_framing(index, mons, cx),
                        "ph-menu-lock" => m.photo_lockscreen(index, cx),
                        other => {
                            if let Some(n) = other.strip_prefix("ph-menu-mon-").and_then(|n| n.parse().ok()) {
                                m.photo_wallpaper(index, Some(n), cx)
                            }
                        }
                    }
                })
            })
            .on_dismiss(move |_, cx| {
                b.update(cx, |m, cx| {
                    if matches!(m.ph.menu, Some(PhotoMenu::Tile { .. })) {
                        m.ph.menu = None;
                    }
                    m.photos_publish();
                    cx.notify()
                })
            })
            .into_any_element(),
        )
    }

    /// The viewer, over the whole window (`#viewer`): the picture decoded at the size drawn.
    fn render_viewer(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let v = self.ph.viewer.clone()?;
        let p: Photo = self.ph.items.get(v.index)?.clone();
        let vp = window.viewport_size();
        let (vw, vh) = (f32::from(vp.width), f32::from(vp.height));
        // `#viewer` is a gm-dialog (B13): a panel of frosted glass min(1400px, 96vw) wide, 19 px
        // from the top and the bottom, 8 px of padding, the stage inside it
        let (panel_w, panel_h) = ((vw * 0.96).min(1400.0).floor(), (vh - 38.0).max(216.0));
        let (aw, ah) = (panel_w - 2.0 * tokens::SP_8, panel_h - 2.0 * tokens::SP_8);
        let size = p.dims.map(|(w, h)| (w as f32, h as f32)).unwrap_or((16.0, 9.0));
        let col = self.library.collections().into_iter().find(|c| c.id == p.col).map(|c| c.name.to_string()).unwrap_or_default();
        let mut meta: Vec<SharedString> = vec![];
        if !col.is_empty() {
            meta.push(col.into());
        }
        let mut what = vec![t(kind_label(&p.kind)).to_string()];
        if let Some((w, h)) = p.dims {
            what.push(format!("{w}×{h}"));
        }
        what.push(super::music_more::bytes_text(p.size as f64));
        meta.push(what.join(" · ").into());
        if let Some(l) = wallhaven_line(&p) {
            meta.push(l.into());
        }
        meta.push(super::music::date_text(p.date as f64));
        let me = cx.entity();
        let wake = cx.entity();
        let viewer = PhotoViewer::new("viewer", TAB_VIEWER, p.thumb.clone().unwrap_or_default(), size, p.name.clone())
            .at(v.index, self.ph.items.len())
            .fav(p.fav)
            .details(v.details)
            .idle(v.idle)
            .meta(meta)
            .tags(p.tags.clone())
            .area(aw, ah)
            .own_size(p.dims)
            .on_action(move |a, w, cx| me.update(cx, |m, cx| m.viewer_action(a, w, cx)));
        // the dialog's glass, as Apariencia has it (components::Dialog): in Cristal its frost stays
        // whole and it stands on the base colour, so the grid doesn't show through around the
        // picture (B13 final, C849, as C812/C772 for dialogs); Sobrio keeps the 88 % tint (C840)
        let [frost, skin] = crate::components::glass::overlay_layers(tokens::R_24, 18.0, true, cx);
        let backed = crate::components::glass::panel_backed(cx);
        let panel = div()
            .relative()
            .w(px(panel_w))
            .h(px(panel_h))
            .p(px(tokens::SP_8))
            .rounded(px(tokens::R_24))
            .shadow(crate::components::lift())
            .when(backed, |d| d.child(div().absolute().top_0().left_0().size_full().rounded(px(tokens::R_24)).bg(color(tokens::C_BASE))))
            .child(frost)
            .child(skin)
            .child(viewer);
        Some(
            div()
                .id("viewer-layer")
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                // gm-dialog's dim
                .bg(color(0x00000059))
                .occlude()
                .on_mouse_move(move |_, _, cx| wake.update(cx, |m, cx| m.viewer_wake(cx)))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(panel)
                .into_any_element(),
        )
    }

    /// «Ajustar encuadre…»: the box the shape of the chosen monitor, dragged or moved by arrows.
    fn render_framing(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let f = self.ph.framing.clone()?;
        let p = self.ph.items.get(f.index)?.clone();
        let m = f.monitors.get(f.monitor)?.clone();
        let (pw, ph) = p.dims.map(|(w, h)| (w as f32, h as f32)).unwrap_or((16.0, 9.0));
        let s = (520.0 / pw).min(320.0 / ph);
        let (w, h) = ((pw * s).round(), (ph * s).round());
        let ar = m.w as f32 / m.h.max(1) as f32;
        let e = || cx.entity();
        let (a, b, c, d, g, k) = (e(), e(), e(), e(), e(), e());
        let mut d_ = Dialog::new("dlg-frame", t("Ajustar encuadre"));
        if f.monitors.len() > 1 {
            let opts: Vec<(SharedString, SharedString)> = f.monitors.iter().enumerate().map(|(i, m)| (SharedString::from(i.to_string()), m.label())).collect();
            d_ = d_.body(Segmented::new("frame-mon", 600, t("Monitor"), opts, SharedString::from(f.monitor.to_string())).on_change(move |v, _, cx| {
                let i: usize = v.parse().unwrap_or(0);
                a.update(cx, |m, cx| {
                    if let Some(fr) = m.ph.framing.as_mut() {
                        fr.monitor = i;
                        fr.focus = fr.focus_for(i);
                    }
                    m.photos_publish();
                    cx.notify()
                })
            }));
        }
        d_ = d_
            .width(560.0 + 2.0 * tokens::SP_24)
            .body(div().flex().justify_center().child(CropBox::new("frame", 610, p.thumb.clone().unwrap_or_default(), w, h, ar).focus(f.focus).on_move(move |fo, _, cx| {
                b.update(cx, |m, cx| {
                    if let Some(fr) = m.ph.framing.as_mut() {
                        fr.focus = fo;
                    }
                    m.photos_publish();
                    cx.notify()
                })
            })))
            .body(Label::new("frame-hint", t(CropBox::hint(w, h, ar))).muted().size(tokens::FS_12))
            .button(Chip::new("frame-center", 620, t("Centrar")).plain(true).on_click(move |_, _, cx| {
                c.update(cx, |m, cx| {
                    if let Some(fr) = m.ph.framing.as_mut() {
                        fr.focus = (0.5, 0.5);
                    }
                    cx.notify()
                })
            }))
            .button(Chip::new("frame-cancel", 621, t("Cancelar")).plain(true).on_click(move |_, _, cx| {
                d.update(cx, |m, cx| {
                    m.ph.framing = None;
                    cx.notify()
                })
            }))
            .button(Button::new("frame-ok", 622, bakin_core::i18n::tr_vars("Poner de fondo en el monitor {number}", &[("number", &m.number)])).primary(true).on_click(move |_, _, cx| g.update(cx, |m, cx| m.framing_apply(cx))))
            .on_cancel(move |_, cx| {
                k.update(cx, |m, cx| {
                    m.ph.framing = None;
                    m.photos_publish();
                    cx.notify()
                })
            });
        Some(d_.into_any_element())
    }

    /// «Volver a bajar en otra medida…» (rule 2): another size lives beside the ones you have;
    /// the same size asks «¿Reemplazarlo?» once.
    fn render_redownload(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let r = self.ph.redl.clone()?;
        let e = || cx.entity();
        let (a, b, c, d, g, k, l) = (e(), e(), e(), e(), e(), e(), e());
        let have: Vec<String> = r.have.iter().map(|s| bakin_core::wallhaven::size_label(bakin_core::wallhaven::Size::parse(s))).collect();
        let mut dlg = Dialog::new("dlg-redl", t("Volver a bajar en otra medida"))
            .body(Label::new("redl-have", bakin_core::i18n::tr_vars("Fondo {id} · ya lo tienes en {sizes}", &[("id", &r.id), ("sizes", &have.join(", "))])).wrap().size(tokens::FS_13))
            .body(Label::new("redl-hint", t("Las medidas distintas conviven: bajar otra no toca la que ya tienes. Se hace a partir del original de Wallhaven, nunca más grande.")).wrap().muted().size(tokens::FS_12));
        let mut ss = Select::new("redl-size", 700, t("Medida")).value(r.size.clone());
        for (v, n) in &r.sizes {
            let mark = if r.have.iter().any(|h| h == v.as_ref()) { format!("{n} · {}", t("ya la tienes")) } else { n.to_string() };
            ss = ss.option(v.clone(), mark);
        }
        let ms = Select::new("redl-mode", 701, t("Modo")).value(r.mode.clone()).option("fill", t("Llenar (recorta)")).option("whole", t("Entera (con bandas)"));
        dlg = dlg.body(
            div()
                .flex()
                .flex_wrap()
                .gap(px(tokens::SP_8))
                .child(ss.on_change(move |v, _, cx| {
                    let v = v.clone();
                    a.update(cx, |m, cx| {
                        if let Some(x) = m.ph.redl.as_mut() {
                            x.size = v;
                            x.asking = false;
                        }
                        m.photos_publish();
                        cx.notify()
                    })
                }))
                .child(ms.on_change(move |v, _, cx| {
                    let v = v.clone();
                    b.update(cx, |m, cx| {
                        m.prefs.set("wh.mode", &v);
                        if let Some(x) = m.ph.redl.as_mut() {
                            x.mode = v;
                        }
                        cx.notify()
                    })
                })),
        );
        // «Llenar» cutting more than 15 % of this picture: said before asking for it
        if let (Some(sz), Some((ow, oh))) = (bakin_core::wallhaven::Size::parse(&r.size), r.photo.dims.filter(|_| r.photo.wallhaven().is_some_and(|(_, s)| s.is_none()))) {
            let loss = bakin_core::wallhaven::crop_loss(ow, oh, sz.w, sz.h);
            if r.mode.as_ref() == "fill" && loss > bakin_core::wallhaven::CROP_WARN {
                dlg = dlg.body(Label::new("redl-crop", bakin_core::i18n::tr_vars("Llenar recorta {p} % de la imagen: «Entera» la deja completa con bandas.", &[("p", &((loss * 100.0).round() as i64))])).wrap().size(tokens::FS_12));
            }
            if ow < sz.w && oh < sz.h {
                dlg = dlg.body(Label::new("redl-small", t("El original es más chico que esa medida: queda el original, nunca se agranda.")).wrap().muted().size(tokens::FS_12));
            }
        }
        if r.asking {
            let size = bakin_core::wallhaven::size_label(bakin_core::wallhaven::Size::parse(&r.size));
            dlg = dlg
                .body(Label::new("redl-ask", bakin_core::i18n::tr_vars("Ya tienes este fondo en {size}. ¿Reemplazarlo?", &[("size", &size)])).wrap().weight(gpui::FontWeight::SEMIBOLD))
                .body(Label::new("redl-ask-hint", t("Reemplazar manda el archivo anterior a la Papelera y conserva sus tags y su favorito.")).wrap().muted().size(tokens::FS_12))
                .button(Chip::new("redl-no", 710, t("No")).plain(true).on_click(move |_, _, cx| {
                    c.update(cx, |m, cx| {
                        m.ph.redl = None;
                        m.photos_publish();
                        cx.notify()
                    })
                }))
                .button(Button::new("redl-replace", 711, t("Reemplazar")).primary(true).on_click(move |_, _, cx| d.update(cx, |m, cx| m.redownload_go("replace", cx))));
        } else {
            dlg = dlg
                .button(Chip::new("redl-cancel", 710, t("Cancelar")).plain(true).on_click(move |_, _, cx| {
                    g.update(cx, |m, cx| {
                        m.ph.redl = None;
                        m.photos_publish();
                        cx.notify()
                    })
                }))
                .button(Button::new("redl-go", 711, t("Descargar")).primary(true).on_click(move |_, _, cx| k.update(cx, |m, cx| m.redownload_go("ask", cx))));
        }
        Some(
            dlg.on_cancel(move |_, cx| {
                l.update(cx, |m, cx| {
                    m.ph.redl = None;
                    m.photos_publish();
                    cx.notify()
                })
            })
            .into_any_element(),
        )
    }
}
