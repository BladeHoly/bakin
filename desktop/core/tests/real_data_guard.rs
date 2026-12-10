//! QA C910: test binaries (cargo puts them in `target\…\deps`) never resolve the user's real
//! `%LOCALAPPDATA%\BakinData`: core::paths panics instead (2026-12-07 a test wrote into it).

use bakin_core::paths;

#[test]
fn a_test_binary_knows_it_is_one() {
    assert!(paths::in_test_build());
}

#[cfg(windows)]
#[test]
fn resolving_the_real_data_folder_panics_in_a_test_binary() {
    let env = paths::Env { local_app_data: std::env::var_os("LOCALAPPDATA"), ..paths::Env::default() };
    let hit = std::panic::catch_unwind(|| paths::data_dir_in(&env, paths::Platform::Windows));
    let msg = hit.expect_err("the real folder must not resolve in a test");
    let msg = msg.downcast_ref::<String>().cloned().unwrap_or_default();
    assert!(msg.contains("real data folder"), "{msg}");
    // a temp LOCALAPPDATA is fine
    let t = tempfile::tempdir().unwrap();
    let env = paths::Env { local_app_data: Some(t.path().into()), ..paths::Env::default() };
    assert_eq!(paths::data_dir_in(&env, paths::Platform::Windows), t.path().join("BakinData"));
}
