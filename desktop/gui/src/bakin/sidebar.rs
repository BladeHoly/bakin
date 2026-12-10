//! The sidebar (`#side-library`, `.scope`, `.collection`): frosted cards with the views of the
//! space (an icon, the name, a count), sections with a small title and a «+» (Playlists,
//! Carpetas), and collections (a picture or a folder, the name, a count). The current entry has
//! the stronger fill. **Plegada** (Ctrl B): a 58 px column of icons; names and counts go to the
//! tooltip and the accessible name, the section titles and the playlists hide.

use std::rc::Rc;

use gpui::{div, prelude::*, px, App, IntoElement, RenderOnce, SharedString, Window};

use super::{icon, icons, chip_hover, round_button, section_title, tabular};
use crate::components::{focus_handle, focus_ring, Material, Surface};
use crate::registry::{self, Meta, Role};
use crate::{color, images, tokens};

/// `--side-w`: 264 px; folded: 58 px.
pub const WIDTH: f32 = 264.0;
pub const WIDTH_FOLDED: f32 = 58.0;

#[derive(Clone)]
pub enum Art {
    /// One of the web's 24×24 icons (a view).
    Icon(&'static str),
    /// A collection's picture (thumbnail key) or, without one, the folder.
    Picture(Option<SharedString>),
    /// A mix's or a playlist's icon in the collection's 30 px box (`.collection-art`).
    Boxed(&'static str),
}

#[derive(Clone)]
pub struct SideItem {
    pub id: SharedString,
    pub art: Art,
    pub name: SharedString,
    pub count: Option<SharedString>,
    pub current: bool,
    /// «Favoritas» current: its heart is pink.
    pub fav: bool,
    /// The tooltip (`title`: a folder's path, a mix's description).
    pub title: Option<SharedString>,
    /// A folder the user added: its ✕ (test id, accessible name), shown on hover or focus.
    pub remove: Option<(SharedString, SharedString)>,
}

impl SideItem {
    pub fn view(id: impl Into<SharedString>, svg: &'static str, name: impl Into<SharedString>, count: Option<&str>) -> Self {
        Self { id: id.into(), art: Art::Icon(svg), name: name.into(), count: count.map(|c| c.to_string().into()), current: false, fav: false, title: None, remove: None }
    }
    pub fn collection(id: impl Into<SharedString>, picture: Option<SharedString>, name: impl Into<SharedString>, count: &str) -> Self {
        Self { id: id.into(), art: Art::Picture(picture), name: name.into(), count: Some(count.to_string().into()), current: false, fav: false, title: None, remove: None }
    }
    /// A mix or a playlist: an icon in the collection's box.
    pub fn boxed(id: impl Into<SharedString>, svg: &'static str, name: impl Into<SharedString>, count: &str) -> Self {
        Self { id: id.into(), art: Art::Boxed(svg), name: name.into(), count: Some(count.to_string().into()), current: false, fav: false, title: None, remove: None }
    }
    pub fn title(mut self, t: impl Into<SharedString>) -> Self {
        self.title = Some(t.into());
        self
    }
    pub fn removable(mut self, id: impl Into<SharedString>, label: impl Into<SharedString>) -> Self {
        self.remove = Some((id.into(), label.into()));
        self
    }
    pub fn current(mut self, on: bool) -> Self {
        self.current = on;
        self
    }
    pub fn fav(mut self) -> Self {
        self.fav = true;
        self
    }
}

/// A part of a card: a list of entries, maybe under a title with a «+».
#[derive(Clone)]
pub struct SideSection {
    pub title: Option<SharedString>,
    /// (test id, accessible name) of the «+».
    pub add: Option<(SharedString, SharedString)>,
    pub items: Vec<SideItem>,
    /// What shows when the list is empty.
    pub hint: Option<SharedString>,
    /// Hidden when folded (mixes, playlists).
    pub fold_hides: bool,
}

impl SideSection {
    pub fn new(items: Vec<SideItem>) -> Self {
        Self { title: None, add: None, items, hint: None, fold_hides: false }
    }
    pub fn titled(mut self, t: impl Into<SharedString>) -> Self {
        self.title = Some(t.into());
        self
    }
    pub fn add(mut self, id: impl Into<SharedString>, name: impl Into<SharedString>) -> Self {
        self.add = Some((id.into(), name.into()));
        self
    }
    pub fn hint(mut self, h: impl Into<SharedString>) -> Self {
        self.hint = Some(h.into());
        self
    }
    pub fn fold_hides(mut self) -> Self {
        self.fold_hides = true;
        self
    }
}

type OnId = Rc<dyn Fn(&SharedString, &mut Window, &mut App)>;

thread_local! {
    /// The entry clicked last, while the pointer is still on it: its tooltip waits (C929).
    static QUIET_TIP: std::cell::RefCell<Option<SharedString>> = const { std::cell::RefCell::new(None) };
}

/// An entry's tooltip: its 	itle (a folder's path, a mix's description), or its name in the
/// folded column; none for the entry just clicked while the pointer stays on it (C929).
pub fn tip_for(it: &SideItem, folded: bool, quiet: Option<&SharedString>) -> Option<SharedString> {
    if quiet == Some(&it.id) {
        return None;
    }
    if folded { Some(it.name.clone()) } else { it.title.clone() }
}

#[derive(IntoElement)]
pub struct Sidebar {
    test_id: SharedString,
    tab_index: isize,
    cards: Vec<Vec<SideSection>>,
    folded: bool,
    hovered: Option<SharedString>,
    on_select: Option<OnId>,
    on_add: Option<OnId>,
    on_remove: Option<OnId>,
}

impl Sidebar {
    pub fn new(test_id: impl Into<SharedString>, tab_index: isize) -> Self {
        Self { test_id: test_id.into(), tab_index, cards: Vec::new(), folded: false, hovered: None, on_select: None, on_add: None, on_remove: None }
    }
    /// A frosted card with these sections.
    pub fn card(mut self, sections: Vec<SideSection>) -> Self {
        self.cards.push(sections);
        self
    }
    pub fn folded(mut self, on: bool) -> Self {
        self.folded = on;
        self
    }
    /// Draw this entry as hovered (gallery, comparison).
    pub fn hovered(mut self, id: Option<SharedString>) -> Self {
        self.hovered = id;
        self
    }
    pub fn on_select(mut self, f: impl Fn(&SharedString, &mut Window, &mut App) + 'static) -> Self {
        self.on_select = Some(Rc::new(f));
        self
    }
    pub fn on_add(mut self, f: impl Fn(&SharedString, &mut Window, &mut App) + 'static) -> Self {
        self.on_add = Some(Rc::new(f));
        self
    }
    /// A folder's ✕ was clicked: the item's id.
    pub fn on_remove(mut self, f: impl Fn(&SharedString, &mut Window, &mut App) + 'static) -> Self {
        self.on_remove = Some(Rc::new(f));
        self
    }
}

impl RenderOnce for Sidebar {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let folded = self.folded;
        let mut tab = self.tab_index;
        let mut col = div()
            .id(self.test_id.clone())
            .accessibility_id(self.test_id.clone())
            .role(gpui::Role::Navigation)
            .aria_label("Biblioteca")
            .relative()
            .flex()
            .flex_col()
            .gap(px(tokens::SP_10))
            // its column's width, at most this: the column's scrollbar takes its share (B13)
            .w_full()
            .max_w(px(if folded { WIDTH_FOLDED } else { WIDTH }));
        for (ci, sections) in self.cards.iter().enumerate() {
            let mut card = Surface::new(SharedString::from(format!("{}-card{ci}", self.test_id)))
                .material(Material::Frost)
                .radius(if folded { tokens::R_16 } else { tokens::R_24 })
                .padding(0.0);
            let mut body = div()
                .flex()
                .flex_col()
                .gap(px(tokens::SP_8))
                .when(!folded, |d| d.px(px(tokens::SP_12)).pt(px(tokens::SP_12)).pb(px(tokens::SP_16)))
                .when(folded, |d| d.px(px(tokens::SP_4)).py(px(tokens::SP_6)));
            for (si, sec) in sections.iter().enumerate() {
                if folded && sec.fold_hides {
                    continue;
                }
                if !folded && (sec.title.is_some() || sec.add.is_some()) {
                    let mut head = div().flex().items_center().justify_between().gap(px(tokens::SP_12)).when(si > 0, |d| d.mt(px(tokens::SP_6)));
                    head = head.child(sec.title.clone().map(section_title).map(|t| t.into_any_element()).unwrap_or_else(|| div().into_any_element()));
                    if let Some((id, name)) = &sec.add {
                        let focus = focus_handle(id, tab, window, cx);
                        let mut b = chip_hover(round_button(id.clone(), 2.5 * tokens::GM_TEXT_MD))
                            .aria_label(name.clone())
                            .track_focus(&focus)
                            .child(icon(icons::PLUS, 20.0, tokens::GM_INK));
                        if let Some(f) = self.on_add.clone() {
                            let id2 = id.clone();
                            b = b.on_click(move |_, w, cx| f(&id2, w, cx));
                        }
                        head = head.child(b.child(registry::overlay(Meta::new(id.clone(), Role::Button).tab(tab, &focus).label(name.clone()))));
                        tab += 1;
                    }
                    body = body.child(head);
                }
                let mut list = div().flex().flex_col().gap(px(tokens::SP_2));
                for it in &sec.items {
                    let focus = focus_handle(&it.id, tab, window, cx);
                    let is_collection = !matches!(it.art, Art::Icon(_));
                    let group: SharedString = format!("{}#row", it.id).into();
                    let art = match &it.art {
                        Art::Icon(svg) => {
                            let ink = if it.current && it.fav {
                                tokens::C_FAV
                            } else if it.current {
                                tokens::GM_INK
                            } else {
                                tokens::GM_INK_MUTED
                            };
                            div().flex().flex_none().w(px(22.)).items_center().justify_center().child(icon(svg, 18.0, ink)).into_any_element()
                        }
                        Art::Picture(p) => div()
                            .flex()
                            .flex_none()
                            .items_center()
                            .justify_center()
                            .size(px(30.))
                            .rounded(px(tokens::R_8))
                            .overflow_hidden()
                            .bg(color(tokens::C_FILL_2))
                            .child(match p {
                                Some(k) => images::thumb(k, 30.0, 30.0, window, cx).rounded(px(tokens::R_8)).into_any_element(),
                                None => icon(icons::FOLDER, 16.0, tokens::GM_INK_MUTED).into_any_element(),
                            })
                            .into_any_element(),
                        Art::Boxed(svg) => div()
                            .flex()
                            .flex_none()
                            .items_center()
                            .justify_center()
                            .size(px(30.))
                            .rounded(px(tokens::R_8))
                            .bg(color(tokens::C_FILL_2))
                            .child(icon(svg, 16.0, tokens::GM_INK_MUTED))
                            .into_any_element(),
                    };
                    let hovered = self.hovered.as_ref() == Some(&it.id);
                    let mut row = div()
                        .id(it.id.clone())
                        .accessibility_id(it.id.clone())
                        .role(gpui::Role::Link)
                        .aria_label(it.name.clone())
                        .aria_selected(it.current)
                        .track_focus(&focus)
                        .relative()
                        .flex()
                        .items_center()
                        .gap(px(tokens::SP_10))
                        .w_full()
                        .min_h(px(tokens::HIT_MIN))
                        .rounded(px(tokens::R_12))
                        .text_size(px(tokens::FS_13))
                        .line_height(px(17.))
                        .cursor_pointer()
                        .when(!folded, |d| d.px(px(tokens::SP_8)).py(px(tokens::SP_6)))
                        .when(folded, |d| d.justify_center().py(px(tokens::SP_8)))
                        .when(it.current, |d| d.bg(color(tokens::C_FILL_3)))
                        .when(!it.current && hovered, |d| d.bg(color(tokens::C_FILL_2)))
                        .when(!it.current, |d| d.hover(|s| s.bg(color(tokens::C_FILL_2))))
                        .focus_visible(|s| s.shadow(focus_ring()))
                        .child(art);
                    if !folded {
                        row = row
                            .child(div().flex_1().min_w(px(0.)).overflow_hidden().whitespace_nowrap().text_ellipsis().child(it.name.clone()))
                            .when_some(it.count.clone(), |d, c| {
                                d.child(
                                    div()
                                        .flex_none()
                                        .font_features(tabular())
                                        .text_size(px(tokens::FS_12))
                                        .text_color(color(tokens::GM_INK_MUTED))
                                        // a collection's count leaves room for its ✕ on hover
                                        // (`.collections li:hover .collection small`)
                                        .when(is_collection && hovered, |d| d.invisible())
                                        .when(is_collection, |d| d.group_hover(group.clone(), |s| s.invisible()))
                                        .child(c),
                                )
                            });
                    }
                    if let Some(t) = tip_for(it, folded, QUIET_TIP.with(|q| q.borrow().clone()).as_ref()) {
                        row = row.tooltip(move |_, cx| cx.new(|_| super::gallery::Tip(t.clone())).into());
                    }
                    // a click quiets the entry's tooltip until the pointer leaves it (C929: it stayed
                    // open over the list it had just opened)
                    let left = it.id.clone();
                    row = row.on_hover(move |on, w, _| {
                        if !*on && QUIET_TIP.with(|q| q.borrow().as_ref() == Some(&left)) {
                            QUIET_TIP.with(|q| q.borrow_mut().take());
                            w.refresh();
                        }
                    });
                    let quiet = it.id.clone();
                    let select = self.on_select.clone();
                    row = row.on_click(move |_, w, cx| {
                        QUIET_TIP.with(|q| *q.borrow_mut() = Some(quiet.clone()));
                        if let Some(f) = &select {
                            f(&quiet, w, cx)
                        }
                    });
                    let row = row.child(registry::overlay(Meta::new(it.id.clone(), Role::Button).tab(tab, &focus).label(it.name.clone())));
                    tab += 1;
                    // a folder's ✕ (`.collection-remove`): 1.7rem, 4 px from the right, over the
                    // count, seen on hover or with the focus; never in the folded column
                    match (&it.remove, folded) {
                        (Some((xid, label)), false) => {
                            let xfocus = focus_handle(xid, tab, window, cx);
                            let shown = hovered || xfocus.is_focused(window);
                            // a folder's ✕ never deletes files; a mix's says what it does (C1022)
                            let tip: SharedString = if it.id.starts_with("mix-") { label.clone() } else { "Quitar de la biblioteca (no borra archivos)".into() };
                            let mut x = chip_hover(round_button(xid.clone(), 1.7 * super::REM))
                                .aria_label(label.clone())
                                .track_focus(&xfocus)
                                .when(!shown, |d| d.opacity(0.).group_hover(group.clone(), |s| s.opacity(1.)))
                                .focus_visible(|s| s.opacity(1.).shadow(focus_ring()))
                                .tooltip(move |_, cx| cx.new(|_| super::gallery::Tip(tip.clone())).into())
                                .child(icon(icons::DL_X, 13.0, tokens::GM_INK));
                            if let Some(f) = self.on_remove.clone() {
                                let id = it.id.clone();
                                x = x.on_click(move |_, w, cx| {
                                    cx.stop_propagation();
                                    f(&id, w, cx)
                                });
                            }
                            let x = x.child(registry::overlay(Meta::new(xid.clone(), Role::Button).tab(tab, &xfocus).label(label.clone())));
                            tab += 1;
                            list = list.child(div().relative().group(group.clone()).child(row).child(div().absolute().top_0().bottom_0().right(px(4.)).flex().items_center().child(x)));
                        }
                        _ => list = list.child(div().relative().group(group.clone()).child(row)),
                    }
                }
                body = body.child(list);
                if !folded && sec.items.is_empty() {
                    if let Some(h) = &sec.hint {
                        body = body.child(div().text_size(px(tokens::FS_12)).line_height(crate::components::kit::lh(tokens::FS_12)).text_color(color(tokens::GM_INK_MUTED)).child(h.clone()));
                    }
                }
            }
            card = card.child(body);
            col = col.child(card);
        }
        col.child(registry::overlay(Meta::new(self.test_id, Role::Region).label("Biblioteca")))
    }
}

#[cfg(test)]
mod tests {
    use super::{icons, tip_for, SideItem};

    // QA C929: a clicked entry's tooltip waits until the pointer leaves it
    #[test]
    fn a_clicked_entry_keeps_its_tooltip_quiet() {
        let mix = SideItem::boxed("mix-daily", icons::QUEUE, "Mix del día", "50").title("Lo que más escuchas a esta hora");
        assert_eq!(tip_for(&mix, false, None).as_deref(), Some("Lo que más escuchas a esta hora"));
        assert_eq!(tip_for(&mix, false, Some(&"mix-daily".into())), None, "just clicked");
        assert!(tip_for(&mix, false, Some(&"pl-1".into())).is_some(), "another one was clicked");
        assert_eq!(tip_for(&mix, true, None).as_deref(), Some("Mix del día"), "folded: the name");
        assert_eq!(tip_for(&SideItem::view("mv-songs", icons::QUEUE, "Todo", None), false, None), None);
    }
}
