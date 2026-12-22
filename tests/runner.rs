#[path = "support/fake.rs"]
mod fake;

use fake::{FakeDesktop, node, rect, win};
use nuchdesk::config::Config;
use nuchdesk::core::control::Control;
use nuchdesk::core::format::{TreeOpts, prune, tree_text};
use nuchdesk::core::log::ActionLog;
use nuchdesk::core::policy::Policy;
use nuchdesk::core::runner::run;
use nuchdesk::core::session::Session;
use nuchdesk::core::steps::ActArgs;
use serde_json::json;
use std::sync::{Arc, Mutex};
use std::time::Duration;

struct World {
    desk: Arc<FakeDesktop>,
    sess: Mutex<Session>,
    ctl: Arc<Control>,
    policy: Policy,
    log: ActionLog,
    log_path: std::path::PathBuf,
}

/// Two windows: an editor (handle 10, focused) with a Save button (key 2) and
/// a Name field (key 3), and a password manager (handle 20) on the deny list.
fn world() -> World {
    let desk = FakeDesktop { set_value_supported: false, ..Default::default() };
    let mut editor = win(10, "editor.exe", rect(0, 0, 800, 600));
    editor.focused = true;
    let vault = win(20, "KeePass.exe", rect(900, 0, 400, 400));
    desk.wins.lock().unwrap().extend([editor.clone(), vault.clone()]);
    desk.trees.lock().unwrap().insert(
        10,
        node(1, "window", "Editor", rect(0, 0, 800, 600), vec![
            node(2, "button", "Save", rect(10, 10, 40, 20), vec![]),
            node(3, "edit", "Name", rect(10, 50, 200, 20), vec![]),
        ]),
    );
    desk.trees.lock().unwrap().insert(20, node(9, "window", "Vault", rect(900, 0, 400, 400), vec![]));

    // The AI has looked at the editor once, so e1..e3 exist.
    let mut sess = Session::default();
    let tree = desk.tree(10).unwrap();
    let (lines, hidden) = prune(&tree, &TreeOpts::default());
    tree_text(&editor, &lines, hidden, &mut sess.ids);
    sess.last.insert(10, lines);

    let dir = std::env::temp_dir().join(format!("nuchdesk-test-{}-{}", std::process::id(), rand_suffix()));
    std::fs::create_dir_all(&dir).unwrap();
    let log_path = dir.join("actions.jsonl");
    World {
        desk: Arc::new(desk),
        sess: Mutex::new(sess),
        ctl: Control::new(),
        policy: Policy::from_config(&Config { deny_apps: vec!["keepass.exe".into()], ..Config::default() }),
        log: ActionLog::at(log_path.clone()),
        log_path,
    }
}

fn rand_suffix() -> u128 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
}

use nuchdesk::platform::Desktop;

fn act(w: &World, v: serde_json::Value) -> String {
    let args: ActArgs = serde_json::from_value(v).unwrap();
    run(w.desk.as_ref(), &w.sess, &w.ctl, &w.policy, &w.log, args)
}

#[test]
fn runs_steps_in_order_and_reports_diff() {
    let w = world();
    let out = act(&w, json!({"steps": [
        {"click": {"target": "e2"}},
        {"type": {"text": "hello", "into": "e3"}},
        {"key": {"keys": "ctrl+s"}}
    ], "settle_ms": 0}));
    assert_eq!(w.desk.calls(), vec![
        "click 30,20 Left x1",
        "focus [3]",
        "type hello",
        "key Char('s') ctrl=true x1",
    ]);
    assert_eq!(out, "ok 3/3\nno changes", "{out}");
}

#[test]
fn stale_id_refused() {
    let w = world();
    w.desk.gone.lock().unwrap().insert(vec![2]);
    let out = act(&w, json!({"steps": [{"click": {"target": "e2"}}], "settle_ms": 0}));
    assert!(out.starts_with("stopped at 1/1: e2 no longer exists; call look again"), "{out}");
    assert!(w.desk.calls().iter().all(|c| !c.starts_with("click")));
}

#[test]
fn unknown_id_refused() {
    let w = world();
    let out = act(&w, json!({"steps": [{"click": {"target": "e99"}}], "settle_ms": 0}));
    assert!(out.contains("e99") && out.contains("call look"), "{out}");
}

