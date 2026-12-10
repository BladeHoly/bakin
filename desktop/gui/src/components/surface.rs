//! Surface: a panel of glass (glass-midas `gm-surface`).
//!
//! * [`Material::Frost`]: `<gm-surface material="frost">`, the refraction tier: the part of the
//!   pre-blurred background under it, `--gm-frost-tint`, the rim, glass-midas' rim light and the
//!   lift. The frost the user approved in Z2 (Bakin's cards).
//! * [`Material::Lite`]: `variant="lite"`, the blur tier: the same without the rim light (Bakin's
//!   player bar and Convertir's card, like the web's `variant="lite"` ones).
//! * [`Material::Solid`]: `tier="solid"`: `--gm-tint-solid` (opaque enough to read on anything),
//!   rim and lift, no backdrop effect at all (what every surface is in «Sobrio» and game mode).
//!
//! The layers themselves are in [`super::glass`].

use gpui::{div, prelude::*, px, AnyElement, App, IntoElement, ParentElement, RenderOnce, SharedString, Styled, Window};
use smallvec_like::Children;

use super::{glass, lift};
use crate::registry::{self, Meta, Role};
use crate::{color, tokens};

/// A frost surface this round or more is one of Bakin's wide cards: glass-midas' lite (blur tier).
pub const WIDE_RADIUS: f32 = 28.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Material {
    Frost,
    Lite,
    Solid,
}

#[derive(IntoElement)]
pub struct Surface {
    test_id: SharedString,
    material: Material,
    radius: f32,
    padding: f32,
    children: Children,
    style: gpui::StyleRefinement,
}

impl Surface {
    /// A frost surface with Bakin's card radius (`--r-24`) and panel padding (`--sp-16`).
    pub fn new(test_id: impl Into<SharedString>) -> Self {
        Self {
            test_id: test_id.into(),
            material: Material::Frost,
            radius: tokens::R_24,
            padding: tokens::SP_16,
            children: Children::default(),
            style: Default::default(),
        }
    }
    pub fn material(mut self, m: Material) -> Self {
        self.material = m;
        self
    }
    pub fn radius(mut self, r: f32) -> Self {
        self.radius = r;
        self
    }
    pub fn padding(mut self, p: f32) -> Self {
        self.padding = p;
        self
    }
}

impl ParentElement for Surface {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.0.extend(elements)
    }
}

impl Styled for Surface {
    fn style(&mut self) -> &mut gpui::StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for Surface {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let r = px(self.radius);
        // glass-midas, layer by layer (super::glass): Frost is a gm-surface (the refraction tier:
        // frost, tint, rim, rim light), Lite its `variant="lite"` (the blur tier: frost, tint,
        // rim), Solid its solid tier; Apariencia picks the tier («Sobrio»: every one solid).
        // Bakin's wide cards (radius 28: Música, Imágenes, Descargas, Convertir) are
        // `variant="lite"` in the web (index.html: «large still surfaces use the blur tier»), so a
        // frost surface that round is lite here too (QA C712)
        let lite = is_lite(self.material, self.radius);
        let [frost, skin] = if self.material == Material::Solid {
            super::glass::layers_at(self.radius, glass::BEZEL, glass::Tier::Solid, cx)
        } else {
            super::glass::layers(self.radius, glass::BEZEL, lite, cx)
        };
        // every gm-surface has the lift (base.css: `box-shadow: var(--gm-rim), var(--gm-lift)`);
        // `--gm-thickness-*` (Apariencia) sets how far it stands off
        let thick = crate::look::current(cx).map(|l| l.thickness_px());
        let mut root = div()
            .id(self.test_id.clone())
            .relative()
            .flex()
            .flex_col()
            .rounded(r)
            .text_color(color(tokens::GM_INK));
        root = root.shadow(match thick {
            Some(t) => vec![gpui::BoxShadow { offset: gpui::point(px(0.), px(t / 3.0)), blur_radius: px(t + 4.0), ..lift()[0].clone() }],
            None => lift(),
        });
        root.style().refine(&self.style);
        root.child(frost)
            .child(skin)
            .child(div().relative().flex().flex_col().flex_grow(1.0).min_h(px(0.)).p(px(self.padding)).children(self.children.0))
            .child(registry::overlay(Meta::new(self.test_id, Role::Surface)))
    }
}

/// Whether a surface draws glass-midas' lite (blur tier): `Lite`, or a frost wide card.
pub fn is_lite(material: Material, radius: f32) -> bool {
    material == Material::Lite || (material == Material::Frost && radius >= WIDE_RADIUS)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wide_cards_are_lite_like_the_web() {
        // index.html: the 28 px cards are `variant="lite"`, the 24 px ones refract (QA C712)
        assert!(is_lite(Material::Frost, 28.0) && is_lite(Material::Lite, 22.0));
        assert!(!is_lite(Material::Frost, 24.0) && !is_lite(Material::Solid, 28.0));
    }
}

/// A tiny owned list of children (no extra dependency for a SmallVec).
mod smallvec_like {
    #[derive(Default)]
    pub struct Children(pub Vec<gpui::AnyElement>);
}
