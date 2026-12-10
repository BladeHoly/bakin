//! The downloads' pause banner (`#dl-banner`, `.dl-banner`): «Descargas en pausa: …» with why and
//! until when, and «Seguir ahora» — except when the site asked to slow down (429, a bot check,
//! «despacio», «frenó») or it's outside the hours set: then there's nothing to resume by hand
//! (CLAUDE.md: stop on 429 / bot checks). Warning tone (amber hairline and icon) unless it's the
//! user's own pause.

use std::rc::Rc;

use gpui::{div, prelude::*, px, App, IntoElement, RenderOnce, SharedString, Window};

use super::{icon, REM};
use crate::components::Chip;
use crate::registry::{self, Meta, Role};
use crate::{color, tokens};

/// The pause icon (`M9 5v14M15 5v14`).
pub const PAUSE_ICON: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="2" stroke-linecap="round"><path d="M9 5v14M15 5v14"/></svg>"##;
/// `USER_PAUSE` in app.js.
pub const USER_PAUSE: &str = "Pausada por ti.";

type OnResume = Rc<dyn Fn(&mut Window, &mut App)>;

/// Whether a lane held for `reason` can be resumed by hand (not `BLOCKED_RE` nor `HOURS_RE`).
pub fn can_resume(reason: &str) -> bool {
    let low = reason.to_lowercase();
    let word = |w: &str| {
        low.match_indices(w).any(|(i, _)| {
            let before = low[..i].chars().next_back().is_none_or(|c| !c.is_alphanumeric());
            let after = low[i + w.len()..].chars().next().is_none_or(|c| !c.is_alphanumeric());
            before && after
        })
    };
    let blocked = word("429") || word("bot") || low.contains("despacio") || low.contains("frenó") || low.contains("freno");
    !(blocked || reason.starts_with("Fuera del horario"))
}

/// The line after the head (`dlRenderBanner`): the user's pause, or the reason without its
/// «Sigue sola…» sentence, and «Siguen {cuando}.».
pub fn why_text(reason: Option<&str>, until: Option<&str>) -> String {
    let mut s = match reason {
        None | Some(USER_PAUSE) | Some("") => "las pausaste tú.".to_string(),
        Some(r) => {
            let mut r = r.to_string();
            for tail in ["Sigue sola", "Se reintenta solo", "Empieza sola"] {
                if let Some(i) = r.find(tail) {
                    r.truncate(i);
                }
            }
            r.trim_end().to_string()
        }
    };
    if let Some(w) = until {
        s.push_str(&format!(" Siguen {w}."));
    }
    s
}

#[derive(IntoElement)]
pub struct PauseBanner {
    test_id: SharedString,
    tab_index: isize,
    head: SharedString,
    why: SharedString,
    warning: bool,
    resumable: bool,
    on_resume: Option<OnResume>,
}

impl PauseBanner {
    /// `head`: «Descargas en pausa:» (all lanes) or «Música en pausa:».
    pub fn new(test_id: impl Into<SharedString>, tab_index: isize, head: impl Into<SharedString>, why: impl Into<SharedString>) -> Self {
        Self { test_id: test_id.into(), tab_index, head: head.into(), why: why.into(), warning: true, resumable: true, on_resume: None }
    }
    /// The user's own pause: neutral, not amber.
    pub fn by_user(mut self, on: bool) -> Self {
        self.warning = !on;
        self
    }
    /// «Seguir ahora» shows (see [`can_resume`]).
    pub fn resumable(mut self, on: bool) -> Self {
        self.resumable = on;
        self
    }
    pub fn on_resume(mut self, f: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_resume = Some(Rc::new(f));
        self
    }
}

impl RenderOnce for PauseBanner {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let line = if self.warning { kit_mix(tokens::C_WARN, 0.45) } else { tokens::C_LINE };
        let text = div()
            .flex_1()
            .min_w(px(0.))
            .text_size(px(tokens::FS_13))
            .line_height(px(tokens::FS_13 * 1.4))
            .child(div().flex().flex_wrap().child(div().font_weight(gpui::FontWeight::BOLD).child(self.head.clone())).child(div().child(format!("\u{a0}{}", self.why))));
        let go = self.resumable.then(|| {
            let mut c = Chip::new(SharedString::from(format!("{}-go", self.test_id)), self.tab_index, "Seguir ahora");
            if let Some(f) = self.on_resume.clone() {
                c = c.on_click(move |_, w, cx| f(w, cx));
            }
            div().flex_none().child(c)
        });
        div()
            .id(self.test_id.clone())
            .accessibility_id(self.test_id.clone())
            .role(gpui::Role::Status)
            .relative()
            .flex()
            .items_center()
            .gap(px(tokens::SP_12))
            .py(px(tokens::SP_8))
            .pl(px(tokens::SP_12))
            .pr(px(tokens::SP_8))
            .min_h(px(2.0 * REM + tokens::SP_16))
            .rounded(px(tokens::R_16))
            .bg(color(tokens::C_FILL_2))
            .text_color(color(tokens::GM_INK))
            .child(div().absolute().top_0().left_0().size_full().rounded(px(tokens::R_16)).border_1().border_color(color(line)))
            .child(icon(PAUSE_ICON, tokens::ICON, if self.warning { tokens::C_WARN } else { tokens::GM_INK_MUTED }))
            .child(text)
            .children(go)
            .child(registry::overlay(Meta::new(self.test_id, Role::Note).label(format!("{} {}", self.head, self.why))))
    }
}

/// `color-mix(in srgb, c f%, transparent)`.
fn kit_mix(c: u32, f: f32) -> u32 {
    let a = ((c & 0xff) as f32 * f).round() as u32;
    (c & 0xffff_ff00) | a
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_site_that_asked_to_slow_down_offers_no_resume() {
        assert!(!can_resume("YouTube respondió 429: vamos más despacio."));
        assert!(!can_resume("Pide confirmar que no eres un bot."));
        assert!(!can_resume("El sitio nos frenó."));
        assert!(!can_resume("Fuera del horario elegido (de 2:00 a 7:00)."));
        assert!(can_resume("Límite diario alcanzado."));
        assert!(can_resume("Sin conexión. Se reintenta solo en 1 min."));
        assert!(can_resume("Pausada por ti."));
        // «bot» only as a word
        assert!(can_resume("Robot de prueba"));
    }

    #[test]
    fn the_why_line_drops_the_self_resume_sentence() {
        assert_eq!(why_text(Some(USER_PAUSE), None), "las pausaste tú.");
        assert_eq!(why_text(Some("Sin conexión. Se reintenta solo en 1 min."), None), "Sin conexión.");
        assert_eq!(why_text(Some("Límite diario alcanzado."), Some("mañana a las 00:00")), "Límite diario alcanzado. Siguen mañana a las 00:00.");
    }
}
