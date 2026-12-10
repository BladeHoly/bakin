//! Motion (PLAN-1.0 A11, DESIGN §1 «Calmo»): every animation lasts 150–250 ms and runs once;
//! none loops. They're all off when Windows' «Efectos de animación» is off
//! (`SPI_GETCLIENTAREAANIMATION`, read once at start) or with `BAKIN_NO_ANIM=1` (captures and
//! tests: the frame is the final state at once).
//!
//! Use [`fade_in`] / [`rise_in`] (or [`animation`] for a custom one); never `Animation::repeat`
//! (a test greps the crate for it).

use std::sync::OnceLock;
use std::time::Duration;

use gpui::{Animation, AnimationExt, ElementId, IntoElement, Styled};

/// The shortest and the longest animation (DESIGN §1).
pub const MIN_MS: u64 = 150;
pub const MAX_MS: u64 = 250;
/// The usual one: a fade, a dialog rising in.
pub const DEFAULT_MS: u64 = 200;

static ENABLED: OnceLock<bool> = OnceLock::new();

/// Reads the switches once (call it at start; [`enabled`] does it lazily too).
pub fn init() {
    let _ = enabled();
}

/// Whether Bakin animates at all: `BAKIN_NO_ANIM=1` turns it off; otherwise Windows' setting.
pub fn enabled() -> bool {
    *ENABLED.get_or_init(|| {
        // a test copy that checks an animation itself (QA C1015's fade) has it whatever Windows says
        if crate::window::is_test_copy() && std::env::var("BAKIN_ANIM").is_ok_and(|v| v == "1") {
            return true;
        }
        decide(std::env::var("BAKIN_NO_ANIM").ok().as_deref(), system_animations)
    })
}

/// The rule, apart from the environment, so it can be tested.
pub fn decide(no_anim: Option<&str>, system: impl FnOnce() -> bool) -> bool {
    match no_anim {
        Some(v) if !v.is_empty() && v != "0" => false,
        _ => system(),
    }
}

/// Windows' «Mostrar animaciones en Windows» (Accessibility › Visual effects).
#[cfg(windows)]
pub fn system_animations() -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{
        SystemParametersInfoW, SPI_GETCLIENTAREAANIMATION, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
    };
    let mut on = windows::core::BOOL(1);
    let ok = unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some(&mut on as *mut _ as *mut _),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    };
    // If Windows can't say, animate (the default).
    ok.is_err() || on.as_bool()
}

#[cfg(not(windows))]
pub fn system_animations() -> bool {
    true
}

/// A duration clamped to 150–250 ms.
pub fn duration(ms: u64) -> Duration {
    Duration::from_millis(ms.clamp(MIN_MS, MAX_MS))
}

/// A one-shot animation of `ms` (clamped), eased out. Never repeats.
pub fn animation(ms: u64) -> Animation {
    Animation::new(duration(ms)).with_easing(ease_out)
}

/// Cubic ease-out: fast at first, settling at the end.
pub fn ease_out(t: f32) -> f32 {
    let u = 1.0 - t.clamp(0.0, 1.0);
    1.0 - u * u * u
}

/// Fades the element in once (opacity 0 → 1), or shows it as is when motion is off.
pub fn fade_in<E>(id: impl Into<ElementId>, element: E) -> gpui::AnyElement
where
    E: IntoElement + Styled + 'static,
{
    if !enabled() {
        return element.into_any_element();
    }
    element
        .with_animation(id, animation(DEFAULT_MS), |el, t| el.opacity(t))
        .into_any_element()
}

/// Fades in while rising `rise` px (a dialog, a toast), once.
pub fn rise_in<E>(id: impl Into<ElementId>, rise: f32, element: E) -> gpui::AnyElement
where
    E: IntoElement + Styled + 'static,
{
    if !enabled() {
        return element.into_any_element();
    }
    element
        .with_animation(id, animation(DEFAULT_MS), move |el, t| {
            el.opacity(t).mt(gpui::px(rise * (1.0 - t)))
        })
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bakin_no_anim_wins_over_windows() {
        assert!(!decide(Some("1"), || true));
        assert!(!decide(Some("yes"), || true));
        assert!(decide(Some("0"), || true));
        assert!(decide(None, || true));
        assert!(!decide(None, || false));
        assert!(!decide(Some(""), || false));
    }

    #[test]
    fn durations_stay_between_150_and_250_ms() {
        assert_eq!(duration(0), Duration::from_millis(150));
        assert_eq!(duration(200), Duration::from_millis(200));
        assert_eq!(duration(5000), Duration::from_millis(250));
        assert!((MIN_MS..=MAX_MS).contains(&DEFAULT_MS));
        assert_eq!(ease_out(0.0), 0.0);
        assert_eq!(ease_out(1.0), 1.0);
    }

    #[test]
    fn reads_windows_setting_without_failing() {
        // whatever the user chose, the call answers (and never panics)
        let _ = system_animations();
    }

    /// No animation loops (DESIGN §1, OPT A6): `.repeat()` appears nowhere in the crate.
    #[test]
    fn no_animation_repeats() {
        let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        // Animation::repeat() takes no argument (str::repeat(n) does, and is fine)
        let needle = [".repeat", "()"].concat();
        let needle2 = [".repeat", "_synced()"].concat();
        for file in crate::registry::tests_support::rust_files(&src) {
            let text = std::fs::read_to_string(&file).unwrap();
            for (n, line) in text.lines().enumerate() {
                let code = line.split("//").next().unwrap_or("");
                assert!(!code.contains(&needle) && !code.contains(&needle2), "{}:{} loops an animation", file.display(), n + 1);
            }
        }
    }
}