#[test]
fn refuses_denied_and_elevated() {
    let w = world();
    let out = act(&w, json!({"steps": [{"click": {"target": {"x": 1000, "y": 100}}}], "settle_ms": 0}));
    assert!(out.contains("KeePass.exe") && out.contains("deny_apps"), "{out}");
    assert!(w.desk.calls().is_empty(), "{:?}", w.desk.calls());

    w.desk.wins.lock().unwrap()[0].elevated = true;
    let out = act(&w, json!({"steps": [{"click": {"target": "e2"}}], "settle_ms": 0}));
    assert!(out.contains("administrator"), "{out}");
    assert!(w.desk.calls().is_empty());
}

#[test]
fn user_input_aborts() {
    let w = world();
    let ctl = w.ctl.clone();
    *w.desk.hook.lock().unwrap() = Some(Box::new(move |call| {
        if call.starts_with("click") {
            ctl.note_user_input();
        }
    }));
    let out = act(&w, json!({"steps": [
        {"click": {"target": "e2"}},
        {"type": {"text": "x"}},
        {"key": {"keys": "enter"}}
    ], "settle_ms": 0}));
    assert!(out.starts_with("stopped at 2/3: you used the mouse or keyboard"), "{out}");
    assert!(!w.desk.calls().iter().any(|c| c.starts_with("type")));
}

#[test]
fn stopped_refuses_until_resume() {
    let w = world();
    w.ctl.stop();
    let out = act(&w, json!({"steps": [{"key": {"keys": "enter"}}], "settle_ms": 0}));
    assert!(out.contains("stopped by user") && out.contains("Resume"), "{out}");
    assert!(w.desk.calls().is_empty());
    w.ctl.resume();
    let out = act(&w, json!({"steps": [{"key": {"keys": "enter"}}], "settle_ms": 0}));
    assert!(out.starts_with("ok 1/1"), "{out}");
}

#[test]
fn paused_waits_then_continues() {
    let w = world();
    let ctl = w.ctl.clone();
    *w.desk.hook.lock().unwrap() = Some(Box::new(move |call| {
        if call.starts_with("click") {
            ctl.pause();
            let c2 = ctl.clone();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(200));
                c2.resume();
            });
        }
    }));
    let t = std::time::Instant::now();
    let out = act(&w, json!({"steps": [{"click": {"target": "e2"}}, {"key": {"keys": "enter"}}], "settle_ms": 0}));
    assert!(out.starts_with("ok 2/2"), "{out}");
    assert!(t.elapsed() >= Duration::from_millis(150));
}

#[test]
fn set_falls_back_to_typing() {
    let w = world();
    let out = act(&w, json!({"steps": [{"set": {"values": {"e3": "Budi"}}}], "settle_ms": 0}));
    assert!(out.starts_with("ok 1/1"), "{out}");
    assert_eq!(w.desk.calls(), vec![
        "focus [3]",
        "key Char('a') ctrl=true x1",
        "key Delete ctrl=false x1",
        "type Budi",
    ]);
}

#[test]
fn waitfor_times_out() {
    let w = world();
    let out = act(&w, json!({"win": "w1", "steps": [{"waitfor": {"text": "Saved", "timeout_ms": 300}}], "settle_ms": 0}));
    assert!(out.starts_with("stopped at 1/1: waitfor timed out"), "{out}");
}

#[test]
fn waitfor_finds_text() {
    let w = world();
    let out = act(&w, json!({"win": "w1", "steps": [{"waitfor": {"text": "save", "timeout_ms": 300}}], "settle_ms": 0}));
    assert!(out.starts_with("ok 1/1"), "{out}");
}

#[test]
fn focuses_target_window_first() {
    let w = world();
    w.desk.set_foreground(20);
    act(&w, json!({"steps": [{"click": {"target": "e2"}}], "settle_ms": 0}));
    assert_eq!(w.desk.calls()[0], "focus_window 10");
}

