//! A global shortcut in Configuración › Atajos (`renderHotkeys`, `recordHotkey`): the action's
//! name and a chip with its combination («Ctrl + Shift + G», «Sin atajo»). A click (or Enter)
//! starts recording: the chip is pressed and says «Presiona la combinación…»; Esc cancels,
//! Backspace clears it, a key without Ctrl, Alt or Shift (other than F1–F24) asks for one
//! («Con Ctrl, Alt o Shift…»). A combination another program holds shows in amber.

use std::rc::Rc;

use gpui::{div, prelude::*, px, App, IntoElement, KeyDownEvent, Modifiers, RenderOnce, SharedString, Window};

use super::{tabular, REM};
use crate::components::{focus_handle, ui_font, RIM};
use crate::registry::{self, Meta, Role};
use crate::{color, tokens};

/// What a key did while recording.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Recorded {
    /// Esc: back to the combination there was.
    Cancel,
    /// Backspace alone: no shortcut.
    Clear,
    /// A plain key: «Con Ctrl, Alt o Shift…», still recording.
    NeedModifier,
    /// The shell's form: `ctrl+shift+KeyG`.
    Combo(String),
}

/// The web's `e.code` for a GPUI key name.
pub fn code_of(key: &str) -> String {
    let k = key.to_lowercase();
    if k.len() == 1 {
        let c = k.chars().next().unwrap();
        if c.is_ascii_alphabetic() {
            return format!("Key{}", c.to_ascii_uppercase());
        }
        if c.is_ascii_digit() {
            return format!("Digit{c}");
        }
        return match c {
            '`' => "Backquote",
            '-' => "Minus",
            '=' => "Equal",
            '[' => "BracketLeft",
            ']' => "BracketRight",
            ';' | 'ñ' => "Semicolon",
            '\'' => "Quote",
            ',' => "Comma",
            '.' => "Period",
            '/' => "Slash",
            '\\' => "Backslash",
            _ => return key.to_string(),
        }
        .to_string();
    }
    if let Some(n) = k.strip_prefix('f').filter(|n| n.parse::<u8>().is_ok()) {
        return format!("F{n}");
    }
    match k.as_str() {
        "space" => "Space",
        "up" => "ArrowUp",
        "down" => "ArrowDown",
        "left" => "ArrowLeft",
        "right" => "ArrowRight",
        "enter" => "Enter",
        "tab" => "Tab",
        "home" => "Home",
        "end" => "End",
        "pageup" => "PageUp",
        "pagedown" => "PageDown",
        "insert" => "Insert",
        "delete" => "Delete",
        _ => return key.to_string(),
    }
    .to_string()
}

/// One key while recording (`recordHotkey`'s `onKey`).
pub fn record(key: &str, m: &Modifiers) -> Option<Recorded> {
    match key {
        "shift" | "control" | "alt" | "platform" | "super" => return None, // wait for the key itself
        "escape" => return Some(Recorded::Cancel),
        "backspace" if !m.control && !m.alt && !m.shift => return Some(Recorded::Clear),
        _ => {}
    }
    let code = code_of(key);
    let mods: Vec<&str> = [(m.control, "ctrl"), (m.alt, "alt"), (m.shift, "shift"), (m.platform, "super")]
        .into_iter()
        .filter_map(|(on, n)| on.then_some(n))
        .collect();
    let fkey = code.len() >= 2 && code.starts_with('F') && code[1..].parse::<u8>().is_ok();
    if mods.is_empty() && !fkey {
        return Some(Recorded::NeedModifier);
    }
    Some(Recorded::Combo([mods.join("+"), code].iter().filter(|s| !s.is_empty()).cloned().collect::<Vec<_>>().join("+")))
}

