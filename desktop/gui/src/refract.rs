//! «Refractar el escritorio» (PLAN-1.0 α7 P9, REF, OPT B4, SEC §11): the **contract**, with tests.
//! Bakin may look at what's behind its window only to bend it in the glass, and only like this:
//!
//! 1. **Off by default.** Only the user's switch in Apariencia turns it on, under the words
//!    [`SWITCH_TEXT`]; no preset turns it on, and a major update turns it off again
//!    ([`after_update`]).
//! 2. **Only while it can be seen**: the capture is released when the window is hidden, minimized,
//!    in the tray, covered (`DWMWA_CLOAKED`), on the lock screen or UAC's secure desktop; never
//!    while an app is full screen in front (`SHQueryUserNotificationState`); never in game mode;
//!    never over Remote Desktop (no refraction there, and no error either). See [`decide`].
//! 3. **Only when what's behind changes** (dirty rectangles, our own echo dropped), at half
//!    resolution, [`FPS_IDLE`] fps ([`FPS_DRAG`] while the window is dragged), one capture shared
//!    by the main window and the mini ([`Shared`]).
//! 4. **The texture never reaches the CPU**: it stays on the GPU (a mirror, sampled by the glass).
//!    A test fails if this module ever names a staging texture (the only way to read it back).
//! 5. **A lost capture** (`DXGI_ERROR_ACCESS_LOST`: a mode change, the secure desktop) is retried
//!    once after [`RETRY_MS`], not in a loop ([`Retry`]).
//! 6. Only the background layer is excluded from capture (`WDA_EXCLUDEFROMCAPTURE`): the interface
//!    itself still shows in OBS or Discord.
//! 7. The smoke runs with the switch off ([`SWITCH_DEFAULT`]).
//!
//! The capture itself (DXGI Desktop Duplication into the layer under GPUI, Z2's (c)) plugs in as a
//! [`Backend`]; until it ships ([`NoCapture`], D9: 1.0.x), the switch is kept and Apariencia says
//! the capture isn't in this version yet.

use std::time::{Duration, Instant};

/// The switch's words (REF «Plan»).
pub const SWITCH_TEXT: &str = "Bakin mira lo que hay detrás de su ventana para curvarlo";
/// The switch starts off, and stays off unless the user turns it on.
pub const SWITCH_DEFAULT: bool = false;
pub const FPS_IDLE: u32 = 30;
pub const FPS_DRAG: u32 = 60;
/// After a lost capture, one try again this much later.
pub const RETRY_MS: u64 = 2000;

/// What the window and Windows say right now.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Conditions {
    /// The user's switch.
    pub switch_on: bool,
    /// Shown, not minimized and not in the tray.
    pub visible: bool,
    /// DWM cloaked it (another virtual desktop, covered by a UWP shell surface…).
    pub cloaked: bool,
    /// The lock screen or UAC's secure desktop.
    pub secure_desktop: bool,
    /// An app is full screen in front (`QUNS_BUSY`, `QUNS_RUNNING_D3D_FULL_SCREEN`,
    /// `QUNS_PRESENTATION_MODE`).
    pub fullscreen_app: bool,
    /// Bakin's game mode.
    pub game_mode: bool,
    /// A Remote Desktop session.
    pub remote: bool,
    /// The window is being dragged or resized.
    pub dragging: bool,
}

/// Why there is no capture now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Off {
    Switch,
    Hidden,
    Cloaked,
    SecureDesktop,
    FullscreenApp,
    GameMode,
    Remote,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decision {
    /// Capture what's behind at half resolution, at most this many frames a second, and only when
    /// it changes.
    Capture { fps: u32 },
    /// Release the capture (or never take it).
    Release(Off),
}

/// The contract's rule 2 and 3: whether to capture now, and how fast.
pub fn decide(c: Conditions) -> Decision {
    let off = if !c.switch_on {
        Off::Switch
    } else if c.remote {
        Off::Remote
    } else if c.game_mode {
        Off::GameMode
    } else if !c.visible {
        Off::Hidden
    } else if c.cloaked {
        Off::Cloaked
    } else if c.secure_desktop {
        Off::SecureDesktop
    } else if c.fullscreen_app {
        Off::FullscreenApp
    } else {
        return Decision::Capture { fps: if c.dragging { FPS_DRAG } else { FPS_IDLE } };
    };
    Decision::Release(off)
}

/// Rule 1: a major update turns the switch off (the user says yes again to the new version).
pub fn after_update(previous: &str, now: &str, switch_on: bool) -> bool {
    let major = |v: &str| v.trim_start_matches('v').split('.').next().and_then(|m| m.parse::<u64>().ok());
    switch_on && major(previous).is_some() && major(previous) == major(now)
}

/// Rule 5: one retry after [`RETRY_MS`], then nothing until the conditions change.
#[derive(Debug, Default)]
pub struct Retry {
    lost_at: Option<Instant>,
    retried: bool,
}

impl Retry {
    /// The capture was lost (`DXGI_ERROR_ACCESS_LOST`).
    pub fn lost(&mut self, now: Instant) {
        if self.lost_at.is_none() {
            self.lost_at = Some(now);
        }
    }
    /// Whether to try again now (true once, [`RETRY_MS`] after the loss).
    pub fn try_again(&mut self, now: Instant) -> bool {
        match self.lost_at {
            Some(at) if !self.retried && now.duration_since(at) >= Duration::from_millis(RETRY_MS) => {
                self.retried = true;
                true
            }
            _ => false,
        }
    }
    /// The capture works again, or the conditions changed: a later loss gets its retry again.
    pub fn reset(&mut self) {
        *self = Retry::default();
    }
    pub fn gave_up(&self) -> bool {
        self.retried
    }
}

