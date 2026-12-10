//! The kit's samples: the gallery section for the rest of the glass-midas components, and the
//! **stage** that shows one sample alone on Bakin's flat base for the comparison with the web
//! (`bakin --kit-shots`, `desktop/gui/reference`). The same builder draws both, so what's
//! compared is what the gallery shows. Generated content only: made-up names and numbers.
//!
//! A sample has a fixed logical size ([`sample_size`]) and a few states ([`states`]): at rest, the
//! pointer over one control, and keyboard focus on one control. The web page of the sample
//! (`reference/<name>.html?hover=<id>` / `?focus=<id>`) shows the same states with the same ids.

use gpui::{div, prelude::*, px, AnyElement, App, Context, Entity, FontWeight, IntoElement, Render, SharedString, Window};
use gpui_kit::component::input::InputState;

use crate::components::{
    Action, ActionBar, Badge, Check, CheckState, Chip, CodeInline, EmptyState, Field, FieldLabel, IconButton, IconKind,
    InputGroup, Kbd, Link, Log, LogLine, Meter, Note, Popover, Quantity, ScrollArea, Search, SearchResult, Segmented,
    Select, Slider, Stat, StatGrid, Tabs, Toggle, ToggleRow, Tone,
};
use crate::components::kit::lh;
use crate::{color, registry, tokens};

/// Every sample, in gallery order (and the file names under `reference/`).
pub const NAMES: &[&str] = &[
    "select", "slider", "toggle", "check", "quantity", "field", "badge", "meter", "tabs", "search", "popover",
    "tooltip", "stat", "empty", "note", "log", "actionbar", "inline", "scrollbar",
];

/// One state a sample is shot in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ShotState {
    Rest,
    /// The pointer over this test id (a synthetic move inside Bakin's own window: the real
    /// mouse never moves).
    Hover(&'static str),
    /// Keyboard focus on this test id (focus moved inside the window: the foreground doesn't).
    Focus(&'static str),
}

impl ShotState {
    /// `rest`, `hover`, `focus`: the file suffix and the web page's query key.
    pub fn slug(&self) -> &'static str {
        match self {
            ShotState::Rest => "rest",
            ShotState::Hover(_) => "hover",
            ShotState::Focus(_) => "focus",
        }
    }
    pub fn target(&self) -> Option<&'static str> {
        match self {
            ShotState::Rest => None,
            ShotState::Hover(id) | ShotState::Focus(id) => Some(id),
        }
    }
}

/// The logical size of a sample's stage (the web page uses the same viewport).
pub fn sample_size(name: &str) -> (f32, f32) {
    match name {
        "select" => (520., 300.),
        "slider" => (520., 96.),
        "toggle" => (520., 210.),
        "check" => (520., 96.),
        "quantity" => (520., 80.),
        "field" => (520., 340.),
        "badge" => (520., 64.),
        "meter" => (520., 150.),
        "tabs" => (520., 140.),
        "search" => (520., 300.),
        "popover" => (520., 230.),
        "tooltip" => (520., 96.),
        "stat" => (520., 130.),
        "empty" => (520., 330.),
        "note" => (520., 250.),
        "log" => (520., 190.),
        "actionbar" => (680., 80.),
        "inline" => (520., 72.),
        "scrollbar" => (520., 190.),
        _ => (520., 240.),
    }
}

/// The states a sample is shot in.
pub fn states(name: &str) -> Vec<ShotState> {
    use ShotState::*;
    match name {
        "select" => vec![Rest, Hover("select-quality"), Focus("select-quality")],
        "slider" => vec![Rest, Hover("slider-seek"), Focus("slider-volume")],
        "toggle" => vec![Rest, Focus("toggle-on")],
        "check" => vec![Rest, Focus("check-on")],
        "quantity" => vec![Rest, Hover("quantity-quality-more"), Focus("quantity-quality")],
        "field" => vec![Rest, Hover("field-folder"), Focus("field-name")],
        "tabs" => vec![Rest, Focus("tabs-music")],
        "search" => vec![Rest, Focus("search-go")],
        "actionbar" => vec![Rest, Hover("sel-tag"), Focus("sel-done")],
        "inline" => vec![Rest, Hover("link-clear"), Focus("link-clear")],
        _ => vec![Rest],
    }
}

