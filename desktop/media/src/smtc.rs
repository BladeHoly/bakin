//! The keyboard's media keys and Windows' media overlay (volume flyout, lock
//! screen) for the native player: SystemMediaTransportControls, tied to a
//! small hidden window of their own on a thread with a message loop, so they
//! work while Bakin's window doesn't exist (it is closed in the tray).
//! Button presses become player commands (the owner's `on_button`); the player's
//! state (song, cover, playing or paused) is shown there.
//!
//! No UI toolkit here: the Tauri shell and the native app (PLAN-1.0 §3) both
//! create it, each telling it how to run a command and where a cover comes from.

use std::sync::{Arc, Mutex};

use serde_json::Value;
use windows::core::HSTRING;
use windows::Foundation::TypedEventHandler;
use windows::Media::{
    MediaPlaybackStatus, MediaPlaybackType, SystemMediaTransportControls, SystemMediaTransportControlsButton,
    SystemMediaTransportControlsButtonPressedEventArgs,
};
use windows::Storage::Streams::{DataWriter, InMemoryRandomAccessStream, RandomAccessStreamReference};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::WinRT::ISystemMediaTransportControlsInterop;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DispatchMessageW, GetMessageW, TranslateMessage, MSG, WINDOW_EX_STYLE, WS_POPUP,
};

use crate::player::Track;

/// Whether this Bakin takes the media keys: always, except a silent test copy (`BAKIN_MUTE`) or one
/// driven by the test probe (`BAKIN_PROBE=1`): the keys and Windows' overlay are the user's, for
/// the Bakin they listen to.
pub fn wanted() -> bool {
    wanted_from(std::env::var_os("BAKIN_MUTE").is_some(), std::env::var("BAKIN_PROBE").ok().as_deref())
}

/// [`wanted`]'s rule, apart from the environment.
pub fn wanted_from(mute: bool, probe: Option<&str>) -> bool {
    !mute && probe != Some("1")
}

/// The player command for a button Windows sends (a media key, a mouse button mapped to
/// play/pause, the overlay's buttons). Stop pauses: Bakin keeps the queue and the place.
pub fn command_for(button: SystemMediaTransportControlsButton) -> Option<&'static str> {
    Some(match button {
        SystemMediaTransportControlsButton::Play => "play",
        SystemMediaTransportControlsButton::Pause | SystemMediaTransportControlsButton::Stop => "pause",
        SystemMediaTransportControlsButton::Next => "next",
        SystemMediaTransportControlsButton::Previous => "prev",
        _ => return None,
    })
}

/// Stopped with no song, else playing or paused as the player says (paused when it doesn't).
fn status_of(state: &Value) -> MediaPlaybackStatus {
    status(state.get("track").is_some_and(|t| !t.is_null()), state.get("playing").and_then(|p| p.as_bool()))
}

fn status(has_track: bool, playing: Option<bool>) -> MediaPlaybackStatus {
    match (has_track, playing) {
        (false, _) => MediaPlaybackStatus::Stopped,
        (true, Some(true)) => MediaPlaybackStatus::Playing,
        _ => MediaPlaybackStatus::Paused,
    }
}

fn track_text(track: &Value, key: &str) -> String {
    track.get(key).and_then(|v| v.as_str()).unwrap_or("").to_string()
}

/// The song's title, or its file name when it has none.
fn title_of(track: &Value) -> String {
    let title = track_text(track, "title");
    if title.is_empty() { track_text(track, "name") } else { title }
}

/// What the overlay shows of a song.
struct Shown {
    id: String,
    title: String,
    artist: String,
    album: String,
    path: String,
}

type CoverFn = dyn Fn(&str, &str) -> Option<Vec<u8>> + Send + Sync;

struct Inner {
    controls: SystemMediaTransportControls,
    shown: Mutex<String>, // id of the song on display
    /// The cover of a song (item id, path) as JPEG bytes, or None.
    cover: Box<CoverFn>,
}

