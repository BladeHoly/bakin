//! «Aleatorio ⌄» (`#mus-shuffle-split`, `.split`): one button in two parts, the ⌄ narrow and
//! touching it. The left part shuffles the list with the kind in use; the ⌄ opens the kinds
//! (`#mus-shuffle-menu`), each with its line, the one in use green with ✓.

use std::rc::Rc;

use gpui::{div, prelude::*, px, App, IntoElement, RenderOnce, SharedString, Window};

use super::context_menu::under;
use crate::components::menu::OnPick;
use crate::components::{Menu, MenuItem};
use super::player_bar::ShuffleKind;
use super::{icon, icons, REM};
use crate::components::{focus_handle, focus_ring, ui_font};
use crate::registry::{self, Meta, Role};
use crate::{color, tokens};

/// `.music-actions .gm-chip`: min-height 2.1rem; the chip's font is the card's (16 px).
pub const CHIP_H: f32 = 2.1 * REM;
pub const CHIP_TEXT: f32 = 16.0;

type OnUnit = Rc<dyn Fn(&mut Window, &mut App)>;
type OnKind = Rc<dyn Fn(ShuffleKind, &mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct SplitButton {
    test_id: SharedString,
    tab_index: isize,
    label: SharedString,
    kind: ShuffleKind,
    open: bool,
    hovered_more: bool,
    on_main: Option<OnUnit>,
    on_more: Option<OnUnit>,
    on_kind: Option<OnKind>,
    on_dismiss: Option<OnUnit>,
}

impl SplitButton {
    /// Tab stops: the main part at `tab_index`, the ⌄ next, the menu's items after.
    pub fn new(test_id: impl Into<SharedString>, tab_index: isize, label: impl Into<SharedString>) -> Self {
        Self {
            test_id: test_id.into(),
            tab_index,
            label: label.into(),
            kind: ShuffleKind::Random,
            open: false,
            hovered_more: false,
            on_main: None,
            on_more: None,
            on_kind: None,
            on_dismiss: None,
        }
    }
    pub fn kind(mut self, k: ShuffleKind) -> Self {
        self.kind = k;
        self
    }
    pub fn open(mut self, on: bool) -> Self {
        self.open = on;
        self
    }
    /// Draw the ⌄ as hovered (gallery, comparison).
    pub fn hovered_more(mut self, on: bool) -> Self {
        self.hovered_more = on;
        self
    }
    pub fn on_main(mut self, f: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_main = Some(Rc::new(f));
        self
    }
    pub fn on_more(mut self, f: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_more = Some(Rc::new(f));
        self
    }
    pub fn on_kind(mut self, f: impl Fn(ShuffleKind, &mut Window, &mut App) + 'static) -> Self {
        self.on_kind = Some(Rc::new(f));
        self
    }
    pub fn on_dismiss(mut self, f: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_dismiss = Some(Rc::new(f));
        self
    }

    pub fn kind_id(test_id: &str, k: ShuffleKind) -> SharedString {
        format!("{test_id}-{}", format!("{k:?}").to_lowercase()).into()
    }
}

fn part(id: SharedString, focus: &gpui::FocusHandle) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id.clone())
        .accessibility_id(id)
        .role(gpui::Role::Button)
        .track_focus(focus)
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .min_h(px(CHIP_H))
        .rounded(px(tokens::R_PILL))
        .font(ui_font())
        .text_size(px(CHIP_TEXT))
        .line_height(px(21.))
        .text_color(color(tokens::GM_INK))
        .cursor_pointer()
        .hover(|s| s.bg(color(tokens::GM_CHIP_FILL_HOVER)))
        .focus_visible(|s| s.shadow(focus_ring()))
}

impl RenderOnce for SplitButton {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let main_id: SharedString = format!("{}-main", self.test_id).into();
        let more_id: SharedString = format!("{}-more", self.test_id).into();
        let main_focus = focus_handle(&main_id, self.tab_index, window, cx);
        let more_focus = focus_handle(&more_id, self.tab_index + 1, window, cx);
        let mut main = part(main_id.clone(), &main_focus)
            .aria_label(self.label.clone())
            // `.gm-chip` 0.45em 1.1em; the first part's right side 4 px
            .pl(px(1.1 * CHIP_TEXT))
            .pr(px(tokens::SP_4))
            .py(px(0.45 * CHIP_TEXT))
            .child(self.label.clone());
        if let Some(f) = self.on_main.clone() {
            main = main.on_click(move |_, w, cx| f(w, cx));
        }
        let main = main.child(registry::overlay(Meta::new(main_id, Role::Button).tab(self.tab_index, &main_focus).label(self.label.clone())));
        let mut more = part(more_id.clone(), &more_focus)
            .aria_label("Elegir el tipo de aleatorio")
            .aria_expanded(self.open)
            .px(px(tokens::SP_4))
            .min_w(px(tokens::HIT_MIN))
            // only the hover fills it: the web draws no pressed state while its menu is open (B13)
            .when(self.hovered_more, |d| d.bg(color(tokens::GM_CHIP_FILL_HOVER)))
            .child(icon(icons::CHEVRON, 14.0, tokens::GM_INK));
        if let Some(f) = self.on_more.clone() {
            more = more.on_click(move |_, w, cx| f(w, cx));
        }
        let more = more.child(registry::overlay(
            Meta::new(more_id, Role::Button).tab(self.tab_index + 1, &more_focus).label("Elegir el tipo de aleatorio"),
        ));

        let mut more_box = div().relative().flex_none().child(more);
        if self.open {
            let items: Vec<MenuItem> = ShuffleKind::ALL
                .iter()
                .map(|k| {
                    let (name, line) = k.label();
                    // in the app's language, like the player's ⌄ (B13 final: Spanish in English, C776)
                    let (name, line) = (bakin_core::i18n::tr(name).into_owned(), bakin_core::i18n::tr(line).into_owned());
                    MenuItem::plain(SplitButton::kind_id(&self.test_id, *k), name).second_line(line).chosen(*k == self.kind)
                })
                .collect();
            let tid = self.test_id.clone();
            let on_kind = self.on_kind.clone();
            let pick: OnPick = Rc::new(move |id, w, cx| {
                if let (Some(k), Some(f)) = (ShuffleKind::ALL.iter().find(|k| SplitButton::kind_id(&tid, **k) == *id), &on_kind) {
                    f(*k, w, cx);
                }
            });
            let menu_id: SharedString = format!("{}-menu", self.test_id).into();
            let p = Menu::new(menu_id, self.tab_index + 2)
                .min_width(17.0 * REM)
                .items(items)
                .on_pick_rc(Some(pick))
                .on_dismiss_rc(self.on_dismiss.clone())
                .build(window, cx);
            more_box = more_box.child(under(p));
        }
        div().flex().flex_none().items_center().child(main).child(more_box)
    }
}
