//! Z7: system integration inside GPUI's message loop. Tray (tray-icon + muda),
//! a global hotkey registered and unregistered (never pressed), the SMTC
//! interop on a hidden window of this thread (never enabled: the user's Bakin
//! owns the media keys), single instance (named mutex + named pipe), the toast
//! notifier (created, never shown) and the bakin:// registration path
//! (compiled, never run: no registry writes).

use std::io::Write;
use std::sync::mpsc;

use serde_json::{json, Value};
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HANDLE, HWND};
use windows::Win32::Storage::FileSystem::{ReadFile, PIPE_ACCESS_INBOUND};
use windows::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, PIPE_READMODE_MESSAGE,
    PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_MESSAGE, PIPE_WAIT,
};
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::WindowsAndMessaging::{CreateWindowExW, DestroyWindow, WINDOW_EX_STYLE, WS_POPUP};

pub const MUTEX_NAME: &str = "Local\\BakinProtoShell-Instance-Mutex";
pub const PIPE_NAME: &str = r"\\.\pipe\BakinProtoShell-Instance-Pipe";

// ---------- single instance ----------

pub enum Instance {
    /// We are the first: keep the mutex; messages from later copies arrive here.
    Primary { _mutex: HANDLE, rx: mpsc::Receiver<String> },
    /// Another copy runs: hand it our arguments.
    Secondary,
}

pub fn acquire_instance() -> Instance {
    unsafe {
        let mutex = CreateMutexW(None, true, &HSTRING::from(MUTEX_NAME)).unwrap_or_default();
        if GetLastError() == ERROR_ALREADY_EXISTS {
            let _ = CloseHandle(mutex);
            return Instance::Secondary;
        }
        let (tx, rx) = mpsc::channel();
        std::thread::Builder::new()
            .name("proto-instance-pipe".into())
            .spawn(move || pipe_server(tx))
            .ok();
        Instance::Primary { _mutex: mutex, rx }
    }
}

fn pipe_server(tx: mpsc::Sender<String>) {
    loop {
        let pipe = unsafe {
            CreateNamedPipeW(
                &HSTRING::from(PIPE_NAME),
                PIPE_ACCESS_INBOUND,
                PIPE_TYPE_MESSAGE | PIPE_READMODE_MESSAGE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
                1,
                0,
                8192,
                0,
                None,
            )
        };
        if pipe.is_invalid() {
            return;
        }
        unsafe {
            let _ = ConnectNamedPipe(pipe, None);
            let mut buf = vec![0u8; 8192];
            let mut read = 0u32;
            if ReadFile(pipe, Some(&mut buf), Some(&mut read), None).is_ok() {
                buf.truncate(read as usize);
                let _ = tx.send(String::from_utf8_lossy(&buf).into_owned());
            }
            let _ = DisconnectNamedPipe(pipe);
            let _ = CloseHandle(pipe);
        }
    }
}

