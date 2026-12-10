//! Bakin's version, compiled in (`update::VERSION`): `BAKIN_VERSION` when the release (or the
//! update test) sets it, else this crate's version (`desktop/app/Cargo.toml`, the one source of
//! the version, bumped with the others on each release; it was `tauri.conf.json` until β B3).
//! Also Bakin's icon, compiled into the exe (`icon`).

use std::path::Path;

fn main() {
    println!("cargo:rerun-if-env-changed=BAKIN_VERSION");
    let version = std::env::var("BAKIN_VERSION").ok().filter(|v| !v.trim().is_empty());
    let version = version.unwrap_or_else(|| std::env::var("CARGO_PKG_VERSION").unwrap());
    println!("cargo:rustc-env=BAKIN_VERSION={}", version.trim());
    icon();
}

/// Bakin's icon inside bakin.exe, as resource 1: what GPUI gives its windows (the main one and
/// the mini: `LoadImageW(module, 1)`), the tray (`tray.rs`), Explorer, the Start menu shortcut,
/// the taskbar and «Aplicaciones» show. The set is built from the user's art by
/// tools/geniconset and committed, so this needs no Inkscape.
fn icon() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let ico = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/brand/icons/bakin.ico");
    let ico = ico.canonicalize().expect("assets/brand/icons/bakin.ico (tools/geniconset)");
    println!("cargo:rerun-if-changed={}", ico.display());
    let path = ico.to_string_lossy().trim_start_matches(r"\\?\").replace('\\', r"\\");
    let rc = Path::new(&std::env::var("OUT_DIR").unwrap()).join("bakin-icon.rc");
    std::fs::write(&rc, format!("1 ICON \"{path}\"\n")).unwrap();
    embed_resource::compile(&rc, embed_resource::NONE).manifest_optional().unwrap();
}
