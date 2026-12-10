//! The equalizer (Configuración › Música › «Ecualizador», `#eq`): «Usar el ecualizador» with its
//! line, the presets «Plano», «Graves», «Voces», «Agudos» (Plano turns it off) and ten standing
//! bands of ±12 dB (31 Hz … 16 kHz). Off, the bands fade (their numbers stay readable) and the
//! presets go to the muted ink (C103: readable, not a faded button). The bands stay inside their
//! panel (R32).

use std::rc::Rc;

use gpui::{div, prelude::*, px, App, FontWeight, IntoElement, RenderOnce, SharedString, Window};

use crate::components::{Slider, Toggle};
use super::REM;
use crate::components::{focus_handle, ui_font, ui_font_weight};
use bakin_core::i18n::tr;
use crate::registry::{self, Meta, Role};
use crate::{color, tokens};

pub const BANDS: [&str; 10] = ["31", "63", "125", "250", "500", "1k", "2k", "4k", "8k", "16k"];
/// `EQ_PRESETS` in `app.js`.
pub const PRESETS: [(&str, &str, [i32; 10]); 4] = [
    ("flat", "Plano", [0; 10]),
    ("bass", "Graves", [6, 5, 4, 2, 0, 0, 0, 0, 0, 0]),
    ("vocal", "Voces", [-2, -2, -1, 0, 2, 4, 4, 2, 0, -1]),
    ("treble", "Agudos", [0, 0, 0, 0, 0, 1, 2, 4, 5, 6]),
];
/// `.eq { height: 9rem }`.
pub const HEIGHT: f32 = 9.0 * REM;

/// The preset these gains are, if any.
pub fn preset_of(gains: &[i32; 10]) -> Option<&'static str> {
    PRESETS.iter().find(|p| p.2 == *gains).map(|p| p.0)
}

