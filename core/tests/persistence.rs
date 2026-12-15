#![cfg(target_os = "macos")]
use oreokey_core::{config, ffi::*};
use std::{
    ffi::{CStr, CString},
    fs,
    os::unix::fs::PermissionsExt,
    sync::atomic::{AtomicUsize, Ordering},
};
static FAILURES: AtomicUsize = AtomicUsize::new(0);
extern "C" fn fail() {
    FAILURES.fetch_add(1, Ordering::Relaxed);
}

#[test]
fn ffi_writes_are_ordered_and_failures_preserve_live_settings() {
    // Dedicated test process, no access to a real profile or global tap.
    let dir = std::env::temp_dir().join(format!("oreokey-writer-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    std::env::set_var("HOME", &dir);
    std::env::set_var("OREOKEY_DEBUG", "0");
    oreokey_core::platform::dlog("should not exist");
    assert!(!config::config_dir().join("debug.log").exists());
    ok_set_save_error_callback(Some(fail));
    ok_set_suspended(true);
    assert!(!ok_take_latin_request());
    ok_set_enabled(true);
    assert!(ok_take_latin_request());
    assert!(!ok_take_latin_request());
    let s = CString::new(r#"{"method":"vni","macros":[{"from":"vn","to":"Việt Nam"}]}"#).unwrap();
    std::thread::scope(|scope| {
        scope.spawn(|| {
            for i in 0..500 {
                ok_set_enabled(i % 2 == 0);
            }
        });
        for _ in 0..12 {
            assert!(unsafe { ok_settings_json_set(s.as_ptr()) });
        }
    });
    let options = CString::new(r#"{"method":"vni","modern_tone":true}"#).unwrap();
    assert!(unsafe { ok_options_json_set(options.as_ptr()) });
    ok_set_enabled(false);
    ok_stop();
    let settings = config::load();
    assert!(!settings.enabled);
    assert!(settings.modern_tone);
    assert_eq!(settings.method, "vni");
    assert_eq!(settings.macros[0].to, "Việt Nam");
    let menu = ok_menu_json_get();
    let summary = unsafe { CStr::from_ptr(menu) }.to_str().unwrap();
    assert!(summary.contains("vni") && !summary.contains("macros"));
    unsafe {
        ok_str_free(menu);
    }
    assert_eq!(FAILURES.load(Ordering::Relaxed), 0);
    let file = config::config_dir().join("settings.json");
    assert_eq!(
        fs::metadata(&file).unwrap().permissions().mode() & 0o777,
        0o600
    );
    let preserved = dir.join("preserved");
    fs::rename(&file, &preserved).unwrap();
    fs::create_dir(&file).unwrap();
    let invalid = CString::new("{}").unwrap();
    assert!(!unsafe { ok_settings_json_set(invalid.as_ptr()) });
    ok_set_enabled(true);
    ok_stop();
    assert_eq!(FAILURES.load(Ordering::Relaxed), 1);
    assert_eq!(
        oreokey_core::platform::with_runtime(|rt| rt.settings.macros.len()),
        1
    );
    fs::remove_dir(file.clone()).unwrap();
    fs::rename(preserved, file).unwrap();
    assert_eq!(config::load(), settings);
    fs::remove_dir_all(dir).unwrap();
}