/// Second copy: writes its arguments (e.g. a bakin:// link) to the first.
pub fn forward_to_primary(args: &[String]) -> std::io::Result<()> {
    let mut last = None;
    for _ in 0..20 {
        match std::fs::OpenOptions::new().write(true).open(PIPE_NAME) {
            Ok(mut f) => return f.write_all(args.join("\n").as_bytes()),
            Err(e) => {
                last = Some(e);
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
        }
    }
    Err(last.unwrap())
}

// ---------- tray ----------

pub struct Tray {
    pub _icon: tray_icon::TrayIcon,
    pub show_id: tray_icon::menu::MenuId,
    pub quit_id: tray_icon::menu::MenuId,
}

fn generated_icon() -> tray_icon::Icon {
    // 32x32 generated disc (no user images)
    let mut rgba = vec![0u8; 32 * 32 * 4];
    for y in 0..32 {
        for x in 0..32 {
            let (dx, dy) = (x as f32 - 15.5, y as f32 - 15.5);
            let i = (y * 32 + x) * 4;
            if dx * dx + dy * dy < 15.0 * 15.0 {
                rgba[i..i + 4].copy_from_slice(&[0x6a, 0x4c, 0xff, 0xff]);
            }
        }
    }
    tray_icon::Icon::from_rgba(rgba, 32, 32).expect("icon")
}

/// Created on GPUI's thread: its hidden window's messages are pumped by
/// GPUI's GetMessage/DispatchMessage loop.
pub fn create_tray() -> Result<Tray, String> {
    use tray_icon::menu::{Menu, MenuItem, PredefinedMenuItem};
    let menu = Menu::new();
    let show = MenuItem::new("Mostrar prototipo", true, None);
    let quit = MenuItem::new("Salir del prototipo", true, None);
    menu.append_items(&[&show, &PredefinedMenuItem::separator(), &quit])
        .map_err(|e| e.to_string())?;
    let icon = tray_icon::TrayIconBuilder::new()
        .with_tooltip("Bakin · prototipo (paso cero)")
        .with_icon(generated_icon())
        .with_menu(Box::new(menu))
        .build()
        .map_err(|e| e.to_string())?;
    Ok(Tray { _icon: icon, show_id: show.id().clone(), quit_id: quit.id().clone() })
}

// ---------- global hotkey ----------

/// Registers Ctrl+Alt+Shift+F12 and unregisters it right away. Never pressed.
pub fn hotkey_roundtrip() -> Value {
    use global_hotkey::hotkey::{Code, HotKey, Modifiers};
    use global_hotkey::GlobalHotKeyManager;
    let manager = match GlobalHotKeyManager::new() {
        Ok(m) => m,
        Err(e) => return json!({"ok": false, "error": e.to_string()}),
    };
    let hk = HotKey::new(Some(Modifiers::CONTROL | Modifiers::ALT | Modifiers::SHIFT), Code::F12);
    let reg = manager.register(hk);
    let unreg = if reg.is_ok() { manager.unregister(hk).map_err(|e| e.to_string()) } else { Ok(()) };
    json!({
        "ok": reg.is_ok() && unreg.is_ok(),
        "combo": "Ctrl+Alt+Shift+F12",
        "register": reg.map_err(|e| e.to_string()).err(),
        "unregister": unreg.err(),
    })
}

// ---------- SMTC ----------

/// The interop on a hidden window created on THIS (GPUI's) thread. Read-only:
/// IsEnabled stays false so the user's Bakin keeps the media keys.
pub fn smtc_probe() -> Value {
    use windows::Media::SystemMediaTransportControls;
    use windows::Win32::System::WinRT::ISystemMediaTransportControlsInterop;
    unsafe {
        let hwnd = match CreateWindowExW(
            WINDOW_EX_STYLE(0x80),
            w!("STATIC"),
            w!("BakinProtoSmtc"),
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            None,
            None,
        ) {
            Ok(h) => h,
            Err(e) => return json!({"ok": false, "error": e.to_string()}),
        };
        let r = (|| -> windows::core::Result<bool> {
            let interop = windows::core::factory::<
                SystemMediaTransportControls,
                ISystemMediaTransportControlsInterop,
            >()?;
            let c: SystemMediaTransportControls = interop.GetForWindow(hwnd)?;
            let enabled = c.IsEnabled()?;
            // never leave a session of ours around: the user's Bakin owns the media keys
            let _ = c.SetIsEnabled(false);
            Ok(enabled)
        })();
        let _ = DestroyWindow(hwnd);
        match r {
            Ok(enabled) => json!({"ok": true, "is_enabled_by_default": enabled, "disabled_right_away": true, "thread": "gpui main"}),
            Err(e) => json!({"ok": false, "error": e.to_string()}),
        }
    }
}

// ---------- toast ----------

/// Creates the toast notifier for an AUMID without showing anything and
/// without the registry (gpui-pre's show_system_notification would write
/// HKCU\Software\Classes\AppUserModelId\<id>, so it is NOT called here).
pub fn toast_probe(aumid: &str) -> Value {
    use windows::UI::Notifications::ToastNotificationManager;
    let notifier = ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(aumid));
    // 0 Enabled, 1 DisabledForApplication, 2 DisabledForUser, 3 GroupPolicy, 4 Manifest
    let setting = notifier.as_ref().ok().map(|n| n.Setting().map(|s| s.0).map_err(|e| e.to_string()));
    // the toast XML (built, never shown)
    let xml = (|| -> windows::core::Result<()> {
        let doc = windows::Data::Xml::Dom::XmlDocument::new()?;
        doc.LoadXml(&HSTRING::from(
            "<toast><visual><binding template=\"ToastGeneric\"><text>Bakin</text><text>prueba</text></binding></visual><audio silent=\"true\"/></toast>",
        ))?;
        let _toast = windows::UI::Notifications::ToastNotification::CreateToastNotification(&doc)?;
        Ok(())
    })();
    json!({
        "aumid": aumid,
        "notifier_created": notifier.is_ok(),
        "notifier_error": notifier.err().map(|e| e.to_string()),
        "setting": setting.as_ref().and_then(|s| s.as_ref().ok().copied()),
        "setting_error": setting.and_then(|s| s.err()),
        "toast_xml_built": xml.is_ok(),
        "shown": false,
    })
}

// ---------- bakin:// (compile-only) ----------

/// What the 1.0 will do on every start (like links.rs/tauri-plugin-deep-link):
/// HKCU\Software\Classes\<scheme>\shell\open\command = "<exe>" "%1".
/// NEVER called by the prototype (it would write the registry); it exists so
/// the path is type-checked. Gated behind a flag nobody passes.
#[allow(dead_code)]
pub fn register_scheme_never_called(scheme: &str) -> windows::core::Result<()> {
    use windows::Win32::System::Registry::{
        RegCloseKey, RegCreateKeyExW, RegSetValueExW, HKEY, HKEY_CURRENT_USER, KEY_WRITE,
        REG_OPTION_NON_VOLATILE, REG_SZ,
    };
    let exe = std::env::current_exe().map_err(|_| windows::core::Error::empty())?;
    let set = |path: String, name: Option<&str>, value: String| -> windows::core::Result<()> {
        unsafe {
            let mut key = HKEY::default();
            RegCreateKeyExW(
                HKEY_CURRENT_USER,
                &HSTRING::from(path),
                None,
                None,
                REG_OPTION_NON_VOLATILE,
                KEY_WRITE,
                None,
                &mut key,
                None,
            )
            .ok()?;
            let wide: Vec<u16> = value.encode_utf16().chain(Some(0)).collect();
            let bytes = std::slice::from_raw_parts(wide.as_ptr() as *const u8, wide.len() * 2);
            let name_h = name.map(HSTRING::from);
            let r = RegSetValueExW(
                key,
                name_h.as_ref().map(|h| PCWSTR(h.as_ptr())).unwrap_or(PCWSTR::null()),
                None,
                REG_SZ,
                Some(bytes),
            )
            .ok();
            let _ = RegCloseKey(key);
            r
        }
    };
    let base = format!(r"Software\Classes\{scheme}");
    set(base.clone(), None, format!("URL:{scheme}"))?;
    set(base.clone(), Some("URL Protocol"), String::new())?;
    set(format!(r"{base}\shell\open\command"), None, format!("\"{}\" \"%1\"", exe.display()))
}

#[allow(dead_code)]
fn _unused(_: HWND) {}
