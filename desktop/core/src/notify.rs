//! Windows' notifications from the shell (PAR §13 «avisos de Windows»; PLAN-1.0 α6 D4): a toast
//! with Bakin's AppUserModelID, shown by the native binary itself (no page, no WebView).
//!
//! Test-safe on purpose: in a test copy (`BAKIN_HOME`) nothing reaches Windows — the toast goes
//! to `<data>/notifications.jsonl` for the smoke to read — and nothing here ever writes the
//! registry or a shortcut. Registering the AUMID (the Start menu shortcut with
//! `System.AppUserModel.ID`) is the installer's job (β), the same id the Tauri bundle uses.

use std::path::Path;

/// The installed app's AppUserModelID (tauri.conf.json's `identifier`).
pub const AUMID: &str = "dev.bakin.desktop";

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\'', "&apos;")
}

/// What a click on a toast opens (β part 4): Windows starts `bakin://show` by protocol, the
/// installed `bakin.exe "bakin://show"` (HKCU\Software\Classes\bakin, the installer's) hands it to
/// the running Bakin (links.rs: one Bakin per data folder), which shows and focuses its window; if
/// none runs, it starts. Works after Bakin closed too (the toast waits in the Action Center) and
/// needs no COM activator.
pub const CLICK: &str = "bakin://show";

/// The toast's XML (ToastGeneric: a title and a line; a click opens Bakin: [`CLICK`]).
pub fn toast_xml(title: &str, body: &str) -> String {
    format!("<toast launch=\"{CLICK}\" activationType=\"protocol\"><visual><binding template=\"ToastGeneric\"><text>{}</text><text>{}</text></binding></visual></toast>", esc(title), esc(body))
}

/// A test copy's notifications file, when this is one.
pub fn sink(app_dir: &Path) -> Option<std::path::PathBuf> {
    std::env::var_os("BAKIN_HOME").map(|_| app_dir.join("notifications.jsonl"))
}

/// Shows a notification (or, in a test copy, writes it down). Never blocks for long, never fails
/// loudly: a missing AUMID just shows nothing.
pub fn show(app_dir: &Path, title: &str, body: &str) -> Result<(), String> {
    if let Some(f) = sink(app_dir) {
        use std::io::Write;
        let line = serde_json::json!({"title": title, "body": body, "aumid": AUMID, "xml": toast_xml(title, body)}).to_string();
        let mut fh = std::fs::OpenOptions::new().create(true).append(true).open(f).map_err(|e| e.to_string())?;
        return writeln!(fh, "{line}").map_err(|e| e.to_string());
    }
    // on a thread of its own (MTA): a WinRT call across processes from the window's thread (an STA)
    // runs COM's modal loop, which dispatches the window's messages in the middle of whatever the
    // window was doing (QA C1013)
    #[cfg(windows)]
    {
        let xml = toast_xml(title, body);
        std::thread::spawn(move || -> Result<(), String> {
            use windows::core::HSTRING;
            use windows::Data::Xml::Dom::XmlDocument;
            use windows::UI::Notifications::{ToastNotification, ToastNotificationManager};
            let doc = XmlDocument::new().map_err(|e| e.to_string())?;
            doc.LoadXml(&HSTRING::from(xml)).map_err(|e| e.to_string())?;
            let toast = ToastNotification::CreateToastNotification(&doc).map_err(|e| e.to_string())?;
            let notifier = ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(AUMID)).map_err(|e| e.to_string())?;
            notifier.Show(&toast).map_err(|e| e.to_string())
        })
        .join()
        .map_err(|_| "no se pudo avisar".to_string())??;
    }
    let _ = app_dir;
    Ok(())
}

