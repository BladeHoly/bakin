//! The music list's column heads (`musicHeader`, `.lib-row-head`): «Seleccionar todo» (on hover
//! of the list or while selecting; a dash when only some are ticked) and the columns, each one
//! sorting both ways (`COL_SORTS`): the first click, then the other way; ▲ when it goes up (A→Z,
//! shortest, oldest, lowest), ▼ when it comes down. A light line under it; it scrolls with the
//! list. In an ordered view (a playlist, the queue) the heads don't sort.

use std::rc::Rc;

use gpui::{div, prelude::*, px, App, FontWeight, IntoElement, RenderOnce, SharedString, Window};

use super::music_row::{grid, Cells, Columns};
use crate::components::{Check, CheckState};
use super::{tabular, REM};
use crate::components::{focus_handle, ui_font_weight};
use crate::registry::{self, Meta, Role};
use crate::{color, tokens};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SortColumn {
    Title,
    Artist,
    Album,
    Added,
    Duration,
    Format,
}

/// ▲ (going up: A→Z, shortest, oldest, lowest) or ▼.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SortOrder {
    Up,
    Down,
}

impl SortColumn {
    pub const ALL: [SortColumn; 6] =
        [SortColumn::Title, SortColumn::Artist, SortColumn::Album, SortColumn::Added, SortColumn::Duration, SortColumn::Format];

    pub fn label(self) -> &'static str {
        match self {
            SortColumn::Title => "Título",
            SortColumn::Artist => "Artista",
            SortColumn::Album => "Álbum",
            SortColumn::Added => "Agregada",
            SortColumn::Duration => "Duración",
            SortColumn::Format => "Formato",
        }
    }
    fn key(self) -> &'static str {
        match self {
            SortColumn::Title => "title",
            SortColumn::Artist => "artist",
            SortColumn::Album => "album",
            SortColumn::Added => "added",
            SortColumn::Duration => "duration",
            SortColumn::Format => "format",
        }
    }
    /// The first click's order (`COL_SORTS[col][0]`): «Agregada» starts with the newest, «Formato»
    /// with the best.
    pub fn first_order(self) -> SortOrder {
        match self {
            SortColumn::Added | SortColumn::Format => SortOrder::Down,
            _ => SortOrder::Up,
        }
    }
}

/// What a click on `col` does to the sort `now`: the same column flips, another starts at its first.
pub fn next_sort(now: Option<(SortColumn, SortOrder)>, col: SortColumn) -> (SortColumn, SortOrder) {
    match now {
        Some((c, o)) if c == col => (c, if o == SortOrder::Up { SortOrder::Down } else { SortOrder::Up }),
        _ => (col, col.first_order()),
    }
}

