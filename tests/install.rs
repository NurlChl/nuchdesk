#![cfg(windows)]
use nuchdesk::platform::windows::install::{is_installed_copy, place, target_in};
use std::path::Path;

#[test]
fn a_chosen_folder_gets_its_own_nuchdesk_folder() {
    assert_eq!(target_in(Path::new(r"D:\Apps")), Path::new(r"D:\Apps\Nuchdesk"));
    assert_eq!(target_in(Path::new(r"D:\Nuchdesk")), Path::new(r"D:\Nuchdesk"));
}

#[test]
fn the_program_and_skills_are_copied_without_overwriting() {
    let root = std::env::temp_dir().join(format!("nuchdesk-install-{}", std::process::id()));
    let (from, to) = (root.join("from"), root.join("to"));
    std::fs::create_dir_all(from.join("skills")).unwrap();
    std::fs::create_dir_all(to.join("skills")).unwrap();
    std::fs::write(from.join("nuchdesk.exe"), "new").unwrap();
    std::fs::write(from.join("skills").join("a.json"), "old a").unwrap();
    std::fs::write(from.join("skills").join("b.json"), "b").unwrap();
    std::fs::write(to.join("skills").join("a.json"), "kept").unwrap();
    let exe = place(&from.join("nuchdesk.exe"), &to).unwrap();
    assert_eq!(std::fs::read_to_string(exe).unwrap(), "new");
    assert_eq!(std::fs::read_to_string(to.join("skills").join("a.json")).unwrap(), "kept");
    assert_eq!(std::fs::read_to_string(to.join("skills").join("b.json")).unwrap(), "b");
    assert!(from.join("skills").join("b.json").is_file());
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn only_the_installed_copy_may_change_the_noted_version() {
    let installed = Path::new(r"D:\Nuchdesk\nuchdesk.exe");
    assert!(is_installed_copy(Path::new(r"d:\nuchdesk\Nuchdesk.exe"), Some(installed)));
    assert!(!is_installed_copy(Path::new(r"D:\src\target\release\nuchdesk.exe"), Some(installed)));
    assert!(!is_installed_copy(installed, None));
}
