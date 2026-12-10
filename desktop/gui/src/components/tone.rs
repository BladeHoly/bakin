//! The tones Badge, Meter, Note, Stat and Log share: glass-midas' status colors. A tone is never
//! the only signal (DESIGN §3: there's always the text).

use crate::tokens;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Tone {
    /// `--gm-ink-muted` (badges, notes) or the ink (meters)
    #[default]
    Neutral,
    Info,
    Success,
    Warning,
    Danger,
}

impl Tone {
    pub fn color(self) -> u32 {
        match self {
            Tone::Neutral => tokens::GM_INK_MUTED,
            Tone::Info => tokens::GM_STATUS_INFO,
            Tone::Success => tokens::GM_STATUS_SUCCESS,
            Tone::Warning => tokens::GM_STATUS_WARNING,
            Tone::Danger => tokens::GM_STATUS_DANGER,
        }
    }
}
