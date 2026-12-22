//! Live tests on the real desktop, against the fixture window only. Run with:
//! cargo test --test live -- --ignored --test-threads=1

mod support;
use serde_json::json;
use std::time::Instant;
use support::{Client, Fixture, visible_windows_of_class, win_id, windows_of_class};

#[test]
#[ignore]
fn look_reads_fixture() {
    let fx = Fixture::open();
    let mut c = Client::start(&[]);
    let overview = c.call_text("look", json!({}));
    let id = win_id(&overview, &fx.title).unwrap_or_else(|| panic!("no fixture in:\n{overview}"));
    let t = Instant::now();
    let text = c.call_text("look", json!({"win": id}));
    let ms = t.elapsed().as_millis();
    eprintln!("{ms} ms, {} chars\n{text}", text.len());
    assert!(text.contains(" doc ") || text.contains(" edit "), "{text}");
    assert!(text.contains("button \"Press me\""), "{text}");
    assert!(ms < 1000, "took {ms} ms");
}

#[test]
#[ignore]
fn look_since_shows_only_changes() {
    let fx = Fixture::open();
    let mut c = Client::start(&[]);
    let overview = c.call_text("look", json!({}));
    let id = win_id(&overview, &fx.title).unwrap();
    c.call_text("look", json!({"win": id}));
    let text = c.call_text("look", json!({"win": id, "since": true}));
    assert!(text.ends_with("no changes"), "{text}");
}

/// Element id of the first line in `look` output that contains `needle`.
fn elem_id(text: &str, needle: &str) -> String {
    let line = text.lines().find(|l| l.contains(needle)).unwrap_or_else(|| panic!("no {needle} in\n{text}"));
    line.trim_start().split(' ').next().unwrap().to_string()
}

#[test]
#[ignore]
fn act_types_unicode_and_clicks() {
    let fx = Fixture::open();
    let mut c = Client::start(&[]);
    let overview = c.call_text("look", json!({}));
    let id = win_id(&overview, &fx.title).unwrap();
    let tree = c.call_text("look", json!({"win": id}));
    let edit = elem_id(&tree, " doc ");
    let button = elem_id(&tree, "\"Press me\"");
    let out = c.call_text("act", json!({"win": id, "steps": [
        {"type": {"text": "Halo dunia 😀\nbaris dua", "into": edit}},
        {"click": {"target": button}}
    ]}));
    eprintln!("{out}");
    assert!(out.starts_with("ok 2/2"), "{out}");
    assert!(out.contains("pressed 1"), "{out}");
    let after = c.call_text("look", json!({"win": id}));
    assert!(after.contains("Halo dunia 😀"), "{after}");
    assert!(after.contains("baris dua"), "{after}");
}

/// Presses the emergency hotkey the way a keyboard would (as far as RegisterHotKey can tell).
fn press_emergency_hotkey() {
    use windows::Win32::UI::Input::KeyboardAndMouse::*;
    let k = |vk: VIRTUAL_KEY, up: bool| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT { wVk: vk, wScan: 0, dwFlags: if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) }, time: 0, dwExtraInfo: 0 },
        },
    };
    let seq = [
        k(VK_CONTROL, false), k(VK_MENU, false), k(VK_SHIFT, false), k(VK_BACK, false),
        k(VK_BACK, true), k(VK_SHIFT, true), k(VK_MENU, true), k(VK_CONTROL, true),
    ];
    unsafe { SendInput(&seq, std::mem::size_of::<INPUT>() as i32) };
}

#[test]
#[ignore]
fn hotkey_stops_a_running_act() {
    let fx = Fixture::open();
    let mut c = Client::start(&[]);
    let overview = c.call_text("look", json!({}));
    let id = win_id(&overview, &fx.title).unwrap();
    std::thread::spawn(|| {
        std::thread::sleep(std::time::Duration::from_millis(700));
        press_emergency_hotkey();
    });
    let out = c.call_text("act", json!({"win": id, "steps": [{"wait": {"ms": 3000}}, {"key": {"keys": "a"}}]}));
    assert!(out.starts_with("stopped at 1/2: stopped by user"), "{out}");
    let again = c.call_text("act", json!({"win": id, "steps": [{"key": {"keys": "a"}}]}));
    assert!(again.contains("Resume"), "{again}");
}

