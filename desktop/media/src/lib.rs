//! bakin-media: Bakin's music inside the app's process (PLAN-1.0 §3, α2), used by the native app
//! (`desktop/app`; the 0.x Tauri shell shared it until β B3). No UI toolkit here.
//!
//! * [`player`]: the player (Symphonia + WASAPI), its queue and `player.json` — moved from
//!   the Tauri shell's player without a change in behaviour.
//! * [`live`]: the player's state for a window in the same process, without JSON (M3).
//! * [`smtc`]: the media keys and Windows' media overlay (Windows only).
//! * [`covers`]: a song's cover from the engine's cache, never waking the engine.
//! * [`lyrics`]: a song's local `.lrc` and its parsing, as `bakin/lyrics.py` (M2).

pub mod covers;
pub mod live;
pub mod lyrics;
pub mod player;
#[cfg(windows)]
pub mod smtc;

pub use live::{Live, Snapshot};
pub use player::{Options, Player, Track};
