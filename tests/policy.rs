use nuchdesk::config::Config;
use nuchdesk::core::model::{Rect, WinInfo};
use nuchdesk::core::policy::Policy;

fn win(exe: &str, elevated: bool) -> WinInfo {
    WinInfo {
        handle: 1,
        title: "t".into(),
        exe: exe.into(),
        pid: 1,
        rect: Rect::default(),
        screen: 1,
        minimized: false,
        focused: false,
        elevated,
    }
}

fn policy(deny: &[&str], allow: &[&str]) -> Policy {
    Policy::from_config(&Config {
        deny_apps: deny.iter().map(|s| s.to_string()).collect(),
        allow_apps: allow.iter().map(|s| s.to_string()).collect(),
        ..Config::default()
    })
}

#[test]
fn deny_wins_over_allow() {
    let p = policy(&["KeePass.exe"], &["keepass.exe"]);
    let e = p.check(&win("KeePass.exe", false)).unwrap_err();
    assert!(e.contains("deny_apps"), "{e}");
}

#[test]
fn allow_list_limits() {
    let p = policy(&[], &["notepad.exe"]);
    assert!(p.check(&win("Notepad.exe", false)).is_ok());
    let e = p.check(&win("chrome.exe", false)).unwrap_err();
    assert!(e.contains("allow_apps"), "{e}");
}

#[test]
fn empty_lists_allow_everything() {
    assert!(policy(&[], &[]).check(&win("anything.exe", false)).is_ok());
}

#[test]
fn elevated_always_refused() {
    let e = policy(&[], &[]).check(&win("cmd.exe", true)).unwrap_err();
    assert!(e.contains("administrator"), "{e}");
}

#[test]
fn case_insensitive_exe() {
    assert!(policy(&["EXCEL.EXE"], &[]).check(&win("excel.exe", false)).is_err());
}