#[test]
#[ignore]
fn shot_primary_is_small_jpeg() {
    let mut c = Client::start(&[]);
    let r = c.request("tools/call", json!({"name": "shot", "arguments": {}}));
    let content = r["result"]["content"].as_array().unwrap();
    let img = content.iter().find(|c| c["type"] == "image").unwrap_or_else(|| panic!("{r}"));
    use base64::Engine;
    let bytes = base64::engine::general_purpose::STANDARD.decode(img["data"].as_str().unwrap()).unwrap();
    assert_eq!(&bytes[..2], &[0xFF, 0xD8]);
    assert!(bytes.len() < 400_000, "{} bytes", bytes.len());
    let line = content.iter().find_map(|c| c["text"].as_str()).unwrap();
    let w: u32 = line.split(' ').nth(1).unwrap().split('x').next().unwrap().parse().unwrap();
    assert!(w <= 1280, "{line}");
    let img = image::load_from_memory(&bytes).unwrap().to_luma8();
    let (min, max) = img.pixels().fold((255u8, 0u8), |(lo, hi), p| (lo.min(p[0]), hi.max(p[0])));
    assert!(max - min > 40, "image looks blank ({min}..{max})");
    eprintln!("{line}, {} KB", bytes.len() / 1024);
}

#[test]
#[ignore]
fn app_moves_minimizes_and_closes_fixture() {
    let fx = Fixture::open();
    let mut c = Client::start(&[]);
    let overview = c.call_text("look", json!({}));
    let id = win_id(&overview, &fx.title).unwrap();
    let out = c.call_text("app", json!({"op": "move", "win": id, "rect": {"x": 120, "y": 140, "w": 700, "h": 500}}));
    // DPI-unaware apps round through logical units, so allow a pixel or two.
    let geo = out.split_whitespace().find(|t| t.contains('x') && t.chars().next().unwrap().is_ascii_digit()).unwrap();
    let (w, h) = geo.split_once('x').unwrap();
    let (w, h): (i32, i32) = (w.parse().unwrap(), h.parse().unwrap());
    assert!(out.contains("120,140") || out.contains("121,140") || out.contains("120,141"), "{out}");
    assert!((w - 700).abs() <= 2 && (h - 500).abs() <= 2, "{out}");
    let out = c.call_text("app", json!({"op": "min", "win": id}));
    assert!(out.contains(" min"), "{out}");
    let out = c.call_text("app", json!({"op": "restore", "win": id}));
    assert!(!out.contains(" min"), "{out}");
    let out = c.call_text("app", json!({"op": "close", "win": id}));
    assert!(out.contains("is gone"), "{out}");
}

#[test]
#[ignore]
fn app_launches_by_path_and_reports_new_window() {
    let exe = std::fs::canonicalize("target/debug/examples/fixture.exe").unwrap();
    let mut c = Client::start(&[]);
    let out = c.call_text("app", json!({"op": "launch", "name": exe.to_string_lossy()}));
    assert!(out.starts_with("opened") && out.contains("Nuchdesk Fixture"), "{out}");
    let id = out.lines().nth(1).unwrap().split(' ').next().unwrap().to_string();
    let closed = c.call_text("app", json!({"op": "close", "win": id}));
    assert!(closed.contains("is gone"), "{closed}");
}

#[test]
#[ignore]
fn app_launch_unknown_name_is_a_clear_error() {
    let mut c = Client::start(&[]);
    let out = c.call_text("app", json!({"op": "launch", "name": "zzqx-no-such-app-123"}));
    assert!(out.contains("no app named"), "{out}");
}

#[test]
#[ignore]
fn web_fetches_public_url() {
    let mut c = Client::start(&[]);
    let out = c.call_text("web", json!({"url": "https://example.com"}));
    assert!(out.contains("Example Domain"), "{out}");
}