/// The media controls. Cheap to clone; every clone is the same controls.
#[derive(Clone)]
pub struct Smtc(Arc<Inner>);

// The controls are an agile WinRT object: usable from any thread.
unsafe impl Send for Inner {}
unsafe impl Sync for Inner {}

impl Smtc {
    /// Creates the controls (enabled: Bakin owns the media keys from now on). `on_button` gets
    /// "play", "pause", "next" or "prev" on a WinRT thread; `cover` is asked off the caller's
    /// thread for the song shown.
    pub fn create(
        on_button: impl Fn(&'static str) + Send + Sync + 'static,
        cover: impl Fn(&str, &str) -> Option<Vec<u8>> + Send + Sync + 'static,
    ) -> Option<Smtc> {
        // a hidden window and its message loop, on their own thread for good
        let (tx, rx) = std::sync::mpsc::channel::<Option<SystemMediaTransportControls>>();
        std::thread::Builder::new()
            .name("bakin-media-keys".into())
            .spawn(move || unsafe {
                let hwnd = CreateWindowExW(
                    WINDOW_EX_STYLE(0x80), // WS_EX_TOOLWINDOW: never in the taskbar
                    windows::core::w!("STATIC"),
                    windows::core::w!("Bakin"),
                    WS_POPUP,
                    0, 0, 0, 0,
                    None, None, None, None,
                );
                let controls = hwnd.ok().and_then(|h: HWND| {
                    let interop = windows::core::factory::<SystemMediaTransportControls, ISystemMediaTransportControlsInterop>().ok()?;
                    interop.GetForWindow::<SystemMediaTransportControls>(h).ok()
                });
                let ok = controls.is_some();
                let _ = tx.send(controls);
                if !ok {
                    return;
                }
                let mut msg = MSG::default();
                while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            })
            .ok()?;
        let controls = rx.recv().ok()??;
        let _ = controls.SetIsEnabled(true);
        let _ = controls.SetIsPlayEnabled(true);
        let _ = controls.SetIsPauseEnabled(true);
        let _ = controls.SetIsNextEnabled(true);
        let _ = controls.SetIsPreviousEnabled(true);
        let _ = controls.SetIsStopEnabled(true);
        let handler = TypedEventHandler::<SystemMediaTransportControls, SystemMediaTransportControlsButtonPressedEventArgs>::new(
            move |_, args| {
                if let Some(cmd) = args.as_ref().and_then(|a| a.Button().ok()).and_then(command_for) {
                    on_button(cmd);
                }
                Ok(())
            },
        );
        controls.ButtonPressed(&handler).ok()?;
        Some(Smtc(Arc::new(Inner { controls, shown: Mutex::new(String::new()), cover: Box::new(cover) })))
    }

    /// Shows the player's state (a "state" event's JSON).
    pub fn update(&self, state: &Value) {
        let _ = self.0.controls.SetPlaybackStatus(status_of(state));
        let Some(track) = state.get("track").filter(|t| !t.is_null()) else { return };
        self.show(Shown {
            id: track_text(track, "id"),
            title: title_of(track),
            artist: track_text(track, "artist"),
            album: track_text(track, "album"),
            path: track_text(track, "path"),
        });
    }

    /// Shows the player's state, read from [`crate::Live`] (no JSON).
    pub fn update_from(&self, track: Option<&Track>, playing: bool) {
        let _ = self.0.controls.SetPlaybackStatus(status(track.is_some(), Some(playing)));
        let Some(t) = track else { return };
        let title = if t.title.is_empty() { t.name.clone() } else { t.title.clone() };
        self.show(Shown { id: t.id.clone(), title, artist: t.artist.clone(), album: t.album.clone(), path: t.path.clone() });
    }

    fn show(&self, s: Shown) {
        {
            let mut shown = self.0.shown.lock().unwrap();
            if *shown == s.id {
                return;
            }
            *shown = s.id.clone();
        }
        if let Ok(updater) = self.0.controls.DisplayUpdater() {
            let _ = updater.SetType(MediaPlaybackType::Music);
            if let Ok(props) = updater.MusicProperties() {
                let _ = props.SetTitle(&HSTRING::from(s.title));
                let _ = props.SetArtist(&HSTRING::from(s.artist));
                let _ = props.SetAlbumTitle(&HSTRING::from(s.album));
            }
            let _ = updater.Update();
        }
        // the cover the library cached (or the engine, if it is awake), off this thread
        let me = self.clone();
        std::thread::spawn(move || {
            let Some(bytes) = (me.0.cover)(&s.id, &s.path) else { return };
            if *me.0.shown.lock().unwrap() != s.id {
                return; // another song by now
            }
            let _ = me.set_cover(&bytes);
        });
    }

    fn set_cover(&self, jpeg: &[u8]) -> windows::core::Result<()> {
        let stream = InMemoryRandomAccessStream::new()?;
        let writer = DataWriter::CreateDataWriter(&stream.GetOutputStreamAt(0)?)?;
        writer.WriteBytes(jpeg)?;
        writer.StoreAsync()?.join()?;
        writer.FlushAsync()?.join()?;
        writer.DetachStream()?;
        let updater = self.0.controls.DisplayUpdater()?;
        updater.SetThumbnail(&RandomAccessStreamReference::CreateFromStream(&stream)?)?;
        updater.Update()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn what_windows_shows() {
        assert_eq!(status_of(&json!({})), MediaPlaybackStatus::Stopped);
        assert_eq!(status_of(&json!({"track": null, "playing": true})), MediaPlaybackStatus::Stopped);
        assert_eq!(status_of(&json!({"track": {"id": "a"}, "playing": true})), MediaPlaybackStatus::Playing);
        assert_eq!(status_of(&json!({"track": {"id": "a"}, "playing": false})), MediaPlaybackStatus::Paused);
        assert_eq!(status_of(&json!({"track": {"id": "a"}})), MediaPlaybackStatus::Paused);
        // the same from the live state
        assert_eq!(status(true, Some(true)), MediaPlaybackStatus::Playing);
        assert_eq!(status(false, Some(true)), MediaPlaybackStatus::Stopped);
    }

    /// C1010: every button Windows sends becomes the player's command; the keys are taken unless
    /// this is a silent or probe-driven test copy.
    #[test]
    fn the_media_keys_reach_the_player() {
        use SystemMediaTransportControlsButton as B;
        assert_eq!(command_for(B::Play), Some("play"));
        assert_eq!(command_for(B::Pause), Some("pause"));
        assert_eq!(command_for(B::Stop), Some("pause"));
        assert_eq!(command_for(B::Next), Some("next"));
        assert_eq!(command_for(B::Previous), Some("prev"));
        assert_eq!(command_for(B::Record), None);
        assert!(wanted_from(false, None));
        assert!(wanted_from(false, Some("0")));
        assert!(!wanted_from(true, None), "BAKIN_MUTE: a test copy");
        assert!(!wanted_from(false, Some("1")), "the probe: a test copy");
        // the main window makes them (it used to be only `bakin --mini`)
        let main = std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../app/src/main.rs")).unwrap();
        assert!(main.contains(".media_keys(&data_dir)"), "the main window's player has no media keys");
    }

    #[test]
    fn a_song_without_a_title_shows_its_name() {
        assert_eq!(title_of(&json!({"title": "Tema", "name": "tema.opus"})), "Tema");
        assert_eq!(title_of(&json!({"title": "", "name": "tema.opus"})), "tema.opus");
        assert_eq!(title_of(&json!({"title": 3})), "");
        assert_eq!(track_text(&json!({"artist": "X"}), "album"), "");
    }
}