/// The gallery section title of each sample.
fn title(name: &str) -> &'static str {
    match name {
        "select" => "SELECT",
        "slider" => "SLIDER",
        "toggle" => "TOGGLE Y FILA DE AJUSTE",
        "check" => "CHECK",
        "quantity" => "CANTIDAD",
        "field" => "CAMPO, GRUPO Y ETIQUETA",
        "badge" => "INSIGNIAS",
        "meter" => "MEDIDOR",
        "tabs" => "PESTAÑAS Y SEGMENTADO",
        "search" => "BÚSQUEDA",
        "popover" => "POPOVER",
        "tooltip" => "AYUDA (TOOLTIP)",
        "stat" => "ESTADÍSTICAS",
        "empty" => "ESTADO VACÍO",
        "note" => "NOTA",
        "log" => "REGISTRO",
        "actionbar" => "BARRA DE SELECCIÓN",
        "inline" => "ENLACE, CÓDIGO Y TECLA",
        "scrollbar" => "BARRA DE DESPLAZAMIENTO",
        _ => "",
    }
}

/// The gallery's state for the kit's controls (made-up values).
pub struct Kit {
    /// `Some(name)`: the stage, only that sample on the flat base.
    only: Option<&'static str>,
    pub period: SharedString,
    pub quality: Option<SharedString>,
    pub seek: f32,
    pub volume: f32,
    pub toggles: [bool; 2],
    pub rows: [bool; 2],
    /// How many times the rows' switches were changed (one press, one change: QA C960).
    pub row_changes: u32,
    pub checks: [CheckState; 3],
    pub image_quality: f64,
    pub tab: SharedString,
    pub view: SharedString,
    pub search_selected: usize,
    pub search_open: bool,
    pub popover_open: bool,
    pub clicks: usize,
    pub name: Entity<InputState>,
    pub folder: Entity<InputState>,
    pub user: Entity<InputState>,
    pub query: Entity<InputState>,
}

/// A song length for the seek sample: 3:20.
const SONG_SECS: f32 = 200.0;

fn mmss(secs: f32) -> SharedString {
    let s = secs.max(0.0).round() as u32;
    format!("{}:{:02}", s / 60, s % 60).into()
}

impl Kit {
    pub fn new(only: Option<&'static str>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let stage = only.is_some();
        Self {
            only,
            period: "month".into(),
            quality: None,
            seek: 300.0,
            volume: 80.0,
            toggles: [false, true],
            rows: [true, false],
            row_changes: 0,
            checks: [CheckState::Off, CheckState::On, CheckState::Some],
            image_quality: 90.0,
            tab: "music".into(),
            view: "music".into(),
            search_selected: 0,
            search_open: stage,
            popover_open: stage,
            clicks: 0,
            name: cx.new(|cx| InputState::new(window, cx).default_value("Para correr")),
            folder: cx.new(|cx| InputState::new(window, cx).placeholder("Busca una carpeta")),
            user: cx.new(|cx| InputState::new(window, cx).default_value("bakin-demo")),
            query: cx.new(|cx| InputState::new(window, cx).default_value("tea").placeholder("Ir a…")),
        }
    }

    fn stage(&self) -> bool {
        self.only.is_some()
    }

    fn sample(&mut self, name: &str, cx: &mut Context<Self>) -> AnyElement {
        let this = cx.entity();
        match name {
            "select" => self.select_sample(this),
            "slider" => self.slider_sample(this),
            "toggle" => self.toggle_sample(this),
            "check" => self.check_sample(this),
            "quantity" => self.quantity_sample(this),
            "field" => self.field_sample(),
            "badge" => badge_sample(),
            "meter" => meter_sample(),
            "tabs" => self.tabs_sample(this),
            "search" => self.search_sample(this),
            "popover" => self.popover_sample(this),
            "tooltip" => tooltip_sample(),
            "stat" => stat_sample(),
            "empty" => self.empty_sample(this),
            "note" => note_sample(),
            "log" => log_sample(),
            "actionbar" => self.actionbar_sample(this),
            "inline" => self.inline_sample(this),
            "scrollbar" => scrollbar_sample(),
            _ => div().into_any_element(),
        }
    }

