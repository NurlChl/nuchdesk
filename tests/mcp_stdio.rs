//! Talks to the real `nuchdesk` binary over stdio, the way Claude or Codex would.

mod support;
use serde_json::json;
use support::Client;

#[test]
fn stdio_look_overview() {
    let mut c = Client::start(&[]);
    assert!(c.tool_names().contains(&"look".to_string()));
    let text = c.call_text("look", json!({}));
    assert!(text.contains("screen 1"), "got: {text}");
}

#[test]
fn status_reports_mode() {
    let mut c = Client::start(&[]);
    let text = c.call_text("status", json!({}));
    assert!(text.contains("mode: idle"), "got: {text}");
    assert!(text.contains("system tool: off"), "got: {text}");
    assert!(text.contains("actions.jsonl") || text.contains("log: off"), "got: {text}");
}

/// Overwrites the clipboard for a moment; puts the user's text back afterwards.
#[test]
#[ignore]
fn util_clipboard_roundtrip() {
    let saved = arboard::Clipboard::new().unwrap().get_text().ok();
    let mut c = Client::start(&[]);
    let text = "Halo 😀 dunia — 中文";
    let set = c.call_text("util", json!({"op": "setclip", "text": text}));
    let got = c.call_text("util", json!({"op": "getclip"}));
    if let Some(s) = saved {
        c.call_text("util", json!({"op": "setclip", "text": s}));
    }
    assert!(set.starts_with("ok"), "{set}");
    assert_eq!(got, text);
}

#[test]
fn system_hidden_by_default() {
    let mut c = Client::start(&[]);
    assert!(!c.tool_names().contains(&"system".to_string()));
}

#[test]
fn system_listed_when_enabled() {
    let cfg = std::env::temp_dir().join(format!("nuchdesk-cfg-{}.toml", std::process::id()));
    std::fs::write(&cfg, "enable_system = true\n").unwrap();
    let mut c = Client::start(&["--config", cfg.to_str().unwrap()]);
    let names = c.tool_names();
    std::fs::remove_file(&cfg).unwrap();
    assert!(names.contains(&"system".to_string()), "{names:?}");
    let status = c.call_text("status", json!({}));
    assert!(status.contains("system tool: on"), "{status}");
}

#[test]
fn tools_list_is_small() {
    let cfg = std::env::temp_dir().join(format!("nuchdesk-cfg-size-{}.toml", std::process::id()));
    std::fs::write(&cfg, "enable_system = true\n").unwrap();
    let mut c = Client::start(&["--config", cfg.to_str().unwrap()]);
    let r = c.request("tools/list", json!({}));
    std::fs::remove_file(&cfg).unwrap();
    let tools = &r["result"]["tools"];
    let n = tools.as_array().unwrap().len();
    let size = serde_json::to_string(tools).unwrap().len();
    eprintln!("tools/list: {n} tools, {size} chars");
    assert_eq!(n, 9);
    assert!(size < 10_000, "{size} chars");
}

#[test]
fn help_prints_usage() {
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_nuchdesk")).arg("--help").output().unwrap();
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success(), "{out:?}");
    assert!(text.contains("--print-config") && text.contains("--config"), "{text}");
}

/// Pause (from the app or any popup) holds every acting tool, not only act:
/// an `app` call made while paused waits until Resume.
#[test]
fn pause_holds_app_tool() {
    use windows::Win32::System::Threading::{CreateEventW, ResetEvent, SetEvent};
    let inst = format!("pausehold-{}", std::process::id());
    let mut c = Client::start_in(&inst, &[]);
    let name = windows::core::HSTRING::from(format!(r"Local\Nuchdesk.Pause.{inst}"));
    let ev = unsafe { CreateEventW(None, true, false, &name).unwrap() };
    unsafe { SetEvent(ev).unwrap() };
    std::thread::sleep(std::time::Duration::from_millis(400)); // the guard picks it up
    let (tx, rx) = std::sync::mpsc::channel();
    let t = std::thread::spawn(move || {
        let out = c.call_text("app", json!({"op": "focus", "win": "w999"}));
        tx.send(()).unwrap();
        out
    });
    let waited = rx.recv_timeout(std::time::Duration::from_millis(1200)).is_err();
    unsafe { ResetEvent(ev).unwrap() };
    let out = t.join().unwrap();
    assert!(waited, "app ran while paused: {out}");
}

#[test]
fn skills_are_kept_between_sessions_and_announced() {
    let mut c = Client::start(&[]);
    let steps = json!([{"wait": {"ms": 1}}, {"type": {"text": "Halo {{nama}}"}}]);
    let out = c.call_text("skill", json!({"op": "save", "name": "Sapa Orang", "note": "menyapa", "steps": steps}));
    assert!(out.starts_with("saved 2 steps, asks for nama"), "{out}");
    let mut d = Client::start(&[]);
    assert_eq!(d.call_text("skill", json!({"op": "list"})), "sapa orang(nama): menyapa");
    let out = d.call_text("skill", json!({"op": "run", "name": "sapa orang"}));
    assert!(out.contains("nama"), "{out}");
    assert_eq!(d.call_text("skill", json!({"op": "delete", "name": "sapa orang"})), "deleted");
    assert_eq!(d.call_text("skill", json!({"op": "list"})), "no skills yet");
}

#[test]
fn a_skill_runs_from_the_command_line() {
    let dir = support::skills_dir().join("cli");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("tunggu.json"), r#"{"steps":[{"wait":{"ms":5}}]}"#).unwrap();
    std::fs::write(dir.join("gagal.json"), r#"{"steps":[{"use":{"win":"tidak-ada-aplikasi-ini.exe"}}]}"#).unwrap();
    let run = |name: &str| {
        let mut out = None;
        // Whoever uses this computer meanwhile stops a run, as it should.
        for _ in 0..20 {
            let o = std::process::Command::new(env!("CARGO_BIN_EXE_nuchdesk"))
                .args(["--run", name])
                .env("NUCHDESK_SKILLS", &dir)
                .env("NUCHDESK_LOGS", support::skills_dir())
                .env("NUCHDESK_INSTANCE", format!("clirun-{}", std::process::id()))
                .stdin(std::process::Stdio::null())
                .output()
                .unwrap();
            let again = String::from_utf8_lossy(&o.stderr).contains("you used the mouse");
            out = Some(o);
            if !again {
                break;
            }
        }
        out.unwrap()
    };
    std::thread::scope(|s| {
        let (ok, bad, none) = (s.spawn(|| run("tunggu")), s.spawn(|| run("gagal")), s.spawn(|| run("entah")));
        let ok = ok.join().unwrap();
        assert!(ok.status.success(), "{ok:?}");
        let bad = bad.join().unwrap();
        assert!(!bad.status.success() && String::from_utf8_lossy(&bad.stderr).contains("no window matches"), "{bad:?}");
        let none = none.join().unwrap();
        assert!(!none.status.success() && String::from_utf8_lossy(&none.stderr).contains("there is no skill"), "{none:?}");
    });
}
