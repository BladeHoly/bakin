//! Compiles the glass layer's HLSL with fxc at build time (OPT B6: shaders precompiled, never
//! compiled while the app runs). Looks for fxc in GPUI_FXC_PATH, then in the newest Windows Kit.

use std::{env, fs, path::PathBuf, process::Command};

fn find_fxc() -> PathBuf {
    if let Ok(p) = env::var("GPUI_FXC_PATH") {
        return PathBuf::from(p);
    }
    let kits = PathBuf::from(r"C:\Program Files (x86)\Windows Kits\10\bin");
    let mut versions: Vec<PathBuf> = fs::read_dir(&kits)
        .expect("Windows Kits not found; set GPUI_FXC_PATH")
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.join("x64").join("fxc.exe").exists())
        .collect();
    versions.sort();
    versions.pop().expect("fxc.exe not found; set GPUI_FXC_PATH").join("x64").join("fxc.exe")
}

fn main() {
    let src = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap()).join("src/blur.hlsl");
    println!("cargo:rerun-if-changed={}", src.display());
    println!("cargo:rerun-if-env-changed=GPUI_FXC_PATH");
    let out = PathBuf::from(env::var("OUT_DIR").unwrap());
    let fxc = find_fxc();
    for (entry, profile) in [("vs_main", "vs_4_0"), ("ps_down", "ps_4_0"), ("ps_up", "ps_4_0"), ("ps_comp", "ps_4_0")] {
        let dst = out.join(format!("{entry}.cso"));
        let status = Command::new(&fxc)
            .args(["/nologo", "/O3", "/T", profile, "/E", entry, "/Fo"])
            .arg(&dst)
            .arg(&src)
            .status()
            .expect("failed to run fxc");
        assert!(status.success(), "fxc failed for {entry}");
    }
}