    fn select_sample(&self, this: Entity<Self>) -> AnyElement {
        let set = |f: fn(&mut Kit, SharedString)| {
            let this = this.clone();
            move |v: &SharedString, _: &mut Window, cx: &mut App| this.update(cx, |k, cx| {
                f(k, v.clone());
                cx.notify();
            })
        };
        div()
            .flex()
            .gap(px(tokens::SP_16))
            .child(
                div().w(px(220.)).child(
                    Select::new("select-period", 101, "Período")
                        .option("week", "Semana")
                        .option("month", "Mes")
                        .option("year", "Año")
                        .option("all", "Todo")
                        .value(self.period.clone())
                        .initially_open(self.stage())
                        .on_change(set(|k, v| k.period = v)),
                ),
            )
            .child(
                div()
                    .w(px(220.))
                    .flex()
                    .flex_col()
                    .gap(px(tokens::SP_12))
                    .child({
                        let s = Select::new("select-quality", 102, "Calidad")
                            .placeholder("Elige una calidad")
                            .group("Audio")
                            .option("best", "La mejor")
                            .option("mp3", "MP3 320")
                            .group("Video")
                            .option("1080", "1080p")
                            .disabled_option("4k", "4K (no disponible)")
                            .on_change(set(|k, v| k.quality = Some(v)));
                        match &self.quality {
                            Some(q) => s.value(q.clone()),
                            None => s,
                        }
                    })
                    .child(Select::new("select-off", 103, "Tamaño").option("0", "Original").value("0").disabled(true)),
            )
            .into_any_element()
    }

    fn slider_sample(&self, this: Entity<Self>) -> AnyElement {
        let t1 = this.clone();
        let t2 = this.clone();
        div()
            .pt(px(32.))
            .flex()
            .items_center()
            .gap(px(tokens::SP_32))
            .child(
                Slider::new("slider-seek", 111, "Posición", self.seek, 0., 1000.)
                    .w(px(300.))
                    .hover_text(|v| mmss(v / 1000.0 * SONG_SECS))
                    .on_change(move |v, _, cx| t1.update(cx, |k, cx| {
                        k.seek = v;
                        cx.notify();
                    })),
            )
            .child(
                Slider::new("slider-volume", 112, "Volumen", self.volume, 0., 100.)
                    .w(px(104.))
                    .on_change(move |v, _, cx| t2.update(cx, |k, cx| {
                        k.volume = v;
                        cx.notify();
                    })),
            )
            .into_any_element()
    }