#[test]
#[ignore]
fn web_reads_edge_page() {
    let mut c = Client::start(&[]);
    std::process::Command::new("cmd")
        .args(["/c", "start", "", "msedge", "--inprivate", "--new-window", "https://example.com"])
        .status()
        .unwrap();
    let mut id = None;
    for _ in 0..40 {
        std::thread::sleep(std::time::Duration::from_millis(250));
        let overview = c.call_text("look", json!({}));
        if let Some(w) = win_id(&overview, "Example Domain") {
            id = Some(w);
            break;
        }
    }
    let id = id.expect("Edge window with example.com did not appear");
    std::thread::sleep(std::time::Duration::from_millis(1000));
    if std::env::var("DEBUG_EDGE").is_ok() {
        eprintln!("{}", c.call_text("look", json!({"win": id, "max": 60})));
    }
    let out = c.call_text("web", json!({"win": id}));
    c.call_text("app", json!({"op": "close", "win": id}));
    eprintln!("{out}");
    assert!(out.contains("Example Domain") || out.contains("documentation examples"), "{out}");
}

#[test]
#[ignore]
fn popup_and_border_show_while_working_then_hide() {
    let mut c = Client::start(&[]);
    let overview = c.call_text("look", json!({}));
    let screens = overview.lines().filter(|l| l.starts_with("screen ")).count();
    assert!(!overview.contains("\"Nuchdesk\""), "own windows must not be listed:\n{overview}");
    let pid = c.pid();
    let seen = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(800));
        (visible_windows_of_class("NuchdeskPopup", pid), visible_windows_of_class("NuchdeskBorder", pid))
    });
    let out = c.call_text("act", json!({"steps": [{"wait": {"ms": 1500}}]}));
    assert!(out.starts_with("ok 1/1"), "{out}");
    let (popups, borders) = seen.join().unwrap();
    assert_eq!(popups, 1, "popup visible while working");
    assert_eq!(borders, 4 * screens, "four border strips per screen");
    std::thread::sleep(std::time::Duration::from_millis(300));
    assert_eq!(visible_windows_of_class("NuchdeskBorder", pid), 0, "border gone when idle");
    assert_eq!(visible_windows_of_class("NuchdeskPopup", pid), 1, "popup lingers briefly showing Done");
    std::thread::sleep(std::time::Duration::from_millis(3300));
    assert_eq!(visible_windows_of_class("NuchdeskPopup", pid), 0, "popup hides 3 s after idle");
}

/// Clicks the bottom-right button (Stop while working, Resume while stopped)
/// of the popup belonging to nuchdesk process `pid`.
fn click_popup_right_button(pid: u32) {
    use windows::Win32::Foundation::{LPARAM, RECT, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{GetClientRect, PostMessageW, WM_LBUTTONUP};
    unsafe {
        let h = *windows_of_class("NuchdeskPopup", pid).first().expect("popup window");
        let mut rc = RECT::default();
        GetClientRect(h, &mut rc).unwrap();
        let k = rc.right as f32 / 330.0;
        let (x, y) = (rc.right - (48.0 * k) as i32, rc.bottom - (25.0 * k) as i32);
        PostMessageW(Some(h), WM_LBUTTONUP, WPARAM(0), LPARAM(((y as isize) << 16) | (x as isize & 0xFFFF))).unwrap();
    }
}

#[test]
#[ignore]
fn popup_stop_and_resume_buttons() {
    let mut c = Client::start(&[]);
    let pid = c.pid();
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(700));
        click_popup_right_button(pid);
    });
    let out = c.call_text("act", json!({"steps": [{"wait": {"ms": 3000}}, {"key": {"keys": "f24"}}]}));
    assert!(out.starts_with("stopped at 1/2: stopped by user"), "{out}");
    assert!(c.call_text("status", json!({})).contains("mode: stopped"));
    click_popup_right_button(pid);
    std::thread::sleep(std::time::Duration::from_millis(300));
    let status = c.call_text("status", json!({}));
    assert!(status.contains("mode: idle"), "{status}");
}

