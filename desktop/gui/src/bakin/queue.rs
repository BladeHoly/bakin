//! «Cola» reordered by hand: each row after the one playing can be dragged (`cursor: grab`, the
//! dragged row at 0.45) onto another; a 2 px green line on top of the row under the pointer says
//! where it lands (`.drop-here`: `inset 0 2px 0 var(--c-ok)`), and it takes that row's place.
//! The web has no keyboard way to do it; here **Alt+↑ / Alt+↓** move the focused row one place
//! (the focus goes with it) and **Supr** takes it out of the queue, like its ✕. Row 0 (playing)
//! neither moves nor takes others above it.

use std::rc::Rc;

use gpui::{div, point, prelude::*, px, App, BoxShadow, Context, IntoElement, KeyDownEvent, Render, RenderOnce, SharedString, Window};

use super::cover::Cover;
use super::{tabular, REM};
use crate::components::{focus_handle, kit, ui_font};
use crate::registry::{self, Meta, Role};
use crate::{color, tokens};

/// What a queue row carries while dragged: its place.
#[derive(Clone, Copy, Debug)]
pub struct QueueDrag {
    pub from: usize,
}

/// The ghost under the pointer while dragging (the row's title on glass).
pub struct DragGhost(pub SharedString);
impl Render for DragGhost {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .px(px(tokens::SP_12))
            .py(px(tokens::SP_6))
            .rounded(px(tokens::R_12))
            .bg(color(tokens::C_BASE_GLASS))
            .text_color(color(tokens::GM_INK))
            .text_size(px(tokens::FS_13))
            .font(ui_font())
            .opacity(0.9)
            .child(self.0.clone())
    }
}

/// A move in the queue: `(from, to)` places; or out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QueueEdit {
    Move { from: usize, to: usize },
    Remove(usize),
    Jump(usize),
}

type OnEdit = Rc<dyn Fn(QueueEdit, &mut Window, &mut App)>;

/// The keyboard's move for `key` with Alt on row `i` of `n` (row 0 is fixed).
pub fn key_move(key: &str, alt: bool, i: usize, n: usize) -> Option<QueueEdit> {
    match (key, alt) {
        ("up", true) if i > 1 => Some(QueueEdit::Move { from: i, to: i - 1 }),
        ("down", true) if i >= 1 && i + 1 < n => Some(QueueEdit::Move { from: i, to: i + 1 }),
        ("delete", false) if i >= 1 => Some(QueueEdit::Remove(i)),
        _ => None,
    }
}

/// Applies a move to a list (what the owner does with [`QueueEdit::Move`]).
pub fn apply<T>(items: &mut Vec<T>, e: QueueEdit) {
    match e {
        QueueEdit::Move { from, to } if from != to && from < items.len() && to < items.len() && from > 0 && to > 0 => {
            let it = items.remove(from);
            items.insert(to, it);
        }
        QueueEdit::Remove(i) if i > 0 && i < items.len() => {
            items.remove(i);
        }
        _ => {}
    }
}

#[derive(IntoElement)]
pub struct QueueList {
    test_id: SharedString,
    tab_index: isize,
    rows: Vec<(SharedString, SharedString, Option<SharedString>, SharedString)>,
    /// Drawn mid-drag (the comparison): this row dragged, the line on that one.
    preview: Option<(usize, usize)>,
    on_edit: Option<OnEdit>,
}

impl QueueList {
    pub fn new(test_id: impl Into<SharedString>, tab_index: isize) -> Self {
        Self { test_id: test_id.into(), tab_index, rows: Vec::new(), preview: None, on_edit: None }
    }
    /// A row: title, artist, cover, length.
    pub fn row(mut self, title: impl Into<SharedString>, artist: impl Into<SharedString>, cover: Option<SharedString>, length: impl Into<SharedString>) -> Self {
        self.rows.push((title.into(), artist.into(), cover, length.into()));
        self
    }
    pub fn preview(mut self, dragging: usize, over: usize) -> Self {
        self.preview = Some((dragging, over));
        self
    }
    pub fn on_edit(mut self, f: impl Fn(QueueEdit, &mut Window, &mut App) + 'static) -> Self {
        self.on_edit = Some(Rc::new(f));
        self
    }
    pub fn row_id(test_id: &str, i: usize) -> SharedString {
        format!("{test_id}-{i}").into()
    }
}

fn drop_line() -> Vec<BoxShadow> {
    vec![BoxShadow { color: color(tokens::C_OK), offset: point(px(0.), px(2.)), blur_radius: px(0.), spread_radius: px(0.), inset: true }]
}