#[test]
fn new_foreground_window_reported_in_full() {
    let w = world();
    let desk = w.desk.clone();
    *w.desk.hook.lock().unwrap() = Some(Box::new(move |call| {
        if call.starts_with("key") {
            let mut d = win(30, "dialog.exe", rect(100, 100, 300, 200));
            d.title = "Save As".into();
            desk.trees.lock().unwrap().insert(30, node(40, "window", "Save As", d.rect, vec![]));
            desk.wins.lock().unwrap().insert(0, d);
            desk.set_foreground(30);
        }
    }));
    let out = act(&w, json!({"steps": [{"key": {"keys": "ctrl+shift+s"}}], "settle_ms": 0}));
    assert!(out.contains("\"Save As\" dialog.exe"), "{out}");
    assert!(out.contains("window \"Save As\""), "{out}");
}

#[test]
fn log_has_text_len_not_text() {
    let w = world();
    act(&w, json!({"steps": [{"type": {"text": "kata sandi rahasia", "into": "e3"}}], "settle_ms": 0}));
    let log = std::fs::read_to_string(&w.log_path).unwrap();
    assert!(log.contains("\"text_len\":18"), "{log}");
    assert!(!log.contains("rahasia"), "{log}");
    assert!(log.contains("editor.exe"), "{log}");
}

#[test]
fn progress_reported() {
    let w = world();
    let ctl = w.ctl.clone();
    let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let s2 = seen.clone();
    *w.desk.hook.lock().unwrap() = Some(Box::new(move |_call| {
        let st = ctl.status();
        s2.lock().unwrap().push((st.i, st.n));
    }));
    let out = act(&w, json!({"steps": [{"click": {"target": "e2"}}, {"key": {"keys": "enter"}}], "settle_ms": 0}));
    assert!(out.starts_with("ok 2/2"), "{out}");
    let seen = seen.lock().unwrap();
    assert_eq!(seen.last(), Some(&(2, 2)), "{seen:?}");
}

/// The editor window filled with one shade.
fn shade(v: u8) -> nuchdesk::core::watch::Frame {
    let r = rect(0, 0, 800, 600);
    nuchdesk::core::watch::Frame::from_bgra(r, &vec![v; (r.w * r.h * 4) as usize])
}

#[test]
fn waits_until_the_screen_is_still() {
    let w = world();
    *w.desk.frames.lock().unwrap() = (0..8).map(shade).collect();
    let t = std::time::Instant::now();
    let out = act(&w, json!({"steps": [{"click": {"target": "e2"}}]}));
    assert!(out.starts_with("ok 1/1"), "{out}");
    assert_eq!(w.desk.frames.lock().unwrap().len(), 1, "reported while the screen still moved");
    assert!(t.elapsed() < Duration::from_millis(1400), "{:?}", t.elapsed());
}

#[test]
fn a_screen_that_never_rests_hits_the_limit() {
    let w = world();
    *w.desk.frames.lock().unwrap() = (0..200).map(shade).collect();
    let t = std::time::Instant::now();
    act(&w, json!({"steps": [{"click": {"target": "e2"}}], "settle_ms": 400}));
    assert!((400..900).contains(&(t.elapsed().as_millis() as u64)), "{:?}", t.elapsed());
}

#[test]
fn says_where_pixels_changed_when_text_did_not() {
    let w = world();
    *w.desk.frames.lock().unwrap() = vec![shade(0), shade(9)];
    let out = act(&w, json!({"steps": [{"click": {"target": "e2"}}], "settle_ms": 0}));
    assert!(out.contains("no text changes") && out.contains("0,0 800x600") && out.contains("changed=true"), "{out}");
    assert_eq!(w.sess.lock().unwrap().changed, Some(rect(0, 0, 800, 600)));
}

#[test]
fn text_drawn_as_pixels_is_reported_as_changes() {
    use nuchdesk::core::pixels::Line;
    let w = world();
    let l = |t: &str| Line { text: t.into(), rect: rect(300, 300, 40, 10) };
    w.sess.lock().unwrap().pixels.insert(10, vec![l("Score 1")]);
    *w.desk.ocr.lock().unwrap() = vec![l("Score 2")];
    let out = act(&w, json!({"steps": [{"click": {"target": "e2"}}], "settle_ms": 0}));
    assert_eq!(out, "ok 1/1\n+ \"Score 2\" 320,305\n- \"Score 1\"");
}

