//! Convertir's card and drop zone (`#cv-drop`, `.cv-card`): the whole card takes files dragged in
//! from Explorer; while they're held over it a 2 px inset ring (`--c-ink-dim`) says so. Its head
//! is «Convertir» with how many files and the owner's chips («Quitar todo», «Agregar archivos…»);
//! empty, it shows the glass-midas empty state («Arrastra archivos aquí»). The card is as tall
//! as the column (`.cv-card { min-height: … }`).

use std::path::PathBuf;
use std::rc::Rc;

use gpui::{div, point, prelude::*, px, AnyElement, App, BoxShadow, ExternalPaths, IntoElement, ParentElement, RenderOnce, SharedString, Window};

use crate::components::{EmptyState, IconKind, Label, Material, Surface};
use crate::registry::{self, Meta, Role};
use crate::{color, tokens};

type OnFiles = Rc<dyn Fn(Vec<PathBuf>, &mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct DropZone {
    test_id: SharedString,
    tab_index: isize,
    /// Drawn as if something were held over it (the comparison, and the native drag state).
    over: bool,
    title: SharedString,
    count: SharedString,
    chips: Option<AnyElement>,
    empty: bool,
    empty_text: (SharedString, SharedString),
    on_files: Option<OnFiles>,
    children: Vec<AnyElement>,
}

impl DropZone {
    pub fn new(test_id: impl Into<SharedString>, tab_index: isize) -> Self {
        Self {
            test_id: test_id.into(),
            tab_index,
            over: false,
            title: "Convertir".into(),
            count: SharedString::default(),
            chips: None,
            empty: true,
            empty_text: ("Arrastra archivos aquí".into(), "O usa «Agregar archivos…», o selecciona en la Biblioteca y toca «Convertir…». Imágenes, audio y video.".into()),
            on_files: None,
            children: Vec::new(),
        }
    }
    pub fn over(mut self, on: bool) -> Self {
        self.over = on;
        self
    }
    /// The card's title (`#cv-drop h2`).
    pub fn title(mut self, t: impl Into<SharedString>) -> Self {
        self.title = t.into();
        self
    }
    /// How many files, next to the title (`#cv-count`).
    pub fn count(mut self, t: impl Into<SharedString>) -> Self {
        self.count = t.into();
        self
    }
    /// The head's chips at the right.
    pub fn chips(mut self, el: AnyElement) -> Self {
        self.chips = Some(el);
        self
    }
    /// No files: the empty state shows (`#cv-empty`).
    pub fn empty(mut self, on: bool) -> Self {
        self.empty = on;
        self
    }
    pub fn empty_text(mut self, title: impl Into<SharedString>, text: impl Into<SharedString>) -> Self {
        self.empty_text = (title.into(), text.into());
        self
    }
    /// Files dropped on it (paths from Explorer).
    pub fn on_files(mut self, f: impl Fn(Vec<PathBuf>, &mut Window, &mut App) + 'static) -> Self {
        self.on_files = Some(Rc::new(f));
        self
    }
}

impl ParentElement for DropZone {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements)
    }
}

/// `.cv-card.drop-over`: `box-shadow: inset 0 0 0 2px var(--c-ink-dim)`.
fn ring() -> Vec<BoxShadow> {
    vec![BoxShadow { color: color(tokens::C_INK_DIM), offset: point(px(0.), px(0.)), blur_radius: px(0.), spread_radius: px(2.), inset: true }]
}

impl RenderOnce for DropZone {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let id = self.test_id.clone();
        let _ = self.tab_index;
        // `.card-head`: «Convertir» and its count (`.lib-heading`), the chips
        let heading = div()
            .flex()
            .items_baseline()
            .gap(px(tokens::SP_12))
            .min_w(px(0.))
            .child(Label::new(format!("{id}-title"), self.title.clone()).size(tokens::FS_16).weight(gpui::FontWeight::SEMIBOLD))
            .when(!self.count.is_empty(), |d| d.child(Label::new("cv-count", self.count.clone()).muted().size(tokens::FS_12)));
        let head = div().flex().items_center().justify_between().gap(px(tokens::SP_12)).min_w(px(0.)).child(heading).children(self.chips);
        // `.card h2` (16 px) wins over `.gm-empty`'s 1.125 rem, and the empty `ul.cv-list` before it
        // still takes the card's 12 px gap: the empty state sits one gap lower than right after the head
        let empty = self.empty.then(|| {
            div().pt(px(tokens::SP_12)).child(EmptyState::new(format!("{id}-empty"), self.empty_text.0.clone()).in_card().art(IconKind::Convert).text(self.empty_text.1.clone()))
        });
        let card = Surface::new(SharedString::from(format!("{id}-card")))
            .material(Material::Lite)
            .radius(28.0)
            .padding(tokens::SP_16)
            .size_full()
            .child(div().flex().flex_col().gap(px(tokens::SP_12)).min_w(px(0.)).child(head).children(empty).children(self.children));
        let mut zone = div()
            .id(id.clone())
            .relative()
            .flex()
            .flex_col()
            .flex_1()
            .w_full()
            .rounded(px(28.0))
            .child(card)
            .when(self.over, |d| d.child(div().absolute().top_0().left_0().size_full().rounded(px(28.0)).shadow(ring())))
            .drag_over::<ExternalPaths>(|s, _, _, _| s.shadow(ring()));
        if let Some(f) = self.on_files {
            zone = zone.on_drop(move |paths: &ExternalPaths, w, cx| f(paths.paths().to_vec(), w, cx));
        }
        zone.child(registry::overlay(Meta::new(id, Role::Region).label(self.empty_text.0)))
    }
}