type OnBool = Rc<dyn Fn(bool, &mut Window, &mut App)>;
type OnPreset = Rc<dyn Fn(&'static str, [i32; 10], &mut Window, &mut App)>;
type OnBand = Rc<dyn Fn(usize, i32, &mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct Equalizer {
    test_id: SharedString,
    tab_index: isize,
    on: bool,
    gains: [i32; 10],
    on_toggle: Option<OnBool>,
    on_preset: Option<OnPreset>,
    on_band: Option<OnBand>,
}

impl Equalizer {
    /// Tab stops: the switch, the 4 presets, the 10 bands.
    pub fn new(test_id: impl Into<SharedString>, tab_index: isize, on: bool, gains: [i32; 10]) -> Self {
        Self { test_id: test_id.into(), tab_index, on, gains, on_toggle: None, on_preset: None, on_band: None }
    }
    pub fn on_toggle(mut self, f: impl Fn(bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_toggle = Some(Rc::new(f));
        self
    }
    /// A preset: its id and its gains (the owner also turns the EQ on, or off for «Plano»).
    pub fn on_preset(mut self, f: impl Fn(&'static str, [i32; 10], &mut Window, &mut App) + 'static) -> Self {
        self.on_preset = Some(Rc::new(f));
        self
    }
    /// A band moved: its index and the new gain (−12…12 dB).
    pub fn on_band(mut self, f: impl Fn(usize, i32, &mut Window, &mut App) + 'static) -> Self {
        self.on_band = Some(Rc::new(f));
        self
    }

    pub fn band_id(test_id: &str, i: usize) -> SharedString {
        format!("{test_id}-band{i}").into()
    }
    pub fn preset_id(test_id: &str, p: &str) -> SharedString {
        format!("{test_id}-{p}").into()
    }
}

impl RenderOnce for Equalizer {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let mut tab = self.tab_index;
        // «Usar el ecualizador» (gm-toggle-row)
        let mut toggle = Toggle::new(format!("{}-on", self.test_id), tab, tr("Usar el ecualizador").into_owned(), self.on);
        if let Some(f) = self.on_toggle.clone() {
            toggle = toggle.on_toggle(move |v, w, cx| f(v, w, cx));
        }
        tab += 1;
        let toggle_row = div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(tokens::GM_SPACE_LG))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(tokens::GM_SPACE_2XS))
                    .min_w(px(0.))
                    .child(div().font(ui_font_weight(FontWeight::SEMIBOLD)).text_size(px(tokens::FS_14)).line_height(px(19.)).child(tr("Usar el ecualizador").into_owned()))
                    .child(
                        div()
                            .text_size(px(tokens::FS_12))
                            .line_height(px(16.8))
                            .text_color(color(tokens::GM_INK_MUTED))
                            .child(tr("Diez bandas; lo que subas no satura (baja el resto).").into_owned()),
                    ),
            )
            .child(toggle);

        // the presets: `.chips.group` (a pill track with the chips side by side)
        let mut presets = div()
            .id(SharedString::from(format!("{}-presets", self.test_id)))
            .role(gpui::Role::Group)
            .aria_label(tr("Preajustes").into_owned())
            .flex()
            .gap(px(tokens::SP_2))
            .p(px(tokens::SP_2))
            .rounded(px(tokens::R_PILL))
            .bg(color(tokens::C_FILL_2))
            .border_1()
            .border_color(color(0xffffff0d));
        for (id, name, gains) in PRESETS {
            let pid = Equalizer::preset_id(&self.test_id, id);
            let focus = focus_handle(&pid, tab, window, cx);
            // in the interface's language (B13 final d, C861: they stayed in Spanish)
            let name: SharedString = tr(name).into_owned().into();
            let mut chip = div()
                .id(pid.clone())
                .accessibility_id(pid.clone())
                .role(gpui::Role::Button)
                .aria_label(name.clone())
                .track_focus(&focus)
                .relative()
                .flex()
                .flex_basis(px(0.))
                .flex_grow(1.0)
                .min_w(px(0.))
                .items_center()
                .justify_center()
                .min_h(px(2.0 * REM))
                .px(px(tokens::SP_6))
                .rounded(px(tokens::R_PILL))
                // in Configuración an action is a button you can see (`.settings-body .gm-chip-plain`)
                .bg(color(tokens::GM_CHIP_FILL))
                .font(ui_font())
                .text_size(px(tokens::FS_13))
                .line_height(px(17.))
                .whitespace_nowrap()
                .text_color(color(if self.on { tokens::GM_INK } else { tokens::GM_INK_MUTED }))
                .cursor_pointer()
                .hover(|s| s.bg(color(tokens::GM_CHIP_FILL_HOVER)))
                // a ring, not a GPUI shadow: the shadow fills under the see-through chip (C862)
                .when(crate::components::kit::focus_visible(&focus, window), |d| d.child(crate::components::kit::focus_ring_el(tokens::R_PILL)))
                .child(name.clone());
            if let Some(f) = self.on_preset.clone() {
                chip = chip.on_click(move |_, w, cx| f(id, gains, w, cx));
            }
            presets = presets.child(chip.child(registry::overlay(Meta::new(pid, Role::Chip).tab(tab, &focus).label(name))));
            tab += 1;
        }

        // the bands
        let mut eq = div().flex().gap(px(tokens::SP_4)).h(px(HEIGHT));
        for (i, label) in BANDS.iter().enumerate() {
            let g = self.gains[i];
            let mut s = Slider::new(Equalizer::band_id(&self.test_id, i), tab, format!("{label} Hz"), g as f32, -12.0, 12.0)
                .vertical()
                .track(4.0, 12.8)
                .colors(tokens::GM_INK, tokens::C_LINE)
                .step(1.0)
                .dim(!self.on);
            if let Some(f) = self.on_band.clone() {
                s = s.on_change(move |v, w, cx| f(i, v.round() as i32, w, cx));
            }
            tab += 1;
            eq = eq.child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(tokens::SP_4))
                    .flex_basis(px(0.))
                    .flex_grow(1.0)
                    .min_w(px(0.))
                    .h_full()
                    .child(div().flex_1().min_h(px(0.)).child(s))
                    .child(div().text_size(px(tokens::FS_11)).line_height(px(15.)).text_color(color(tokens::GM_INK_MUTED)).child(*label)),
            );
        }
        div()
            .id(self.test_id.clone())
            .relative()
            .flex()
            .flex_col()
            .gap(px(tokens::SP_12))
            .font(ui_font())
            .text_color(color(tokens::GM_INK))
            .child(toggle_row)
            .child(presets)
            .child(eq)
            .child(registry::overlay(Meta::new(self.test_id, Role::Region).label("Ecualizador")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presets_are_recognised_by_their_gains() {
        assert_eq!(preset_of(&[0; 10]), Some("flat"));
        assert_eq!(preset_of(&PRESETS[2].2), Some("vocal"));
        assert_eq!(preset_of(&[1, 0, 0, 0, 0, 0, 0, 0, 0, 0]), None);
    }
}
