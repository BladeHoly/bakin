//! EmptyState (glass-midas `.gm-empty`): art, title, text and the actions that fill the list.

use gpui::{div, prelude::*, px, AnyElement, App, FontWeight, IntoElement, RenderOnce, SharedString, Window};

use super::icon::{Icon, IconKind};
use super::kit::lh;
use super::{ui_font, ui_font_weight};
use crate::registry::{self, Meta, Role};
use crate::{color, tokens};

/// What an empty list says: the art (4 rem, muted, a thin line), a title (1.125 rem, 600), a
/// line saying how to fill it (muted) and the buttons that do (DESIGN §5: never only explains).
#[derive(IntoElement)]
pub struct EmptyState {
    test_id: SharedString,
    art: Option<IconKind>,
    title: SharedString,
    text: Option<SharedString>,
    actions: Vec<AnyElement>,
    title_size: f32,
}

impl EmptyState {
    pub fn new(test_id: impl Into<SharedString>, title: impl Into<SharedString>) -> Self {
        Self { test_id: test_id.into(), art: None, title: title.into(), text: None, actions: Vec::new(), title_size: tokens::GM_TEXT_LG }
    }
    pub fn art(mut self, icon: IconKind) -> Self {
        self.art = Some(icon);
        self
    }
    pub fn text(mut self, t: impl Into<SharedString>) -> Self {
        self.text = Some(t.into());
        self
    }
    /// Inside Bakin's `.card` the title is an `h2` at `--fs-16` (`.card h2` wins over `.gm-empty`'s).
    pub fn in_card(mut self) -> Self {
        self.title_size = tokens::FS_16;
        self
    }
    pub fn action(mut self, el: impl IntoElement) -> Self {
        self.actions.push(el.into_any_element());
        self
    }
}

impl RenderOnce for EmptyState {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let has_actions = !self.actions.is_empty();
        // in a card: `.lib-empty-actions { margin-top: 8px }` (app.css) instead of 12
        let card = self.title_size != tokens::GM_TEXT_LG;
        div()
            .id(self.test_id.clone())
            .accessibility_id(self.test_id.clone())
            .relative()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(tokens::GM_SPACE_SM))
            // `.gm-empty` is a block: its width up to 28rem, not its content's
            .w_full()
            .max_w(px(448.))
            .mx_auto()
            .px(px(tokens::GM_SPACE_LG))
            .py(px(tokens::GM_SPACE_3XL))
            .font(ui_font())
            .text_size(px(16.))
            .line_height(lh(16.))
            .text_color(color(tokens::GM_INK))
            .when_some(self.art, |d, a| d.child(div().mb(px(tokens::GM_SPACE_SM)).child(Icon::new(a).size(64.).stroke(1.5).color(tokens::GM_INK_MUTED))))
            .child(
                div()
                    .font(ui_font_weight(FontWeight::SEMIBOLD))
                    .text_size(px(self.title_size))
                    .line_height(lh(self.title_size))
                    .text_center()
                    .child(self.title.clone()),
            )
            .when_some(self.text, |d, t| d.child(div().text_center().text_color(color(tokens::GM_INK_MUTED)).child(t)))
            .when(has_actions, |d| {
                // the block's padding too: the web fits «Buscar música para bajar» and «Agregar una
                // carpeta…» on one line with 12 px to spare, and DirectWrite's slightly wider text
                // wrapped the second under the first (B13 final, C780). Narrower, they still wrap.
                d.child(
                    div()
                        .mx(px(-tokens::GM_SPACE_LG))
                        .mt(px(if card { tokens::SP_8 } else { tokens::GM_SPACE_MD }))
                        .flex()
                        .flex_wrap()
                        .justify_center()
                        .gap(px(tokens::GM_SPACE_SM))
                        .children(self.actions),
                )
            })
            .child(registry::overlay(Meta::new(self.test_id, Role::Empty).label(self.title)))
    }
}