type OnSort = Rc<dyn Fn(SortColumn, SortOrder, &mut Window, &mut App)>;
type OnAll = Rc<dyn Fn(bool, &mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct ListHeader {
    test_id: SharedString,
    tab_index: isize,
    sort: Option<(SortColumn, SortOrder)>,
    /// Ordered view (playlist, queue): the heads show but don't sort.
    ordered: bool,
    all: CheckState,
    /// The pointer is over the list, or it's selecting: the select-all tick shows.
    show_check: bool,
    columns: Columns,
    /// «Más escuchadas» counts plays where the format goes.
    plays: bool,
    /// «Escuchadas hace poco» shows when each was played where «Agregada» goes (C925).
    listened: bool,
    on_sort: Option<OnSort>,
    on_select_all: Option<OnAll>,
}

impl ListHeader {
    /// Tab stops: the select-all tick at `tab_index`, the columns after it.
    pub fn new(test_id: impl Into<SharedString>, tab_index: isize) -> Self {
        Self {
            test_id: test_id.into(),
            tab_index,
            sort: None,
            ordered: false,
            all: CheckState::Off,
            show_check: false,
            columns: Columns::default(),
            plays: false,
            listened: false,
            on_sort: None,
            on_select_all: None,
        }
    }
    pub fn sort(mut self, sort: Option<(SortColumn, SortOrder)>) -> Self {
        self.sort = sort;
        self
    }
    pub fn ordered(mut self, on: bool) -> Self {
        self.ordered = on;
        self
    }
    pub fn all(mut self, state: CheckState) -> Self {
        self.all = state;
        self
    }
    pub fn show_check(mut self, on: bool) -> Self {
        self.show_check = on;
        self
    }
    pub fn columns(mut self, c: Columns) -> Self {
        self.columns = c;
        self
    }
    pub fn plays(mut self, on: bool) -> Self {
        self.plays = on;
        self
    }
    pub fn listened(mut self, on: bool) -> Self {
        self.listened = on;
        self
    }
    pub fn on_sort(mut self, f: impl Fn(SortColumn, SortOrder, &mut Window, &mut App) + 'static) -> Self {
        self.on_sort = Some(Rc::new(f));
        self
    }
    /// The select-all tick, with the new value (on = select every row).
    pub fn on_select_all(mut self, f: impl Fn(bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_select_all = Some(Rc::new(f));
        self
    }

    pub fn column_id(test_id: &str, col: SortColumn) -> SharedString {
        format!("{test_id}-{}", col.key()).into()
    }
}

impl RenderOnce for ListHeader {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        // the select-all tick
        let all_id: SharedString = format!("{}-all", self.test_id).into();
        // the kit's Check, hidden until the list is hovered or selecting (or it has the focus)
        let mut all = Check::new(all_id, self.tab_index, "Seleccionar todo", self.all).concealed(!self.show_check);
        if let Some(f) = self.on_select_all.clone() {
            all = all.on_change(move |s, w, cx| f(s == CheckState::On, w, cx));
        }
        let lead = div()
            .flex()
            .items_center()
            .justify_center()
            .size(px(tokens::HIT_MIN))
            .child(all);

        // the columns
        let mut tab = self.tab_index + 1;
        let mut head = |col: SortColumn, window: &mut Window, cx: &mut App| -> gpui::AnyElement {
            let id = ListHeader::column_id(&self.test_id, col);
            let focus = focus_handle(&id, tab, window, cx);
            let active = !self.ordered && self.sort.is_some_and(|(c, _)| c == col);
            // in the app's language (B13: the heads stayed in Spanish in English)
            let label = bakin_core::i18n::tr(match col {
                SortColumn::Format if self.plays => "Escuchado",
                SortColumn::Added if self.listened => "Escuchada",
                _ => col.label(),
            })
            .into_owned();
            let arrow = match self.sort {
                Some((c, o)) if active && c == col => {
                    if o == SortOrder::Up {
                        " ▲"
                    } else {
                        " ▼"
                    }
                }
                _ => "",
            };
            let text: SharedString = format!("{label}{arrow}").into();
            let hint: SharedString =
                if active { bakin_core::i18n::tr("Clic: al revés").into_owned().into() } else { bakin_core::i18n::tr_vars("Ordenar por {col}", &[("col", &label.to_lowercase())]).into() };
            let mut b = div()
                .id(id.clone())
                .accessibility_id(id.clone())
                .role(gpui::Role::Button)
                .aria_label(hint.clone())
                .aria_toggled(if active { gpui::Toggled::True } else { gpui::Toggled::False })
                .track_focus(&focus)
                .relative()
                .flex()
                .items_center()
                .when(col == SortColumn::Duration, |d| d.justify_end())
                .when(col == SortColumn::Title, |d| d.pl(px(2.8 * REM)))
                // the rows' format starts 10 px in (`MusicRow`): «Formato» over it, like the web (B13)
                .when(col == SortColumn::Format, |d| d.pl(px(tokens::SP_10)))
                .min_h(px(tokens::HIT_MIN))
                .py(px(tokens::SP_2))
                .w_full()
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .font(ui_font_weight(FontWeight::SEMIBOLD))
                .font_features(tabular())
                .text_size(px(tokens::FS_12))
                .line_height(px(16.))
                .text_color(color(if active { tokens::GM_INK } else { tokens::GM_INK_MUTED }))
                // inside the box: a GPUI shadow fills under this see-through button (C775)
                .when(crate::components::kit::focus_visible(&focus, window), |d| d.child(crate::components::kit::focus_ring_inset(tokens::R_8)))
                .child(text);
            if !self.ordered {
                b = b.cursor_pointer().hover(|s| s.text_color(color(tokens::GM_INK)));
                if let Some(f) = self.on_sort.clone() {
                    let now = self.sort;
                    b = b.on_click(move |_, w, cx| {
                        let (c, o) = next_sort(now, col);
                        f(c, o, w, cx)
                    });
                }
            }
            let el = b.child(registry::overlay(Meta::new(id, Role::Button).tab(tab, &focus).label(hint))).into_any_element();
            tab += 1;
            el
        };
        let title = head(SortColumn::Title, window, cx);
        let cells = Cells {
            artist: head(SortColumn::Artist, window, cx),
            album: head(SortColumn::Album, window, cx),
            added: head(SortColumn::Added, window, cx),
            duration: head(SortColumn::Duration, window, cx),
            format: head(SortColumn::Format, window, cx),
        };
        div()
            .id(self.test_id.clone())
            .accessibility_id(self.test_id.clone())
            .role(gpui::Role::Group)
            .aria_label("Ordenar por")
            .relative()
            .w_full()
            .px(px(tokens::SP_8))
            .pt(px(tokens::SP_6))
            .pb(px(tokens::SP_8))
            // `box-shadow: inset 0 -0.5px 0 --c-line`: half a pixel of the line, as 1 px at half
            .border_b_1()
            .border_color(color(0xffffff13))
            .child(grid(self.columns, lead, title, cells))
            .child(registry::overlay(Meta::new(self.test_id, Role::Region).label("Ordenar por")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_column_sorts_both_ways_from_its_own_first_order() {
        assert_eq!(next_sort(None, SortColumn::Title), (SortColumn::Title, SortOrder::Up));
        assert_eq!(next_sort(Some((SortColumn::Title, SortOrder::Up)), SortColumn::Title), (SortColumn::Title, SortOrder::Down));
        assert_eq!(next_sort(Some((SortColumn::Title, SortOrder::Down)), SortColumn::Title), (SortColumn::Title, SortOrder::Up));
        // «Agregada» starts with the newest (▼), «Formato» with the best (▼)
        assert_eq!(next_sort(Some((SortColumn::Title, SortOrder::Up)), SortColumn::Added), (SortColumn::Added, SortOrder::Down));
        assert_eq!(next_sort(None, SortColumn::Format), (SortColumn::Format, SortOrder::Down));
        assert_eq!(next_sort(None, SortColumn::Duration), (SortColumn::Duration, SortOrder::Up));
    }
}