impl RenderOnce for QueueList {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let n = self.rows.len();
        let mut list = div().id(self.test_id.clone()).relative().flex().flex_col().gap(px(tokens::SP_2)).w_full().font(ui_font());
        for (i, (title, artist, cover, length)) in self.rows.into_iter().enumerate() {
            let id = QueueList::row_id(&self.test_id, i);
            let focus = focus_handle(&id, self.tab_index + i as isize, window, cx);
            let ring = kit::focus_visible(&focus, window);
            let (dragging, over) = match self.preview {
                Some((d, o)) => (d == i, o == i),
                None => (false, false),
            };
            let label: SharedString = if i == 0 { format!("{title} (sonando)").into() } else { title.clone() };
            let mut row = div()
                .id(id.clone())
                .accessibility_id(id.clone())
                .role(gpui::Role::ListItem)
                .aria_label(label.clone())
                .track_focus(&focus)
                .relative()
                .flex()
                .items_center()
                .gap(px(tokens::SP_10))
                .px(px(tokens::SP_8))
                .py(px(tokens::SP_4))
                .rounded(px(tokens::R_12))
                .text_size(px(tokens::FS_13))
                .text_color(color(tokens::GM_INK))
                .hover(|s| s.bg(color(tokens::C_FILL_2)))
                .when(i == 0, |d| d.bg(color(tokens::C_FILL_3)))
                .when(dragging, |d| d.opacity(0.45))
                .when(over, |d| d.shadow(drop_line()))
                .child(Cover::new(format!("{id}-cover"), cover, 2.2 * REM).icon(Some(0.5)))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w(px(0.))
                        .child(div().font_weight(gpui::FontWeight::SEMIBOLD).overflow_hidden().whitespace_nowrap().text_ellipsis().child(title.clone()))
                        .child(div().text_size(px(tokens::FS_12)).text_color(color(tokens::GM_INK_MUTED)).overflow_hidden().whitespace_nowrap().text_ellipsis().child(artist)),
                )
                .child(div().font_features(tabular()).text_color(color(tokens::GM_INK_MUTED)).child(length))
                .when(ring, |d| d.child(kit::focus_ring_inset(tokens::R_12)));
            if let Some(f) = self.on_edit.clone() {
                let (fc, fk, fd) = (f.clone(), f.clone(), f.clone());
                row = row
                    .on_click(move |_, w, cx| fc(QueueEdit::Jump(i), w, cx))
                    .on_key_down(move |e: &KeyDownEvent, w, cx| {
                        let m = &e.keystroke.modifiers;
                        if m.control || m.shift || m.platform {
                            return;
                        }
                        if let Some(edit) = key_move(e.keystroke.key.as_str(), m.alt, i, n) {
                            cx.stop_propagation();
                            fk(edit, w, cx);
                        }
                    });
                if i > 0 {
                    let ghost = title.clone();
                    row = row
                        .cursor(gpui::CursorStyle::PointingHand)
                        .on_drag(QueueDrag { from: i }, move |_, _, _, cx| cx.new(|_| DragGhost(ghost.clone())))
                        .drag_over::<QueueDrag>(|s, _, _, _| s.shadow(drop_line()))
                        .on_drop(move |d: &QueueDrag, w, cx| fd(QueueEdit::Move { from: d.from, to: i }, w, cx));
                }
            }
            // the hand, dragged or clicked (QA C1003: GPUI draws its open hand as the arrow on Windows)
            let meta = Meta::new(id, Role::Button).tab(self.tab_index + i as isize, &focus).label(label);
            list = list.child(row.child(registry::overlay(meta)));
        }
        list
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn alt_arrows_move_a_row_but_never_the_one_playing() {
        assert_eq!(key_move("up", true, 2, 5), Some(QueueEdit::Move { from: 2, to: 1 }));
        assert_eq!(key_move("up", true, 1, 5), None, "nothing goes above the song playing");
        assert_eq!(key_move("down", true, 4, 5), None);
        assert_eq!(key_move("down", true, 0, 5), None);
        assert_eq!(key_move("delete", false, 3, 5), Some(QueueEdit::Remove(3)));
        assert_eq!(key_move("down", false, 3, 5), None, "without Alt the arrows are the list's");
        let mut v = vec!['a', 'b', 'c', 'd'];
        apply(&mut v, QueueEdit::Move { from: 3, to: 1 });
        assert_eq!(v, ['a', 'd', 'b', 'c']);
        apply(&mut v, QueueEdit::Move { from: 1, to: 0 });
        assert_eq!(v, ['a', 'd', 'b', 'c'], "row 0 stays");
    }
}
