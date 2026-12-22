use nuchdesk::hub::board::{client_label, Board};
use nuchdesk::hub::proto::{decode, encode, ToApp, ToServer};

fn state(mode: &str, step: &str) -> ToApp {
    ToApp::State { mode: mode.into(), step: step.into(), i: 1, n: 2 }
}

#[test]
fn roundtrip_every_message() {
    let apps = vec![
        ToApp::Hello { pid: 7, client: "claude-code".into(), version: "0.1.0".into() },
        state("working", "click Save"),
        ToApp::Action { ts: "2026-12-21T16:46:00.000+07:00".into(), tool: "act".into(), summary: "click Save".into() },
        ToApp::Ping,
        ToApp::Bye,
    ];
    for m in apps {
        let line = encode(&m);
        assert!(line.ends_with('\n') && !line[..line.len() - 1].contains('\n'), "{line}");
        assert_eq!(decode::<ToApp>(&line), Some(m));
    }
    let servers = vec![
        ToServer::Pong,
        ToServer::Pause,
        ToServer::Resume,
        ToServer::Stop,
        ToServer::Popup { visible: true, x: -10, y: 20, w: 330, h: 90 },
    ];
    for m in servers {
        assert_eq!(decode::<ToServer>(&encode(&m)), Some(m));
    }
    assert_eq!(encode(&ToServer::Stop), "{\"t\":\"stop\"}\n");
}

#[test]
fn garbage_decodes_to_none() {
    for g in ["{", "", "{\"t\":\"nope\"}", "null", "\u{0}"] {
        assert_eq!(decode::<ToApp>(g), None, "{g:?}");
    }
}

#[test]
fn working_caps_at_three() {
    let mut b = Board::new();
    for pid in 1..=5 {
        b.apply(pid, ToApp::Hello { pid, client: "claude-code".into(), version: "x".into() });
        b.apply(pid, state("working", &format!("step {pid}")));
    }
    let (rows, more) = b.working();
    assert_eq!(rows.len(), 3);
    assert_eq!(more, 2);
    assert_eq!(rows[0].step, "step 5", "newest change first");
}

#[test]
fn idle_servers_not_listed() {
    let mut b = Board::new();
    b.apply(1, ToApp::Hello { pid: 1, client: "claude-ai".into(), version: "x".into() });
    b.apply(1, state("idle", ""));
    assert!(b.working().0.is_empty());
    assert_eq!(b.clients(), vec!["claude-ai".to_string()]);
}

#[test]
fn bye_removes() {
    let mut b = Board::new();
    b.apply(1, ToApp::Hello { pid: 1, client: "codex".into(), version: "x".into() });
    b.apply(1, state("working", "x"));
    b.apply(1, ToApp::Bye);
    assert!(b.working().0.is_empty());
    assert!(b.clients().is_empty());
    b.apply(2, state("paused", "y"));
    b.remove(2);
    assert!(b.working().0.is_empty());
}

#[test]
fn recent_newest_first() {
    let mut b = Board::new();
    for k in 0..25 {
        b.apply(1, ToApp::Action { ts: format!("t{k}"), tool: "act".into(), summary: format!("s{k}") });
    }
    let r = b.recent();
    assert_eq!(r.len(), 20);
    assert_eq!(r[0], ("t24".to_string(), "act s24".to_string()));
}

#[test]
fn client_labels() {
    assert_eq!(client_label("claude-ai"), "Claude Desktop");
    assert_eq!(client_label("claude-code"), "Claude Code");
    assert_eq!(client_label("codex-mcp-client"), "Codex");
    assert_eq!(client_label("x"), "x");
}

#[test]
fn recent_does_not_repeat_tool() {
    let mut b = Board::new();
    b.apply(1, ToApp::Action { ts: "t".into(), tool: "shot".into(), summary: "shot".into() });
    b.apply(1, ToApp::Action { ts: "t".into(), tool: "web".into(), summary: "web fetch".into() });
    let texts: Vec<String> = b.recent().into_iter().map(|r| r.1).collect();
    assert_eq!(texts, ["web fetch", "shot"]);
}
