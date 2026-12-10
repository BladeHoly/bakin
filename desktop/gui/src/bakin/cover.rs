//! The cover of a song, and what stands in for it when there's none (`ICONS.audio` in
//! `--gm-ink-muted` on `--c-fill-2`): the list's `.c-cover` (2.2rem, icon 1.1rem), the player's
//! `.pl-cover` (44 px, icon 22 px), an album card's `.group-art` (square, icon 34 %) and the
//! catalogue's empty square (no icon: the picture arrives later). Round for artists.

use gpui::{div, prelude::*, px, App, IntoElement, RenderOnce, SharedString, Window};

use super::{icon, icons};
use crate::registry::{self, Meta, Role};
use crate::{color, images, tokens};

#[derive(IntoElement)]
pub struct Cover {
    test_id: SharedString,
    picture: Option<SharedString>,
    size: f32,
    radius: f32,
    round: bool,
    /// The icon's side over the cover's (None: no icon, the catalogue's blank).
    icon: Option<f32>,
}

impl Cover {
    /// A square of `size` px with the picture `picture` (a thumbnail key), or the stand-in.
    pub fn new(test_id: impl Into<SharedString>, picture: Option<SharedString>, size: f32) -> Self {
        Self { test_id: test_id.into(), picture, size, radius: tokens::R_8, round: false, icon: Some(0.5) }
    }
    pub fn radius(mut self, r: f32) -> Self {
        self.radius = r;
        self
    }
    /// An artist: a circle (the user's decision, 2026-12: artist pictures are round everywhere,
    /// albums square; QA C781).
    pub fn round(mut self, on: bool) -> Self {
        self.round = on;
        self
    }
    /// The icon's side as a share of the cover (`.group-art svg`: 34 %); None for no icon.
    pub fn icon(mut self, share: Option<f32>) -> Self {
        self.icon = share;
        self
    }
    /// The corner radius it's drawn with: half its side for an artist.
    pub fn corner(&self) -> f32 {
        if self.round { self.size / 2.0 } else { self.radius }
    }
    /// What a screen reader says (and the smoke checks, C781): an artist's picture is a photo.
    pub fn label(&self) -> &'static str {
        match (self.round, self.picture.is_some()) {
            (true, true) => "Foto del artista",
            (true, false) => "Sin foto del artista",
            (false, true) => "Portada",
            (false, false) => "Sin portada",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn artists_are_round_and_albums_square() {
        let artist = Cover::new("a", None, 144.0).radius(tokens::R_12).round(true);
        assert_eq!(artist.corner(), 72.0);
        assert_eq!(artist.label(), "Sin foto del artista");
        let album = Cover::new("b", None, 144.0).radius(tokens::R_12).round(false);
        assert_eq!(album.corner(), tokens::R_12);
        assert_eq!(album.label(), "Sin portada");
    }
}

impl RenderOnce for Cover {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (r, label) = (self.corner(), self.label());
        div()
            .id(self.test_id.clone())
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(self.size))
            .rounded(px(r))
            .overflow_hidden()
            .bg(color(tokens::C_FILL_2))
            .map(|d| match (&self.picture, self.icon) {
                // a song whose file has no picture (the thumbnail fails): the note, as the web's
                // `onerror` does, never an empty square
                (Some(k), Some(share)) => {
                    let side = self.size;
                    d.child(images::thumb(k, side, side, window, cx).with_fallback(move || {
                        div().size(px(side)).flex().items_center().justify_center().child(icon(icons::AUDIO, side * share, tokens::GM_INK_MUTED)).into_any_element()
                    }))
                }
                (Some(k), None) => d.child(images::thumb(k, self.size, self.size, window, cx)),
                (None, Some(share)) => d.child(icon(icons::AUDIO, self.size * share, tokens::GM_INK_MUTED)),
                (None, None) => d,
            })
            .child(registry::overlay(Meta::new(self.test_id, Role::Region).label(label)))
    }
}