/// Rule 3's «one capture for the window and the mini»: who is using it.
#[derive(Debug, Default)]
pub struct Shared {
    users: u32,
}

impl Shared {
    /// A window wants the capture: true when it must start (the first user).
    pub fn acquire(&mut self) -> bool {
        self.users += 1;
        self.users == 1
    }
    /// A window let it go: true when it must stop (the last user).
    pub fn release(&mut self) -> bool {
        if self.users == 0 {
            return false;
        }
        self.users -= 1;
        self.users == 0
    }
    pub fn users(&self) -> u32 {
        self.users
    }
}

/// The capture (DXGI Desktop Duplication into the background layer).
pub trait Backend {
    /// Whether this build captures at all.
    fn available(&self) -> bool;
    fn start(&mut self, fps: u32) -> Result<(), String>;
    fn stop(&mut self);
    fn running(&self) -> bool;
}

/// No capture in this version (D9): the switch is kept, nothing is looked at.
#[derive(Debug, Default)]
pub struct NoCapture;

impl Backend for NoCapture {
    fn available(&self) -> bool {
        false
    }
    fn start(&mut self, _fps: u32) -> Result<(), String> {
        Err("La captura del escritorio todavía no está en esta versión.".into())
    }
    fn stop(&mut self) {}
    fn running(&self) -> bool {
        false
    }
}

/// Applies a decision to a backend; returns whether it is capturing after.
pub fn apply(backend: &mut dyn Backend, d: Decision) -> bool {
    match d {
        Decision::Capture { fps } if backend.available() => {
            if !backend.running() {
                let _ = backend.start(fps);
            }
        }
        _ => {
            if backend.running() {
                backend.stop();
            }
        }
    }
    backend.running()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn on() -> Conditions {
        Conditions { switch_on: true, visible: true, ..Default::default() }
    }

    #[test]
    fn off_unless_the_user_turned_it_on() {
        assert!(!SWITCH_DEFAULT);
        assert_eq!(decide(Conditions { visible: true, ..Default::default() }), Decision::Release(Off::Switch));
        assert_eq!(decide(on()), Decision::Capture { fps: FPS_IDLE });
        assert_eq!(decide(Conditions { dragging: true, ..on() }), Decision::Capture { fps: FPS_DRAG });
    }

    #[test]
    fn released_whenever_it_cant_be_seen_or_shouldnt_look() {
        let cases = [
            (Conditions { visible: false, ..on() }, Off::Hidden),
            (Conditions { cloaked: true, ..on() }, Off::Cloaked),
            (Conditions { secure_desktop: true, ..on() }, Off::SecureDesktop),
            (Conditions { fullscreen_app: true, ..on() }, Off::FullscreenApp),
            (Conditions { game_mode: true, ..on() }, Off::GameMode),
            (Conditions { remote: true, ..on() }, Off::Remote),
        ];
        for (c, why) in cases {
            assert_eq!(decide(c), Decision::Release(why), "{c:?}");
        }
    }

    #[test]
    fn a_major_update_turns_it_off() {
        assert!(after_update("1.0.3", "1.0.4", true));
        assert!(!after_update("1.4.0", "2.0.0", true));
        assert!(!after_update("1.0.0", "1.0.1", false));
        assert!(!after_update("", "1.0.0", true));
    }

    #[test]
    fn a_lost_capture_is_retried_once_after_two_seconds() {
        let t0 = Instant::now();
        let mut r = Retry::default();
        assert!(!r.try_again(t0));
        r.lost(t0);
        assert!(!r.try_again(t0 + Duration::from_millis(1999)));
        assert!(r.try_again(t0 + Duration::from_millis(2000)));
        r.lost(t0 + Duration::from_millis(2100));
        assert!(!r.try_again(t0 + Duration::from_secs(60)), "not in a loop");
        assert!(r.gave_up());
        r.reset();
        r.lost(t0);
        assert!(r.try_again(t0 + Duration::from_millis(RETRY_MS)));
    }

    #[test]
    fn one_capture_for_the_window_and_the_mini() {
        let mut s = Shared::default();
        assert!(s.acquire());
        assert!(!s.acquire());
        assert!(!s.release());
        assert!(s.release());
        assert!(!s.release());
    }

    #[test]
    fn nothing_is_captured_in_this_version() {
        let mut b = NoCapture;
        assert!(!apply(&mut b, decide(on())));
    }

    /// Rule 4: the texture never comes to the CPU. Reading a GPU texture back needs a staging
    /// texture (`D3D11_USAGE_STAGING` / `CPU_ACCESS_READ`, `Map`); this module may never name one.
    #[test]
    fn the_capture_never_reads_the_texture_back() {
        let src = include_str!("refract.rs");
        let code = &src[..src.find("#[cfg(test)]").unwrap()];
        for needle in [["USAGE", "_STAGING"].concat(), ["CPU_ACCESS", "_READ"].concat(), ["CopyResource", "("].concat(), [".Map", "("].concat()] {
            assert!(!code.contains(&needle), "refract.rs names {needle}");
        }
    }
}
