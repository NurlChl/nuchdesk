//! The input lock and the question popup, on the real desktop. The mouse and
//! keyboard are locked for a few seconds. Run with:
//! cargo test --test guard_live -- --ignored --test-threads=1
#![cfg(windows)]

mod support;
use serde_json::json;
use std::time::{Duration, Instant};
use support::{Client, Fixture, mouse, win_id, windows_titled};
use windows::Win32::Foundation::{LPARAM, POINT, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::{GetCursorPos, IDNO, PostMessageW, SetCursorPos, WM_COMMAND};

fn config(text: &str) -> std::path::PathBuf {
    let path = support::skills_dir().join(format!("guard-{}.toml", text.len()));
    std::fs::create_dir_all(support::skills_dir()).unwrap();
    std::fs::write(&path, text).unwrap();
    path
}

fn send(inputs: &[INPUT]) {
    unsafe { SendInput(inputs, std::mem::size_of::<INPUT>() as i32) };
    std::thread::sleep(Duration::from_millis(200));
}

/// Input from "someone else": not tagged as Nuchdesk's.
fn move_mouse(dx: i32) {
    send(&[INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi: MOUSEINPUT { dx, dy: 0, dwFlags: MOUSEEVENTF_MOVE, ..Default::default() } } }]);
}

fn keys(vks: &[VIRTUAL_KEY]) {
    let k = |vk: VIRTUAL_KEY, flags| INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: vk, wScan: 0, dwFlags: flags, time: 0, dwExtraInfo: 0 } } };
    let mut seq: Vec<INPUT> = vks.iter().map(|v| k(*v, KEYBD_EVENT_FLAGS(0))).collect();
    seq.extend(vks.iter().rev().map(|v| k(*v, KEYEVENTF_KEYUP)));
    send(&seq);
}

fn moved() -> bool {
    mouse::dpi_aware();
    unsafe { SetCursorPos(400, 400).unwrap() };
    move_mouse(60);
    let mut p = POINT::default();
    unsafe { GetCursorPos(&mut p).unwrap() };
    p.x != 400
}

#[test]
#[ignore]
fn input_is_locked_while_the_ai_works_and_pause_frees_it() {
    let cfg = config("lock_input = true\n");
    let mut c = Client::start(&["--config", cfg.to_str().unwrap()]);
    assert!(moved(), "free before the AI does anything");
    let out = c.call_text("act", json!({"steps": [{"wait": {"ms": 100}}]}));
    assert!(out.starts_with("ok"), "{out}");
    assert!(!moved(), "locked right after a batch");
    let pause = [VK_CONTROL, VK_MENU, VK_SHIFT, VIRTUAL_KEY(b'P' as u16)];
    keys(&pause);
    assert!(moved(), "Pause gives the mouse back");
    keys(&pause);
    assert!(!moved(), "the same keys lock it again");
    drop(c);
    std::thread::sleep(Duration::from_millis(500));
    assert!(moved(), "free once the server is gone");
}

#[test]
#[ignore]
fn a_risky_step_asks_and_injected_keys_cannot_say_yes() {
    let fx = Fixture::open();
    let cfg = config("ask_first = true\nlock_input = false\n# ask\n");
    let mut c = Client::start(&["--config", cfg.to_str().unwrap()]);
    let id = win_id(&c.call_text("look", json!({})), &fx.title).unwrap();
    let pid = c.pid();
    let answer = std::thread::spawn(move || {
        let title = format!("Nuchdesk ({pid})");
        let start = Instant::now();
        let h = loop {
            if let Some(h) = windows_titled(&title, pid).first() {
                break h.0 as usize;
            }
            assert!(start.elapsed() < Duration::from_secs(10), "no question appeared");
            std::thread::sleep(Duration::from_millis(100));
        };
        std::thread::sleep(Duration::from_millis(500));
        keys(&[VK_MENU, VIRTUAL_KEY(b'Y' as u16)]);
        std::thread::sleep(Duration::from_millis(500));
        assert!(!windows_titled(&title, pid).is_empty(), "injected keys answered the question");
        let h = windows::Win32::Foundation::HWND(h as *mut _);
        unsafe { PostMessageW(Some(h), WM_COMMAND, WPARAM(IDNO.0 as usize), LPARAM(0)).unwrap() };
    });
    let out = c.call_text("act", json!({"win": id, "steps": [{"key": {"keys": "shift+delete"}}]}));
    answer.join().unwrap();
    assert!(out.contains("did not allow"), "{out}");
}