#[test]
fn waitfor_sees_text_drawn_as_pixels() {
    let w = world();
    *w.desk.ocr.lock().unwrap() = vec![nuchdesk::core::pixels::Line { text: "Level done".into(), rect: rect(300, 300, 40, 10) }];
    let out = act(&w, json!({"win": "w1", "steps": [{"waitfor": {"text": "level", "timeout_ms": 300}}], "settle_ms": 0}));
    assert!(out.starts_with("ok 1/1"), "{out}");
}

#[test]
fn a_point_in_win_never_clicks_another_app_in_front() {
    let w = world();
    // The user's chat window lies over the editor and will not give way.
    w.desk.wins.lock().unwrap().insert(0, win(30, "chat.exe", rect(0, 0, 500, 500)));
    let out = act(&w, json!({"win": "w1", "steps": [{"click": {"target": {"x": 100, "y": 100}}}], "settle_ms": 0}));
    assert!(out.contains("chat.exe") && out.contains("100,100"), "{out}");
    assert!(!w.desk.calls().iter().any(|c| c.starts_with("click")), "{:?}", w.desk.calls());
}

#[test]
fn a_point_in_a_menu_of_the_same_app_is_clicked() {
    let w = world();
    let mut menu = win(31, "editor.exe", rect(0, 0, 100, 200));
    menu.pid = 10;
    w.desk.wins.lock().unwrap().insert(0, menu);
    let out = act(&w, json!({"win": "w1", "steps": [{"click": {"target": {"x": 50, "y": 50}}}], "settle_ms": 0}));
    assert!(out.starts_with("ok 1/1"), "{out}");
}

fn history(w: &World) -> serde_json::Value {
    serde_json::to_value(&w.sess.lock().unwrap().history).unwrap()
}

#[test]
fn names_work_as_targets() {
    let w = world();
    let out = act(&w, json!({"win": "editor", "steps": [
        {"click": {"target": "Save"}},
        {"type": {"text": "x", "into": "name"}}
    ], "settle_ms": 0}));
    assert!(out.starts_with("ok 2/2"), "{out}");
    assert_eq!(w.desk.calls(), vec!["click 30,20 Left x1", "focus [3]", "type x"]);
}

#[test]
fn a_name_that_appears_later_is_waited_for() {
    let w = world();
    let desk = w.desk.clone();
    *w.desk.hook.lock().unwrap() = Some(Box::new(move |call| {
        if call.starts_with("click 30,20") {
            let desk = desk.clone();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(400));
                desk.trees.lock().unwrap().get_mut(&10).unwrap().children.push(node(7, "menuitem", "Export", rect(100, 100, 20, 20), vec![]));
            });
        }
    }));
    let out = act(&w, json!({"steps": [{"click": {"target": "Save"}}, {"click": {"target": "Export"}}], "settle_ms": 0}));
    assert!(out.starts_with("ok 2/2"), "{out}");
    assert_eq!(w.desk.calls().last().unwrap(), "click 110,110 Left x1");
}

#[test]
fn an_ambiguous_name_is_never_guessed() {
    let w = world();
    w.desk.trees.lock().unwrap().get_mut(&10).unwrap().children.push(node(8, "button", "Save", rect(300, 10, 40, 20), vec![]));
    let out = act(&w, json!({"steps": [{"click": {"target": "Save"}}], "settle_ms": 0}));
    assert!(out.contains("2 things match") && out.contains("Save#2"), "{out}");
    assert!(w.desk.calls().is_empty());
    let out = act(&w, json!({"steps": [{"click": {"target": "Save#2"}}], "settle_ms": 0}));
    assert!(out.starts_with("ok"), "{out}");
}

#[test]
fn a_missing_name_and_a_denied_window_stop_the_batch() {
    let w = world();
    let out = act(&w, json!({"steps": [{"click": {"target": "Nope"}}], "settle_ms": 0}));
    assert!(out.contains("\"Nope\" is not on screen"), "{out}");
    let out = act(&w, json!({"win": "keepass", "steps": [{"click": {"target": "Vault"}}], "settle_ms": 0}));
    assert!(out.contains("deny_apps"), "{out}");
    w.desk.set_foreground(20);
    let out = act(&w, json!({"steps": [{"click": {"target": "Vault"}}], "settle_ms": 0}));
    assert!(out.contains("deny_apps"), "{out}");
    assert!(w.desk.calls().is_empty(), "{:?}", w.desk.calls());
}

