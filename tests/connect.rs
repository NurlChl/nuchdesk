//! Registering Nuchdesk in the AI apps' config files. All in temp folders:
//! never the user's real configs.

use nuchdesk::connect::{Env, Status, Target, connect, merge_json, merge_toml, risky_location, status};
use std::path::{Path, PathBuf};

const EXE: &str = r"C:\Users\Some User\Nuchdesk\nuchdesk.exe";

fn env(root: &Path) -> Env {
    Env { appdata: root.join("Roaming"), localappdata: root.join("Local"), home: root.join("home"), ..Env::default() }
}

fn write(p: &Path, s: &str) {
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, s).unwrap();
}

fn json(p: &Path) -> serde_json::Value {
    serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap()
}

#[test]
fn json_with_bom_merges() {
    let out = merge_json("\u{feff}{\"mcpServers\":{}}", Path::new(EXE)).unwrap();
    assert!(!out.starts_with('\u{feff}'));
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["mcpServers"]["nuchdesk"]["command"], EXE);
}

#[test]
fn json_keeps_other_servers() {
    let src = r#"{"mcpServers":{"ArtCraft":{"command":"x.exe","args":["--a"]}},"preferences":{"z":1,"a":[1,2]}}"#;
    let v: serde_json::Value = serde_json::from_str(&merge_json(src, Path::new(EXE)).unwrap()).unwrap();
    assert_eq!(v["mcpServers"]["ArtCraft"], serde_json::json!({"command":"x.exe","args":["--a"]}));
    assert_eq!(v["preferences"], serde_json::json!({"z":1,"a":[1,2]}));
    let keys: Vec<&String> = v.as_object().unwrap().keys().collect();
    assert_eq!(keys, ["mcpServers", "preferences"], "key order kept");
}

#[test]
fn toml_keeps_comments() {
    let src = "# my settings\nmodel = \"o3\" # fast\n\n[mcp_servers.other]\ncommand = 'a.exe'\n";
    let out = merge_toml(src, Path::new(EXE)).unwrap();
    assert!(out.contains("# my settings") && out.contains("# fast") && out.contains("[mcp_servers.other]"), "{out}");
    let v: toml::Table = toml::from_str(&out).unwrap();
    assert_eq!(v["mcp_servers"]["nuchdesk"]["command"].as_str(), Some(EXE));
}

#[test]
fn invalid_json_refused_untouched() {
    let d = tempfile::tempdir().unwrap();
    let e = env(d.path());
    let f = e.appdata.join("Claude").join("claude_desktop_config.json");
    write(&f, "{ not json");
    assert!(connect(Target::ClaudeDesktop, &e, Path::new(EXE)).is_err());
    assert_eq!(std::fs::read_to_string(&f).unwrap(), "{ not json");
}

#[test]
fn path_with_spaces_roundtrips() {
    let j: serde_json::Value = serde_json::from_str(&merge_json("{}", Path::new(EXE)).unwrap()).unwrap();
    assert_eq!(j["mcpServers"]["nuchdesk"]["command"].as_str(), Some(EXE));
    let t: toml::Table = toml::from_str(&merge_toml("", Path::new(EXE)).unwrap()).unwrap();
    assert_eq!(t["mcp_servers"]["nuchdesk"]["command"].as_str(), Some(EXE));
}

#[test]
fn backup_written() {
    let d = tempfile::tempdir().unwrap();
    let e = env(d.path());
    let f = e.appdata.join("Claude").join("claude_desktop_config.json");
    write(&f, "{\"a\":1}");
    connect(Target::ClaudeDesktop, &e, Path::new(EXE)).unwrap();
    let bak = PathBuf::from(format!("{}.bak-nuchdesk", f.display()));
    assert_eq!(std::fs::read_to_string(bak).unwrap(), "{\"a\":1}");
}

#[test]
fn desktop_store_and_classic_both_written() {
    let d = tempfile::tempdir().unwrap();
    let e = env(d.path());
    std::fs::create_dir_all(e.appdata.join("Claude")).unwrap();
    let store = e.localappdata.join("Claude-Data").join("claude_pzs8sxrjxfjjc");
    std::fs::create_dir_all(&store).unwrap();
    let written = connect(Target::ClaudeDesktop, &e, Path::new(EXE)).unwrap();
    assert_eq!(written.len(), 2, "{written:?}");
    for f in [e.appdata.join("Claude").join("claude_desktop_config.json"), store.join("claude_desktop_config.json")] {
        assert_eq!(json(&f)["mcpServers"]["nuchdesk"]["command"], EXE, "{}", f.display());
    }
    assert_eq!(status(Target::ClaudeDesktop, &e, Path::new(EXE)), Status::Registered);
}

#[test]
fn not_installed_when_no_folders() {
    let d = tempfile::tempdir().unwrap();
    let e = env(d.path());
    for t in [Target::ClaudeDesktop, Target::Codex] {
        assert_eq!(status(t, &e, Path::new(EXE)), Status::NotInstalled);
        assert!(connect(t, &e, Path::new(EXE)).is_err());
    }
}

