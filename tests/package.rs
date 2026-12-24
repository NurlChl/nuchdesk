#![cfg(windows)]
use nuchdesk::platform::windows::package::{ALIAS, STARTUP_TASK, alias_in, command_path, is_store, owns};
use std::path::Path;

const OURS: &str = r"C:\Program Files\WindowsApps\NurlChl.Nuchdesk_1.3.0.0_x64__abc";

#[test]
fn only_our_own_package_counts() {
    assert!(owns(Path::new(OURS), Path::new(&format!(r"{OURS}\nuchdesk.exe"))));
    assert!(owns(Path::new(OURS), Path::new(&format!(r"{OURS}\nuchdesk.exe").to_lowercase())));
    // Started by an AI app from the Store: its package, our plain exe.
    assert!(!owns(Path::new(r"C:\Program Files\WindowsApps\Claude_1.0.0.0_x64__xyz"), Path::new(r"D:\Nuchdesk\nuchdesk.exe")));
    // A folder that only starts with the same letters.
    assert!(!owns(Path::new(OURS), Path::new(&format!(r"{OURS}2\nuchdesk.exe"))));
    assert!(!owns(Path::new(""), Path::new(r"D:\Nuchdesk\nuchdesk.exe")));
}

#[test]
fn a_plain_exe_is_registered_by_its_own_path() {
    assert!(!is_store());
    assert_eq!(command_path().unwrap(), std::env::current_exe().unwrap());
}

#[test]
fn the_manifest_uses_the_same_names() {
    let m = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/packaging/AppxManifest.xml")).unwrap();
    assert!(m.contains(&format!("TaskId=\"{STARTUP_TASK}\"")));
    assert!(m.contains(&format!("Alias=\"{ALIAS}\"")));
    assert_eq!(alias_in(Path::new(r"C:\L")), Path::new(r"C:\L\Microsoft\WindowsApps\nuchdesk.exe"));
}