    fn toggle_sample(&self, this: Entity<Self>) -> AnyElement {
        let toggle = |i: usize, id: &'static str, tab: isize| {
            let this = this.clone();
            Toggle::new(id, tab, "Interruptor de muestra", self.toggles[i]).on_toggle(move |v, _, cx| this.update(cx, |k, cx| {
                k.toggles[i] = v;
                cx.notify();
            }))
        };
        let row = |i: usize, id: &'static str, tab: isize, title: &'static str, hint: &'static str| {
            let this = this.clone();
            ToggleRow::new(id, tab, title, self.rows[i]).hint(hint).on_toggle(move |v, _, cx| this.update(cx, |k, cx| {
                k.rows[i] = v;
                k.row_changes += 1;
                cx.notify();
            }))
        };
        div()
            .flex()
            .flex_col()
            .gap(px(tokens::SP_16))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(tokens::SP_16))
                    .child(toggle(0, "toggle-off", 121))
                    .child(toggle(1, "toggle-on", 122))
                    .child(Toggle::new("toggle-disabled", 123, "Interruptor apagado", true).disabled(true)),
            )
            .child(
                div()
                    .w(px(440.))
                    .flex()
                    .flex_col()
                    .gap(px(tokens::SP_12))
                    .child(row(0, "row-tray", 124, "Seguir con la ventana cerrada", "Si hay algo en cola, Bakin queda en la bandeja (junto al reloj) y sigue."))
                    .child(row(1, "row-notify", 125, "Avisos de Windows", "Cuando termina la cola o se pausa, si Bakin no está a la vista.")),
            )
            .into_any_element()
    }

    fn check_sample(&self, this: Entity<Self>) -> AnyElement {
        let check = |i: usize, id: &'static str, tab: isize, label: &'static str| {
            let this = this.clone();
            Check::new(id, tab, label, self.checks[i]).on_change(move |v, _, cx| this.update(cx, |k, cx| {
                k.checks[i] = v;
                cx.notify();
            }))
        };
        div()
            .flex()
            .items_center()
            .gap(px(tokens::SP_16))
            .child(check(0, "check-off", 131, "Elegir"))
            .child(check(1, "check-on", 132, "Elegido"))
            .child(check(2, "check-some", 133, "Algunos elegidos"))
            .child(Check::new("check-invalid", 134, "Falta elegir", CheckState::Off).invalid(true))
            .child(Check::new("check-disabled", 135, "No disponible", CheckState::On).disabled(true))
            .child(check(2, "check-all", 136, "Seleccionar todo").label())
            .into_any_element()
    }

    fn quantity_sample(&self, this: Entity<Self>) -> AnyElement {
        div()
            .flex()
            .items_center()
            .gap(px(tokens::SP_16))
            .child(
                Quantity::new("quantity-quality", 141, "Calidad de imagen", self.image_quality)
                    .range(1., 100.)
                    .step(5.)
                    .on_change(move |v, _, cx| this.update(cx, |k, cx| {
                        k.image_quality = v;
                        cx.notify();
                    })),
            )
            .child(Quantity::new("quantity-max", 144, "Copias", 100.).range(1., 100.))
            .child(Quantity::new("quantity-off", 147, "Hilos", 2.).range(1., 8.).disabled(true))
            .into_any_element()
    }

    fn field_sample(&self) -> AnyElement {
        div()
            .w(px(440.))
            .flex()
            .flex_col()
            .gap(px(tokens::SP_12))
            .child(
                Field::new("field-name-box", "Nombre de la playlist")
                    .control(InputGroup::new("field-name", 151, "Nombre de la playlist", &self.name))
                    .hint("Puedes cambiarlo después."),
            )
            .child(
                Field::new("field-folder-box", "Carpeta")
                    .control(InputGroup::new("field-folder", 152, "Carpeta", &self.folder).leading(IconKind::Search)),
            )
            .child(
                Field::new("field-user-box", "Usuario de Wallhaven")
                    .control(
                        InputGroup::new("field-user", 153, "Usuario de Wallhaven", &self.user)
                            .invalid(true)
                            .trailing(IconButton::new("field-user-clear", 154, IconKind::Close, "Borrar").size(40.).icon_size(20.)),
                    )
                    .error(Some("Ese usuario no existe en Wallhaven.".into())),
            )
            .child(FieldLabel::new("Formato").note("(opcional)"))
            .into_any_element()
    }

    fn tabs_sample(&self, this: Entity<Self>) -> AnyElement {
        let t1 = this.clone();
        let t2 = this.clone();
        let sv = |a: &'static str, b: &'static str| (SharedString::from(a), SharedString::from(b));
        div()
            .flex()
            .flex_col()
            .items_start()
            .gap(px(tokens::SP_16))
            .child(
                Tabs::new("tabs", 161, "Secciones", [sv("general", "General"), sv("music", "Música"), sv("images", "Imágenes"), sv("downloads", "Descargas")], self.tab.clone())
                    .on_change(move |v, _, cx| t1.update(cx, |k, cx| {
                        k.tab = v.clone();
                        cx.notify();
                    })),
            )
            .child(
                Segmented::new("view-kit", 165, "Vista", [sv("music", "Música"), sv("photos", "Imágenes")], self.view.clone())
                    .on_change(move |v, _, cx| t2.update(cx, |k, cx| {
                        k.view = v.clone();
                        cx.notify();
                    })),
            )
            .into_any_element()
    }

    fn search_sample(&self, this: Entity<Self>) -> AnyElement {
        let t1 = this.clone();
        let t2 = this.clone();
        let t3 = this.clone();
        let results = vec![
            SearchResult::new("Teardrop").text("Massive Attack · Mezzanine"),
            SearchResult::new("Team").text("Lorde · Pure Heroine"),
            SearchResult::new("Tear in My Heart").text("Twenty One Pilots · Blurryface"),
        ];
        let mut s = Search::new("search-go", 171, "Ir a", &self.query)
            .shortcut("Ctrl K")
            .on_select(move |i, _, cx| t1.update(cx, |k, cx| {
                k.search_selected = i;
                cx.notify();
            }))
            .on_pick(move |_, _, cx| t2.update(cx, |k, cx| {
                k.search_open = false;
                k.clicks += 1;
                cx.notify();
            }))
            .on_dismiss(move |_, cx| t3.update(cx, |k, cx| {
                k.search_open = false;
                cx.notify();
            }));
        if self.search_open {
            s = s.results(results, self.search_selected);
        }
        let reopen = this.clone();
        div()
            .w(px(380.))
            .child(s)
            .when(!self.search_open && !self.stage(), |d| {
                d.child(div().mt(px(tokens::SP_8)).child(Chip::new("search-reopen", 172, "Mostrar resultados").on_click(move |_, _, cx| {
                    reopen.update(cx, |k, cx| {
                        k.search_open = true;
                        cx.notify();
                    })
                })))
            })
            .into_any_element()
    }

    fn popover_sample(&self, this: Entity<Self>) -> AnyElement {
        let toggle = this.clone();
        let close = this.clone();
        div()
            .flex()
            .justify_center()
            .w(px(488.))
            .child(
                div()
                    .relative()
                    .child(Chip::new("popover-open", 181, "Color…").selected(self.popover_open).on_click(move |_, _, cx| {
                        toggle.update(cx, |k, cx| {
                            k.popover_open = !k.popover_open;
                            cx.notify();
                        })
                    }))
                    .when(self.popover_open, |d| {
                        d.child(
                            Popover::new("popover", "Color")
                                .on_dismiss(move |_, cx| close.update(cx, |k, cx| {
                                    k.popover_open = false;
                                    cx.notify();
                                }))
                                .child(
                                    div()
                                        .w(px(220.))
                                        .flex()
                                        .flex_col()
                                        .gap(px(tokens::SP_8))
                                        .child(div().text_size(px(tokens::FS_14)).line_height(lh(tokens::FS_14)).font_weight(FontWeight::SEMIBOLD).child("Filtrar por color"))
                                        .child(
                                            div().flex().gap(px(tokens::SP_6)).children(
                                                [0xcc3333ffu32, 0xffcc33ff, 0x77cc33ff, 0x0099ccff, 0x663399ff, 0xffffffff]
                                                    .into_iter()
                                                    .map(|c| div().size(px(24.)).rounded(px(tokens::R_PILL)).bg(color(c))),
                                            ),
                                        )
                                        .child(div().text_size(px(tokens::FS_12)).line_height(lh(tokens::FS_12)).text_color(color(tokens::GM_INK_MUTED)).child("Muestra las fotos con ese color.")),
                                ),
                        )
                    }),
            )
            .into_any_element()
    }

    fn empty_sample(&self, this: Entity<Self>) -> AnyElement {
        EmptyState::new("empty", "Nada por aquí")
            .art(IconKind::Music)
            .text("Baja música con «Descargar» arriba o agrega una carpeta tuya.")
            .action(Chip::new("empty-add", 191, "Agregar una carpeta…").on_click(move |_, _, cx| this.update(cx, |k, cx| {
                k.clicks += 1;
                cx.notify();
            })))
            .action(Chip::new("empty-download", 192, "Descargar").primary(true))
            .into_any_element()
    }

    fn actionbar_sample(&self, this: Entity<Self>) -> AnyElement {
        ActionBar::new("selbar", "3 seleccionadas")
            .action(Action::new("sel-queue", 201, "Agregar a la cola"))
            .action(Action::new("sel-fav", 202, "♥ Favorita"))
            .action(Action::new("sel-tag", 203, "Etiquetar…"))
            .icon(IconButton::new("sel-more", 204, IconKind::More, "Más acciones"))
            .action(Action::new("sel-delete", 205, "Eliminar").danger())
            .action(Action::new("sel-done", 206, "Listo").primary().on_click(move |_, _, cx| this.update(cx, |k, cx| {
                k.clicks += 1;
                cx.notify();
            })))
            .into_any_element()
    }

    fn inline_sample(&self, this: Entity<Self>) -> AnyElement {
        div()
            .flex()
            .items_center()
            .gap(px(tokens::SP_16))
            .child(Link::new("link-clear", 211, "Quitar filtro").on_click(move |_, _, cx| this.update(cx, |k, cx| {
                k.clicks += 1;
                cx.notify();
            })))
            .child(CodeInline::new("code-ytdlp", "yt-dlp --version"))
            .child(Kbd::new("kbd-search", "Ctrl K"))
            .into_any_element()
    }
}