#[test]
fn open_uses_the_new_window() {
    let w = world();
    let desk = w.desk.clone();
    *w.desk.hook.lock().unwrap() = Some(Box::new(move |call| {
        if call.starts_with("launch") {
            let d = win(30, "calc.exe", rect(100, 100, 300, 200));
            desk.trees.lock().unwrap().insert(30, node(40, "window", "Calc", d.rect, vec![node(41, "button", "Seven", rect(110, 110, 20, 20), vec![])]));
            desk.wins.lock().unwrap().insert(0, d);
            desk.set_foreground(30);
        }
    }));
    let out = act(&w, json!({"steps": [{"open": {"name": "calc"}}, {"click": {"target": "Seven"}}], "settle_ms": 0}));
    assert!(out.starts_with("ok 2/2"), "{out}");
    assert_eq!(w.desk.calls(), vec!["launch calc", "click 120,120 Left x1"]);
    assert_eq!(history(&w), json!([{"open": {"name": "calc"}}, {"click": {"target": "Seven", "button": null, "count": null}}]));
}

#[test]
fn history_holds_names_not_ids_and_only_what_worked() {
    let w = world();
    act(&w, json!({"steps": [
        {"click": {"target": "e2"}},
        {"type": {"text": "Budi", "into": "e3"}},
        {"click": {"target": {"x": 400, "y": 300}}},
        {"click": {"target": "e99"}}
    ], "settle_ms": 0}));
    let h = history(&w);
    assert_eq!(h[0], json!({"use": {"win": "editor.exe", "open": "C:\\Apps\\editor.exe"}}));
    assert_eq!(h[1]["click"]["target"], "Save");
    assert_eq!(h[2]["type"]["into"], "Name");
    assert_eq!(h[3]["click"]["target"], json!({"wx": 400, "wy": 300}));
    assert_eq!(h.as_array().unwrap().len(), 4);
}

#[test]
fn passwords_never_reach_the_history() {
    let w = world();
    *w.desk.password_focus.lock().unwrap() = true;
    act(&w, json!({"steps": [{"type": {"text": "rahasia1"}}], "settle_ms": 0}));
    w.desk.trees.lock().unwrap().get_mut(&10).unwrap().children[1].flags.password = true;
    let out = act(&w, json!({"steps": [{"set": {"values": {"Name": "rahasia2"}}}], "settle_ms": 0}));
    assert!(out.starts_with("ok"), "{out}");
    let h = history(&w).to_string();
    assert!(!h.contains("rahasia") && h.matches("{{password}}").count() == 2, "{h}");
}

#[test]
fn a_point_kept_in_the_window_follows_it() {
    let w = world();
    w.desk.wins.lock().unwrap()[0].rect = rect(100, 50, 800, 600);
    let out = act(&w, json!({"win": "w1", "steps": [{"click": {"target": {"wx": 5, "wy": 6}}}], "settle_ms": 0}));
    assert!(out.starts_with("ok"), "{out}");
    assert_eq!(w.desk.calls(), vec!["click 105,56 Left x1"]);
}

#[test]
fn an_open_menu_is_searched_without_taking_the_front() {
    let w = world();
    let mut menu = win(77, "editor.exe", rect(0, 20, 100, 100));
    menu.pid = 10;
    w.desk.menus.lock().unwrap().push(menu);
    w.desk.trees.lock().unwrap().insert(77, node(70, "menu", "", rect(0, 20, 100, 100), vec![node(71, "menuitem", "Export", rect(0, 20, 100, 20), vec![])]));
    let out = act(&w, json!({"steps": [{"click": {"target": "Export"}}], "settle_ms": 0}));
    assert!(out.starts_with("ok"), "{out}");
    assert_eq!(w.desk.calls(), vec!["click 50,30 Left x1"]);
}