/// `prettyCombo`: «Ctrl + Shift + G»; nothing: «Sin atajo».
pub fn pretty(combo: Option<&str>) -> String {
    let Some(c) = combo.filter(|c| !c.is_empty()) else { return "Sin atajo".into() };
    c.split('+')
        .map(|p| match p.to_lowercase().as_str() {
            "ctrl" | "control" => "Ctrl".to_string(),
            "shift" => "Shift".into(),
            "alt" => "Alt".into(),
            "super" | "meta" => "Win".into(),
            _ => match p {
                "Space" => "Espacio".into(),
                "ArrowUp" => "↑".into(),
                "ArrowDown" => "↓".into(),
                "ArrowLeft" => "←".into(),
                "ArrowRight" => "→".into(),
                "Escape" => "Esc".into(),
                "Backquote" => "`".into(),
                "Minus" => "-".into(),
                "Equal" => "=".into(),
                "BracketLeft" => "[".into(),
                "BracketRight" => "]".into(),
                "Semicolon" => "Ñ".into(),
                "Quote" => "'".into(),
                "Comma" => ",".into(),
                "Period" => ".".into(),
                "Slash" => "/".into(),
                "Backslash" => "\\".into(),
                _ => p.trim_start_matches("Key").trim_start_matches("Digit").replace("Numpad", "Num "),
            },
        })
        .collect::<Vec<_>>()
        .join(" + ")
}

type OnUnit = Rc<dyn Fn(&mut Window, &mut App)>;
type OnRecorded = Rc<dyn Fn(Recorded, &mut Window, &mut App)>;

/// `.hotkey-key`: at least 8.5rem; the row's text is 14 px.
pub const KEY_MIN_W: f32 = 8.5 * REM;

#[derive(IntoElement)]
pub struct HotkeyRecorder {
    test_id: SharedString,
    tab_index: isize,
    name: SharedString,
    combo: Option<SharedString>,
    recording: bool,
    /// While recording: «Con Ctrl, Alt o Shift…» after a plain key.
    hint: Option<SharedString>,
    conflict: bool,
    on_start: Option<OnUnit>,
    on_recorded: Option<OnRecorded>,
}

impl HotkeyRecorder {
    pub fn new(test_id: impl Into<SharedString>, tab_index: isize, name: impl Into<SharedString>, combo: Option<&str>) -> Self {
        Self {
            test_id: test_id.into(),
            tab_index,
            name: name.into(),
            combo: combo.map(|c| SharedString::from(c.to_string())),
            recording: false,
            hint: None,
            conflict: false,
            on_start: None,
            on_recorded: None,
        }
    }
    pub fn recording(mut self, on: bool) -> Self {
        self.recording = on;
        self
    }
    pub fn hint(mut self, h: Option<SharedString>) -> Self {
        self.hint = h;
        self
    }
    /// Another program holds it (`!h.active`): amber, and the title says so.
    pub fn conflict(mut self, on: bool) -> Self {
        self.conflict = on;
        self
    }
    pub fn on_start(mut self, f: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_start = Some(Rc::new(f));
        self
    }
    pub fn on_recorded(mut self, f: impl Fn(Recorded, &mut Window, &mut App) + 'static) -> Self {
        self.on_recorded = Some(Rc::new(f));
        self
    }
}