/// Two instances, like Claude Desktop and Claude Code both running Nuchdesk.
#[test]
#[ignore]
fn hotkey_and_stop_reach_every_instance() {
    let mut a = Client::start(&[]);
    let mut b = Client::start(&[]);
    std::thread::sleep(std::time::Duration::from_millis(500));
    std::thread::spawn(|| {
        std::thread::sleep(std::time::Duration::from_millis(700));
        press_emergency_hotkey();
    });
    // B is the one working; the hotkey must stop it even if A got the hotkey first.
    let out = b.call_text("act", json!({"steps": [{"wait": {"ms": 3000}}, {"key": {"keys": "f24"}}]}));
    assert!(out.starts_with("stopped at 1/2: stopped by user"), "{out}");
    std::thread::sleep(std::time::Duration::from_millis(400));
    assert!(a.call_text("status", json!({})).contains("mode: stopped"), "A not stopped");
    // One popup for both sessions; Resume there resumes both.
    let owners: Vec<u32> = [a.pid(), b.pid()].into_iter().filter(|p| visible_windows_of_class("NuchdeskPopup", *p) == 1).collect();
    assert_eq!(owners.len(), 1, "exactly one popup on screen");
    click_popup_right_button(owners[0]);
    std::thread::sleep(std::time::Duration::from_millis(400));
    assert!(a.call_text("status", json!({})).contains("mode: idle"), "A not resumed");
    assert!(b.call_text("status", json!({})).contains("mode: idle"), "B not resumed");
}

/// Pause clicked in one instance's popup holds a batch running in another.
#[test]
#[ignore]
fn pause_reaches_every_instance() {
    let mut a = Client::start(&[]);
    let mut b = Client::start(&[]);
    let a_pid = a.pid();
    std::thread::sleep(std::time::Duration::from_millis(500));
    let ta = std::thread::spawn(move || a.call_text("act", json!({"steps": [{"wait": {"ms": 3500}}]})));
    let tb = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(200));
        let t = std::time::Instant::now();
        let out = b.call_text("act", json!({"steps": [{"wait": {"ms": 1000}}, {"wait": {"ms": 10}}]}));
        (out, t.elapsed())
    });
    std::thread::sleep(std::time::Duration::from_millis(600));
    click_popup_left_button(a_pid); // Pause in A
    std::thread::sleep(std::time::Duration::from_millis(1500));
    click_popup_left_button(a_pid); // Resume in A
    let (out, took) = tb.join().unwrap();
    assert!(out.starts_with("ok 2/2"), "{out}");
    assert!(took >= std::time::Duration::from_millis(1800), "B was not held: {took:?}");
    assert!(ta.join().unwrap().starts_with("ok 1/1"));
}