fn badge_sample() -> AnyElement {
    div()
        .flex()
        .items_center()
        .gap(px(tokens::SP_8))
        .child(Badge::new("badge-neutral", "Pendiente"))
        .child(Badge::new("badge-info", "Nuevo").tone(Tone::Info))
        .child(Badge::new("badge-success", "Listo").tone(Tone::Success))
        .child(Badge::new("badge-warning", "En pausa").tone(Tone::Warning))
        .child(Badge::new("badge-danger", "Falló").tone(Tone::Danger))
        .into_any_element()
}

fn meter_sample() -> AnyElement {
    div()
        .w(px(320.))
        .flex()
        .flex_col()
        .gap(px(tokens::SP_12))
        .child(Meter::new("meter-62", "Progreso", Some(0.62)))
        .child(Meter::new("meter-ok", "Listo", Some(1.0)).tone(Tone::Success))
        .child(Meter::new("meter-warn", "Disco", Some(0.85)).tone(Tone::Warning))
        .child(Meter::new("meter-busy", "Buscando", None))
        .child(Meter::new("meter-label", "Descarga", Some(0.38)).text("38 %"))
        .into_any_element()
}

fn tooltip_sample() -> AnyElement {
    div()
        .flex()
        .flex_col()
        .items_start()
        .gap(px(tokens::SP_6))
        .child(IconButton::new("tip-more", 221, IconKind::More, "Más acciones"))
        .child(crate::components::tooltip_bubble("Más acciones".into()))
        .into_any_element()
}