impl RenderOnce for HotkeyRecorder {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let key_id: SharedString = format!("{}-key", self.test_id).into();
        let focus = focus_handle(&key_id, self.tab_index, window, cx);
        // in the window's language (B13: «Sin atajo» stayed Spanish in English)
        let tr = |s: &str| bakin_core::i18n::tr(s).into_owned();
        let text: SharedString = if self.recording {
            self.hint.clone().unwrap_or_else(|| tr("Presiona la combinación…").into())
        } else {
            match self.combo.as_deref().filter(|c| !c.is_empty()) {
                None => tr("Sin atajo").into(),
                Some(c) => pretty(Some(c)).split(" + ").map(tr).collect::<Vec<_>>().join(" + ").into(),
            }
        };
        let name: SharedString = if self.conflict {
            format!("{}: otro programa usa esta combinación, elige otra", self.name).into()
        } else {
            format!("{}: {}", self.name, text).into()
        };
        let recording = self.recording;
        let mut chip = div()
            .id(key_id.clone())
            .accessibility_id(key_id.clone())
            .role(gpui::Role::Button)
            .aria_label(name.clone())
            .aria_toggled(if recording { gpui::Toggled::True } else { gpui::Toggled::False })
            .track_focus(&focus)
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .min_w(px(KEY_MIN_W))
            .min_h(px(2.5 * tokens::FS_14))
            .px(px(1.1 * tokens::FS_14))
            .rounded(px(tokens::R_PILL))
            .font_features(tabular())
            .whitespace_nowrap()
            .text_color(color(if self.conflict && !recording { tokens::C_WARN_SOFT } else { tokens::GM_INK }))
            .cursor_pointer()
            // `.settings-body .gm-chip-plain`: in Configuración a button you can see
            .bg(color(tokens::GM_CHIP_FILL))
            .hover(|s| s.bg(color(tokens::GM_CHIP_FILL_HOVER)))
            .when(recording, |d| d.bg(color(tokens::C_LINE)).border_1().border_color(color(RIM)))
            // the ring around it, not a GPUI shadow: the shadow fills under the see-through chip (C862)
            .when(crate::components::kit::focus_visible(&focus, window), |d| d.child(crate::components::kit::focus_ring_el(tokens::R_PILL)))
            .child(text);
        if let Some(f) = self.on_start.clone() {
            if !recording {
                chip = chip.on_click(move |_, w, cx| f(w, cx));
            }
        }
        if recording {
            if let Some(f) = self.on_recorded.clone() {
                chip = chip.on_key_down(move |e: &KeyDownEvent, w, cx| {
                    cx.stop_propagation();
                    if let Some(r) = record(&e.keystroke.key, &e.keystroke.modifiers) {
                        f(r, w, cx);
                    }
                });
            }
        }
        let chip = chip.child(registry::overlay(Meta::new(key_id, Role::Button).tab(self.tab_index, &focus).label(name)));
        div()
            .id(self.test_id.clone())
            .relative()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(tokens::SP_12))
            .pl(px(tokens::SP_12))
            .pr(px(tokens::SP_6))
            .py(px(tokens::SP_6))
            .rounded(px(tokens::R_12))
            .bg(color(tokens::C_FILL_1))
            .font(ui_font())
            .text_size(px(tokens::FS_14))
            .line_height(px(19.))
            .text_color(color(tokens::GM_INK))
            .child(div().min_w(px(0.)).child(self.name.clone()))
            .child(chip)
            .child(registry::overlay(Meta::new(self.test_id, Role::Region).label(self.name)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn m(control: bool, alt: bool, shift: bool) -> Modifiers {
        Modifiers { control, alt, shift, ..Default::default() }
    }

    #[test]
    fn recording_reads_keys_like_the_web() {
        assert_eq!(record("escape", &m(false, false, false)), Some(Recorded::Cancel));
        assert_eq!(record("backspace", &m(false, false, false)), Some(Recorded::Clear));
        assert_eq!(record("g", &m(false, false, false)), Some(Recorded::NeedModifier));
        assert_eq!(record("shift", &m(false, false, true)), None);
        assert_eq!(record("g", &m(true, false, true)), Some(Recorded::Combo("ctrl+shift+KeyG".into())));
        assert_eq!(record("f9", &m(false, false, false)), Some(Recorded::Combo("F9".into())));
        assert_eq!(record("5", &m(false, true, false)), Some(Recorded::Combo("alt+Digit5".into())));
        assert_eq!(pretty(Some("ctrl+shift+KeyG")), "Ctrl + Shift + G");
        assert_eq!(pretty(Some("alt+ArrowRight")), "Alt + →");
        assert_eq!(pretty(None), "Sin atajo");
    }
}