/// Introduces Bakin's AUMID to Windows the way an app without an installer shortcut can (β part
/// 2): `HKCU\Software\Classes\AppUserModelId\<AUMID>` with `DisplayName` «Bakin» and `IconUri`
/// (the icon copied to `<data>/bakin-notify.png`), and this process' explicit AUMID, so toasts
/// show with Bakin's name and icon even before the installer's Start menu shortcut exists. Only
/// when `real` (the installed Bakin); a test copy, or a build that isn't installed, writes
/// `<data>/aumid.json` with what it would have written and touches nothing of Windows.
pub fn register_aumid(app_dir: &Path, icon_png: &[u8], real: bool) -> Result<serde_json::Value, String> {
    // the installed Bakin: the icon the installer put next to it (removed with it); else a copy
    // in the data folder
    let installed_icon = std::env::current_exe().ok().and_then(|e| Some(e.parent()?.join("bakin.png"))).filter(|p| real && p.is_file());
    let icon = installed_icon.unwrap_or_else(|| app_dir.join("bakin-notify.png"));
    let _ = std::fs::create_dir_all(app_dir);
    if !icon.is_file() {
        std::fs::write(&icon, icon_png).map_err(|e| e.to_string())?;
    }
    let key = format!(r"Software\Classes\AppUserModelId\{AUMID}");
    let real = real && sink(app_dir).is_none();
    let out = serde_json::json!({ "aumid": AUMID, "key": format!(r"HKCU\{key}"), "display_name": "Bakin", "icon": icon, "real": real });
    if !real {
        std::fs::write(app_dir.join("aumid.json"), serde_json::to_vec_pretty(&out).unwrap_or_default()).map_err(|e| e.to_string())?;
        return Ok(out);
    }
    #[cfg(windows)]
    // SAFETY: values under the user's own hive, the key closed right after; the process' own id
    unsafe {
        use windows::core::HSTRING;
        use windows::Win32::System::Registry::{RegCloseKey, RegCreateKeyExW, RegSetValueExW, HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE, REG_OPTION_NON_VOLATILE, REG_SZ};
        let mut h = HKEY::default();
        RegCreateKeyExW(HKEY_CURRENT_USER, &HSTRING::from(key.as_str()), None, None, REG_OPTION_NON_VOLATILE, KEY_SET_VALUE, None, &mut h, None).ok().map_err(|e| e.to_string())?;
        for (name, value) in [("DisplayName", "Bakin".to_string()), ("IconUri", icon.display().to_string())] {
            let wide: Vec<u16> = value.encode_utf16().chain(std::iter::once(0)).collect();
            let bytes = std::slice::from_raw_parts(wide.as_ptr() as *const u8, wide.len() * 2);
            let _ = RegSetValueExW(h, &HSTRING::from(name), None, REG_SZ, Some(bytes));
        }
        let _ = RegCloseKey(h);
        let _ = windows::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID(&HSTRING::from(AUMID));
    }
    Ok(out)
}

/// The installed Bakin: its exe sits next to the installer's `uninstall.exe` and this isn't a
/// test copy. Only it writes the user's registry (AUMID, the extension's host); a build run from
/// `target/` or a zip elsewhere never does (the installed Tauri app owns those keys until 1.0).
pub fn installed(exe: &Path) -> bool {
    std::env::var_os("BAKIN_HOME").is_none() && exe.parent().is_some_and(|d| d.join("uninstall.exe").is_file())
}

/// What a queue change is worth telling while the user is away (`queue_notice` of the Tauri
/// shell, `notifyIfAway` of the web): it had work and now it's empty, or it paused for a reason not
/// told yet. Nothing on the first state seen. → (title, body), in Spanish (the caller translates).
pub fn queue_notice(prev: Option<&(i64, bool, String)>, total: i64, paused: bool, reason: &str) -> Option<(&'static str, String)> {
    let (prev_total, _, prev_reason) = prev?;
    if *prev_total > 0 && total == 0 && !paused {
        Some(("Bakin terminó", "La cola quedó vacía: todo lo pendiente ya se procesó.".into()))
    } else if paused && !reason.is_empty() && reason != prev_reason.as_str() {
        Some(("Bakin pausó la cola", reason.to_string()))
    } else {
        None
    }
}

/// «Avisos de Windows» (Configuración › General; `bakin.notify`, on by default).
pub fn wanted(app_dir: &Path) -> bool {
    crate::ui_state::UiState::load(&crate::ui_state::path(app_dir)).get("notify") != Some("off")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn queue_notices_like_the_shell() {
        assert_eq!(queue_notice(None, 0, false, ""), None);
        let busy = (3, false, String::new());
        assert_eq!(queue_notice(Some(&busy), 0, false, "").unwrap().0, "Bakin terminó");
        assert_eq!(queue_notice(Some(&busy), 2, false, ""), None);
        let n = queue_notice(Some(&busy), 2, true, "Se llegó al límite diario").unwrap();
        assert_eq!(n, ("Bakin pausó la cola", "Se llegó al límite diario".to_string()));
        let told = (2, true, "Se llegó al límite diario".to_string());
        assert_eq!(queue_notice(Some(&told), 2, true, "Se llegó al límite diario"), None);
    }

    #[test]
    fn a_test_copy_writes_its_toasts_down() {
        if std::env::var_os("BAKIN_HOME").is_none() {
            assert!(sink(Path::new("x")).is_none());
        }
    }

    #[test]
    fn the_xml_is_escaped() {
        let x = toast_xml("Listo: <a> & \"b\"", "c'd");
        assert!(x.contains("Listo: &lt;a&gt; &amp; &quot;b&quot;"));
        assert!(x.contains("c&apos;d"));
        assert!(x.starts_with("<toast "));
        // QA C488: a click opens Bakin by protocol (the installer registers bakin://)
        assert!(x.contains(r#"launch="bakin://show" activationType="protocol""#), "{x}");
        assert_eq!(crate::notify::CLICK, "bakin://show");
    }
}
