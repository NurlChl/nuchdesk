use nuchdesk::config::{Config, load, save};
use nuchdesk::core::log::recent;
use nuchdesk::platform::windows::autostart::{enabled_at, set_at};
use std::path::Path;

#[test]
fn save_keeps_comments() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("config.toml");
    std::fs::write(&p, "# mine\nenable_system = false # careful\nextra = 1\n").unwrap();
    let cfg = Config { enable_system: true, deny_apps: vec!["KeePass.exe".into()], allow_apps: vec![], log: false, popup: false, ..Config::default() };
    save(&p, &cfg).unwrap();
    let text = std::fs::read_to_string(&p).unwrap();
    assert!(text.contains("# mine") && text.contains("extra = 1"), "{text}");
    let back = load(Some(&p)).unwrap();
    assert!(back.enable_system && !back.log && !back.popup);
    assert_eq!(back.deny_apps, vec!["KeePass.exe".to_string()]);
}

#[test]
fn save_creates_file() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("Nuchdesk").join("config.toml");
    save(&p, &Config::default()).unwrap();
    let made = load(Some(&p)).unwrap();
    assert!(made.log && made.popup);
}

fn line(ts: &str, tool: &str, step: &str) -> String {
    format!("{{\"ts\":\"{ts}\",\"tool\":\"{tool}\",\"step\":\"{step}\",\"target\":\"x.exe\",\"result\":\"ok\"}}\n")
}

#[test]
fn recent_newest_first_skips_garbage() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("actions.jsonl");
    let mut s = String::new();
    s += &line("2026-12-21T16:44:00.000+07:00", "look", "look");
    s += "garbage\n";
    s += &line("2026-12-21T16:46:05.000+07:00", "act", "click e3");
    std::fs::write(&p, s).unwrap();
    let r = recent(&p, 6);
    assert_eq!(r.len(), 2);
    assert_eq!((r[0].time.as_str(), r[0].text.as_str()), ("16:46", "act click e3"));
    assert_eq!((r[1].time.as_str(), r[1].text.as_str()), ("16:44", "look"));
}

#[test]
fn recent_reads_rotated_file() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("actions.jsonl");
    std::fs::write(d.path().join("actions.1.jsonl"), line("2026-12-21T10:00:00.000+07:00", "app", "launch")).unwrap();
    std::fs::write(&p, line("2026-12-21T11:00:00.000+07:00", "act", "type")).unwrap();
    let r = recent(&p, 6);
    assert_eq!(r.iter().map(|x| x.time.as_str()).collect::<Vec<_>>(), ["11:00", "10:00"]);
    assert!(recent(Path::new("Z:/nope/actions.jsonl"), 6).is_empty());
}

#[test]
fn autostart_roundtrip() {
    let key = format!(r"Software\NuchdeskTest{}", std::process::id());
    let exe = Path::new(r"C:\Program Files\Nuchdesk\nuchdesk.exe");
    assert!(!enabled_at(&key, "Nuchdesk"));
    set_at(&key, "Nuchdesk", Some(exe)).unwrap();
    assert!(enabled_at(&key, "Nuchdesk"));
    set_at(&key, "Nuchdesk", None).unwrap();
    assert!(!enabled_at(&key, "Nuchdesk"));
    nuchdesk::platform::windows::autostart::delete_key(&key);
}

#[test]
fn autostart_starts_in_tray() {
    let key = format!(r"Software\NuchdeskTest{}b", std::process::id());
    set_at(&key, "Nuchdesk", Some(Path::new(r"C:\x\nuchdesk.exe"))).unwrap();
    let out = std::process::Command::new("reg").args(["query", &format!(r"HKCU\{key}"), "/v", "Nuchdesk"]).output().unwrap();
    nuchdesk::platform::windows::autostart::delete_key(&key);
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(text.contains(r#""C:\x\nuchdesk.exe" --app --tray"#), "{text}");
}

/// An AI app that starts us without APPDATA must not switch the blocked apps off.
#[test]
fn settings_are_found_without_environment_variables() {
    for var in ["APPDATA", "LOCALAPPDATA", "ProgramData"] {
        let known = nuchdesk::config::known_dir(var).expect(var);
        assert_eq!(known, std::path::PathBuf::from(std::env::var_os(var).unwrap()));
    }
}