#[test]
fn registered_other_detected() {
    let d = tempfile::tempdir().unwrap();
    let e = env(d.path());
    write(&e.home.join(".codex").join("config.toml"), "[mcp_servers.nuchdesk]\ncommand = 'D:\\old\\nuchdesk.exe'\n");
    assert_eq!(status(Target::Codex, &e, Path::new(EXE)), Status::RegisteredOther(r"D:\old\nuchdesk.exe".into()));
    write(&e.appdata.join("Claude").join("claude_desktop_config.json"), "{}");
    assert_eq!(status(Target::ClaudeDesktop, &e, Path::new(EXE)), Status::NotRegistered);
}

#[test]
fn code_without_cli_edits_file() {
    let d = tempfile::tempdir().unwrap();
    let e = env(d.path());
    let f = e.home.join(".claude.json");
    write(&f, r#"{"numStartups":3,"projects":{}}"#);
    connect(Target::ClaudeCode, &e, Path::new(EXE)).unwrap();
    let v = json(&f);
    assert_eq!(v["mcpServers"]["nuchdesk"]["command"], EXE);
    assert_eq!(v["numStartups"], 3);
}

#[test]
fn risky_downloads_flagged() {
    let d = tempfile::tempdir().unwrap();
    let e = env(d.path());
    assert!(risky_location(&e.home.join("Downloads").join("nuchdesk.exe"), &e));
    assert!(risky_location(Path::new(r"C:\Users\x\AppData\Local\Temp\nuchdesk.exe"), &e));
    assert!(!risky_location(Path::new(r"D:\Nuchdesk\nuchdesk.exe"), &e));
}

#[test]
fn non_utf8_refused_untouched() {
    let d = tempfile::tempdir().unwrap();
    let e = env(d.path());
    let f = e.appdata.join("Claude").join("claude_desktop_config.json");
    write(&f, "");
    let bytes = b"{\"mcpServers\":{\"x\":{\"command\":\"C:\\\\Jos\xe9\\\\x.exe\"}}}".to_vec();
    std::fs::write(&f, &bytes).unwrap();
    assert!(connect(Target::ClaudeDesktop, &e, Path::new(EXE)).is_err());
    assert_eq!(std::fs::read(&f).unwrap(), bytes);
}

#[test]
fn invalid_toml_refused_untouched() {
    let d = tempfile::tempdir().unwrap();
    let e = env(d.path());
    let f = e.home.join(".codex").join("config.toml");
    write(&f, "[mcp_servers\nbroken =");
    assert!(connect(Target::Codex, &e, Path::new(EXE)).is_err());
    assert_eq!(std::fs::read_to_string(&f).unwrap(), "[mcp_servers\nbroken =");
}

#[test]
fn close_claude_code_first_when_file_edited() {
    use nuchdesk::connect::close_app_first;
    let d = tempfile::tempdir().unwrap();
    let e = env(d.path());
    write(&e.home.join(".claude.json"), "{}");
    let files = connect(Target::ClaudeCode, &e, Path::new(EXE)).unwrap();
    assert!(close_app_first(Target::ClaudeCode, &files));
    assert!(!close_app_first(Target::ClaudeCode, &[]), "the claude command did it");
    assert!(!close_app_first(Target::ClaudeDesktop, &files));
}

#[test]
fn every_app_found_on_the_pc_gets_its_own_file_and_shape() {
    let d = tempfile::tempdir().unwrap();
    let e = env(d.path());
    let gemini = e.home.join(".gemini").join("settings.json");
    write(&gemini, r#"{"theme":"dark"}"#);
    std::fs::create_dir_all(e.home.join(".cursor")).unwrap();
    std::fs::create_dir_all(e.home.join(".codeium").join("windsurf")).unwrap();
    std::fs::create_dir_all(e.home.join(".gemini").join("config")).unwrap();
    std::fs::create_dir_all(e.appdata.join("Code").join("User")).unwrap();
    for t in [Target::Cursor, Target::VsCode, Target::Gemini, Target::Antigravity, Target::Windsurf] {
        assert_eq!(status(t, &e, Path::new(EXE)), Status::NotRegistered, "{t:?}");
        connect(t, &e, Path::new(EXE)).unwrap();
        assert_eq!(status(t, &e, Path::new(EXE)), Status::Registered, "{t:?}");
    }
    assert_eq!(json(&gemini)["theme"], "dark");
    let code = json(&e.appdata.join("Code").join("User").join("mcp.json"));
    assert_eq!(code["servers"]["nuchdesk"]["type"], "stdio");
    assert_eq!(json(&e.home.join(".cursor").join("mcp.json"))["mcpServers"]["nuchdesk"]["command"], EXE);
}

#[test]
fn apps_that_are_not_there_are_not_offered() {
    let d = tempfile::tempdir().unwrap();
    let e = env(d.path());
    for t in Target::ALL {
        assert_eq!(status(t, &e, Path::new(EXE)), Status::NotInstalled, "{t:?}");
    }
}

#[test]
fn hermes_yaml_is_read() {
    let d = tempfile::tempdir().unwrap();
    let e = Env { hermes_cmd: Some("hermes.exe".into()), ..env(d.path()) };
    let f = e.localappdata.join("hermes").join("config.yaml");
    write(&f, "model: x\nmcp_servers:\n  other:\n    command: a.exe\n");
    assert_eq!(status(Target::Hermes, &e, Path::new(EXE)), Status::NotRegistered);
    write(&f, &format!("mcp_servers:\n  nuchdesk:\n    command: {EXE}\n    enabled: true\nmodel: x\n"));
    assert_eq!(status(Target::Hermes, &e, Path::new(EXE)), Status::Registered);
}