fn click_popup_left_button(pid: u32) {
    use windows::Win32::Foundation::{LPARAM, RECT, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{GetClientRect, PostMessageW, WM_LBUTTONUP};
    unsafe {
        let h = *windows_of_class("NuchdeskPopup", pid).first().expect("popup window");
        let mut rc = RECT::default();
        GetClientRect(h, &mut rc).unwrap();
        let k = rc.right as f32 / 330.0;
        let (x, y) = (rc.right - (128.0 * k) as i32, rc.bottom - (25.0 * k) as i32);
        PostMessageW(Some(h), WM_LBUTTONUP, WPARAM(0), LPARAM(((y as isize) << 16) | (x as isize & 0xFFFF))).unwrap();
    }
}

/// Without the app, a session's own popup can be dragged and closed with ×
/// too; closing does not stop the AI, the next batch shows it again in place.
#[test]
#[ignore]
fn session_popup_drags_and_closes() {
    use support::{mouse, window_rect};
    let mut c = Client::start(&[]);
    let pid = c.pid();
    let t = std::thread::spawn(move || {
        let out = c.call_text("act", json!({"steps": [{"wait": {"ms": 6000}}]}));
        (c, out)
    });
    let mut tries = 0;
    while windows_of_class("NuchdeskPopup", pid).is_empty() && tries < 30 {
        std::thread::sleep(std::time::Duration::from_millis(100));
        tries += 1;
    }
    let h = *windows_of_class("NuchdeskPopup", pid).first().expect("popup shown");
    let r0 = window_rect(h);
    let k = (r0.2 - r0.0) as f32 / 330.0;
    let grip = (r0.0 + (120.0 * k) as i32, r0.1 + (22.0 * k) as i32);
    mouse::drag(grip, (grip.0 - 300, grip.1 - 200));
    std::thread::sleep(std::time::Duration::from_millis(400));
    let r1 = window_rect(h);
    assert!((r1.0 - (r0.0 - 300)).abs() < 12 && (r1.1 - (r0.1 - 200)).abs() < 12, "not moved: {r0:?} -> {r1:?}");
    mouse::click(r1.2 - (17.0 * k) as i32, r1.1 + (17.0 * k) as i32);
    std::thread::sleep(std::time::Duration::from_millis(400));
    assert_eq!(visible_windows_of_class("NuchdeskPopup", pid), 0, "× did not hide the popup");
    let (mut c, out) = t.join().unwrap();
    assert!(out.starts_with("ok"), "closing or moving the popup stopped the AI: {out}");
    std::thread::sleep(std::time::Duration::from_millis(3500));
    let t = std::thread::spawn(move || c.call_text("act", json!({"steps": [{"wait": {"ms": 1500}}]})));
    std::thread::sleep(std::time::Duration::from_millis(600));
    let shown = windows_of_class("NuchdeskPopup", pid);
    assert_eq!(shown.len(), 1, "next batch did not show the popup");
    let r2 = window_rect(shown[0]);
    assert!((r2.0 - r1.0).abs() < 12 && (r2.1 - r1.1).abs() < 12, "popup did not keep its place: {r1:?} -> {r2:?}");
    let _ = t.join();
}

/// The point after a drawn text such as `"Start game" 412,300`.
fn point_of(text: &str, needle: &str) -> serde_json::Value {
    let line = text.lines().find(|l| l.contains(needle)).unwrap_or_else(|| panic!("no {needle} in\n{text}"));
    let (x, y) = line.rsplit(' ').next().unwrap().split_once(',').unwrap();
    json!({"x": x.parse::<i32>().unwrap(), "y": y.parse::<i32>().unwrap()})
}

#[test]
#[ignore]
fn drawn_text_is_read_clicked_and_followed_without_a_screenshot() {
    let fx = Fixture::open();
    let mut c = Client::start(&[]);
    let overview = c.call_text("look", json!({}));
    let id = win_id(&overview, &fx.title).unwrap();
    c.call_text("app", json!({"op": "focus", "win": id}));
    let t = Instant::now();
    let text = c.call_text("look", json!({"win": id}));
    eprintln!("look with OCR: {} ms\n{text}", t.elapsed().as_millis());
    assert!(text.contains("\"Welcome to level 1\""), "{text}");
    assert!(text.contains("\"Settings\""), "two buttons on one row must stay apart:\n{text}");

    let t = Instant::now();
    let out = c.call_text("act", json!({"win": id, "steps": [{"click": {"target": point_of(&text, "Start game")}}]}));
    let ms = t.elapsed().as_millis();
    eprintln!("act: {ms} ms\n{out}");
    assert!(out.contains("+ \"Welcome to level 2\""), "must wait for the animation to end:\n{out}");
    assert!(!out.contains("Settings"), "only changes:\n{out}");
    assert!(ms < 2500, "{ms} ms");

    let r = c.request("tools/call", json!({"name": "shot", "arguments": {"changed": true}}));
    let line = r["result"]["content"].as_array().unwrap().iter().find_map(|c| c["text"].as_str()).unwrap().to_string();
    eprintln!("{line}");
    let size = line.split(' ').nth(1).unwrap().split_once('x').unwrap();
    let (w, h): (u32, u32) = (size.0.parse().unwrap(), size.1.parse().unwrap());
    assert!(w <= 560 && h <= 260, "{line}");
}

#[test]
#[ignore]
fn find_falls_back_to_drawn_text() {
    let fx = Fixture::open();
    let mut c = Client::start(&[]);
    let overview = c.call_text("look", json!({}));
    let id = win_id(&overview, &fx.title).unwrap();
    c.call_text("app", json!({"op": "focus", "win": id}));
    let text = c.call_text("look", json!({"win": id, "find": "settings"}));
    assert!(text.contains("\"Settings\"") && !text.contains("Welcome"), "{text}");
}

/// Show a task once by hand, save it, and have it replayed in one call; then
/// again with the app closed, which opens it first.
#[test]
#[ignore]
fn a_recorded_task_replays_even_after_the_app_was_closed() {
    use nuchdesk::core::skills::{Skill, Store, compact, tidy};
    use nuchdesk::platform::windows::record::Recording;
    use support::mouse;
    mouse::dpi_aware();
    let fx = Fixture::open();
    let mut c = Client::start(&[]);
    let id = win_id(&c.call_text("look", json!({})), &fx.title).unwrap();
    c.call_text("app", json!({"op": "focus", "win": id}));
    let main = support::windows_titled(&fx.title, fx.pid())[0];
    let middle = |class: windows::core::PCWSTR, text: windows::core::PCWSTR| {
        let h = unsafe { windows::Win32::UI::WindowsAndMessaging::FindWindowExW(Some(main), None, class, text) }.unwrap();
        let (l, t, r, b) = support::window_rect(h);
        ((l + r) / 2, (t + b) / 2)
    };
    let (button, edit) = (middle(windows::core::w!("BUTTON"), windows::core::w!("Press me")), middle(windows::core::w!("EDIT"), windows::core::PCWSTR::null()));

    let rec = Recording::with_pictures(true, nuchdesk::core::policy::Policy::from_config(&Default::default())).unwrap();
    mouse::click(edit.0, edit.1);
    c.call_text("act", json!({"win": id, "steps": [{"type": {"text": "Halo é"}}], "settle_ms": 0}));
    mouse::click(button.0, button.1);
    std::thread::sleep(std::time::Duration::from_millis(400));
    let (steps, frames) = rec.finish_taped();
    let steps = tidy(steps);
    // A picture per step and one of the end, all JPEG.
    assert!(frames.len() >= 3 && frames.last().unwrap().0 == 0, "{:?}", frames.iter().map(|f| f.0).collect::<Vec<_>>());
    assert!(frames.iter().all(|f| f.1.starts_with(&[0xFF, 0xD8])));
    let shown = compact(&steps).to_string();
    eprintln!("{shown}");
    assert!(shown.contains(r#""win":"fixture.exe""#) && shown.contains(r#""target":"Press me""#), "{shown}");
    assert!(shown.contains("Halo é"), "{shown}");

    Store::at(support::skills_dir()).save("rekaman", &Skill { steps, ..Default::default() }).unwrap();
    let t = Instant::now();
    let out = c.call_text("skill", json!({"op": "run", "name": "rekaman"}));
    eprintln!("replay: {} ms: {out}", t.elapsed().as_millis());
    assert!(out.starts_with("ok "), "{out}");
    assert!(out.len() < 60, "a good run needs no report: {out}");
    assert!(c.call_text("look", json!({"win": id})).contains("pressed 2"));

    drop(fx);
    let out = c.call_text("skill", json!({"op": "run", "name": "rekaman"}));
    let over = c.call_text("look", json!({}));
    // Close what the skill opened: the only fixture there is now.
    let new = win_id(&over, "Nuchdesk Fixture").unwrap_or_else(|| panic!("{out}\n{over}"));
    let after = c.call_text("look", json!({"win": new}));
    c.call_text("app", json!({"op": "close", "win": new}));
    assert!(out.starts_with("ok "), "{out}");
    assert!(after.contains("pressed 1"), "{after}");
}

/// Names instead of ids: a whole task in one call, with no look before it.
#[test]
#[ignore]
fn one_call_does_a_task_by_name() {
    let fx = Fixture::open();
    let mut c = Client::start(&[]);
    let t = Instant::now();
    let out = c.call_text("act", json!({"win": fx.title, "steps": [
        {"click": {"target": "Press me"}},
        {"click": {"target": "Press me"}},
        {"click": {"target": "Start game"}},
        {"waitfor": {"text": "level 2"}}
    ]}));
    eprintln!("{} ms: {out}", t.elapsed().as_millis());
    assert!(out.starts_with("ok 4/4") && out.contains("pressed 2"), "{out}");
}