fn stat_sample() -> AnyElement {
    StatGrid::new("stats", 3)
        .stat(Stat::new("stat-plays", "Reproducciones", "1.284"))
        .stat(Stat::new("stat-minutes", "Minutos", "5.902"))
        .stat(Stat::new("stat-songs", "Temas distintos", "312").tone(Tone::Success))
        .into_any_element()
}

fn note_sample() -> AnyElement {
    div()
        .w(px(440.))
        .flex()
        .flex_col()
        .gap(px(tokens::SP_8))
        .child(Note::new("note-info", "Bakin 1.2 trae la cola arrastrable y el modo mínimo nuevo.").tone(Tone::Info).heading("Hay una versión nueva"))
        .child(Note::new("note-warning", "Quedan 2 GB libres en el disco de la música.").tone(Tone::Warning))
        .child(Note::new("note-danger", "No se pudo conectar con Wallhaven. Reintentar.").tone(Tone::Danger))
        .into_any_element()
}

fn log_lines() -> Vec<LogLine> {
    vec![
        LogLine::new("18:02:11", "Cola: 3 descargas"),
        LogLine::new("18:02:12", "Bajando «Teardrop» (1/3)").tone(Tone::Info),
        LogLine::new("18:02:40", "Listo: Teardrop.m4a").tone(Tone::Success),
        LogLine::new("18:02:41", "Esperando: límite de Wallhaven (429)").tone(Tone::Warning),
        LogLine::new("18:03:05", "Falló: el enlace ya no existe").tone(Tone::Danger),
        LogLine::new("18:03:06", "Cola en pausa").tone(Tone::Neutral),
    ]
}

fn log_sample() -> AnyElement {
    div().w(px(440.)).child(Log::new("log").lines(log_lines())).into_any_element()
}

fn scrollbar_sample() -> AnyElement {
    let songs = [
        "Teardrop", "Angel", "Inertia Creeps", "Dissolved Girl", "Man Next Door", "Black Milk", "Mezzanine", "Group Four",
        "Exchange", "Risingson", "Protection", "Karmacoma",
    ];
    ScrollArea::new("scroll-songs")
        .w(px(300.))
        .h(px(150.))
        .children(songs.iter().enumerate().map(|(i, s)| {
            div()
                .flex_none()
                .px(px(tokens::SP_8))
                .h(px(28.))
                .flex()
                .items_center()
                .text_size(px(tokens::FS_13))
                .line_height(lh(tokens::FS_13))
                .child(SharedString::from(format!("{}. {s}", i + 1)))
        }))
        .into_any_element()
}

fn section(title: &'static str) -> impl IntoElement {
    div()
        .text_size(px(tokens::FS_11))
        .text_color(color(tokens::GM_INK_MUTED))
        .font_weight(FontWeight::SEMIBOLD)
        .child(title)
}

impl Render for Kit {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(name) = self.only {
            // a column that stretches its children, like the web page's block body
            return div().size_full().p(px(tokens::SP_16)).flex().flex_col().child(self.sample(name, cx)).into_any_element();
        }
        let mut col = div().flex().flex_col().gap(px(tokens::SP_12));
        for name in NAMES {
            col = col.child(section(title(name))).child(self.sample(name, cx));
        }
        col.into_any_element()
    }
}

