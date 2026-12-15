#![cfg(target_os = "macos")]
use oreokey_core::config;
use std::fs;
#[test]
fn no_backup_means_no_overwrite() {
    let home = std::env::temp_dir().join(format!("oreokey-blocked-{}", std::process::id()));
    fs::create_dir(&home).unwrap();
    std::env::set_var("HOME", &home);
    let dir = config::config_dir();
    fs::create_dir_all(&dir).unwrap();
    let file = dir.join("settings.json");
    fs::write(&file, "damaged").unwrap();
    // Deterministic even if a test runner can write to read-only directories.
    fs::write(dir.join("settings.json.bad"), "saved").unwrap();
    for n in 1..1000 {
        fs::hard_link(
            dir.join("settings.json.bad"),
            dir.join(format!("settings.json.bad-{n}")),
        )
        .unwrap();
    }
    let settings = config::load();
    assert!(config::save_blocked());
    assert!(config::save(&settings).is_err());
    assert_eq!(fs::read_to_string(file).unwrap(), "damaged");
    assert_eq!(
        fs::read_to_string(dir.join("settings.json.bad")).unwrap(),
        "saved"
    );
    fs::remove_dir_all(home).unwrap();
}