/// The comparison's window content: Bakin's flat base (`--c-base`, no backdrop, no title bar)
/// and one sample. Records the registry like any Bakin window.
pub struct Stage {
    pub kit: Entity<Kit>,
}

impl Stage {
    pub fn new(name: &'static str, window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self { kit: cx.new(|cx| Kit::new(Some(name), window, cx)) }
    }
}

impl Render for Stage {
    fn render(&mut self, window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        registry::begin_frame(window);
        div()
            .size_full()
            .bg(color(tokens::C_BASE))
            .font(crate::components::ui_font())
            .text_color(color(tokens::GM_INK))
            .child(self.kit.clone())
    }
}

/// Opens the stage of one sample, **hidden** and without focus. Then [`place`] shows it off screen
/// at its size (outside any GPUI update: Windows sends the resize right away, and GPUI can only
/// take it when it isn't busy).
pub fn open_stage(name: &'static str, size: (f32, f32), cx: &mut App) -> gpui::Result<gpui::AnyWindowHandle> {
    let bounds = crate::window::centered(cx, size.0, size.1);
    let mut options = crate::window::options(bounds, "Bakin · comparación");
    options.window_min_size = None;
    options.show = false;
    let (handle, _) = gpui_kit::open_window(options, cx, move |window, cx| cx.new(|cx| Stage::new(name, window, cx)))?;
    Ok(handle)
}

/// Shows the stage window `hwnd` **off screen** at `at` (physical px, e.g. x = -8000) with a client
/// area of `size` logical px at `scale`, without activating it: nothing appears on the user's
/// screen and the foreground stays where it is. (GPUI only takes bounds inside a display, so it's
/// placed by hand: Bakin's own window, nobody else's.)
#[cfg(windows)]
pub fn place(hwnd: windows::Win32::Foundation::HWND, at: (i32, i32), size: (f32, f32), scale: f32) {
    use windows::Win32::Foundation::RECT;
    use windows::Win32::UI::WindowsAndMessaging::{GetClientRect, SetWindowPos, SWP_NOACTIVATE, SWP_NOZORDER, SWP_SHOWWINDOW};
    let (w, ht) = ((size.0 * scale).round() as i32, (size.1 * scale).round() as i32);
    unsafe {
        let _ = SetWindowPos(hwnd, None, at.0, at.1, w, ht, SWP_NOACTIVATE | SWP_NOZORDER | SWP_SHOWWINDOW);
        // the frameless window keeps invisible resize borders: grow it so the client area (what's
        // drawn and captured) is exactly the sample's size
        let mut c = RECT::default();
        if GetClientRect(hwnd, &mut c).is_ok() {
            let (dw, dh) = (w - (c.right - c.left), ht - (c.bottom - c.top));
            if dw != 0 || dh != 0 {
                let _ = SetWindowPos(hwnd, None, at.0, at.1, w + dw, ht + dh, SWP_NOACTIVATE | SWP_NOZORDER);
            }
        }
    }
}

/// Puts the stage in `state`: a synthetic pointer move over the target, or keyboard focus moved
/// to it (inside this window only). Returns false if the target isn't drawn.
pub fn apply(state: &ShotState, window: &mut Window, cx: &mut App) -> bool {
    let Some(id) = state.target() else { return true };
    let Some(node) = registry::find(window, id) else { return false };
    match state {
        ShotState::Hover(_) => {
            window.dispatch_event(
                gpui::PlatformInput::MouseMove(gpui::MouseMoveEvent {
                    position: node.bounds.center(),
                    pressed_button: None,
                    modifiers: Default::default(),
                }),
                cx,
            );
            true
        }
        ShotState::Focus(_) => {
            // keyboard modality (what shows the focus ring), then walk the tab order to it
            if let Ok(k) = gpui::Keystroke::parse("f24") {
                window.dispatch_event(
                    gpui::PlatformInput::KeyDown(gpui::KeyDownEvent { keystroke: k, is_held: false, prefer_character_input: false }),
                    cx,
                );
            }
            focus_on(id, window, cx)
        }
        ShotState::Rest => true,
    }
}

/// Moves keyboard focus to the element with `id` (its own focus handle, from the last frame).
pub fn focus_on(id: &str, window: &mut Window, cx: &mut App) -> bool {
    match registry::find(window, id).and_then(|n| n.focus) {
        Some(f) => {
            f.focus(window, cx);
            window.refresh();
            true
        }
        None => false,
    }
}
