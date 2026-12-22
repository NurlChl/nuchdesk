//! The desktop app, driven for real. Run with --ignored --test-threads=1 while
//! the user is idle. Each test uses its own NUCHDESK_INSTANCE so it never
//! meets the user's own Nuchdesk app or servers.

mod support;
use serde_json::json;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};
use support::Client;

pub struct App {
    pub child: Child,
    pub instance: String,
}

impl App {
    pub fn start(instance: &str) -> App {
        // Never the user's own settings, which the app also writes.
        let dir = support::skills_dir();
        std::fs::create_dir_all(&dir).unwrap();
        let cfg = dir.join(format!("{instance}.toml"));
        App::start_with(instance, &["--app", "--config", cfg.to_str().unwrap()])
    }

    pub fn start_with(instance: &str, args: &[&str]) -> App {
        let child = Command::new(env!("CARGO_BIN_EXE_nuchdesk"))
            .env("NUCHDESK_SKILLS", support::skills_dir())
            .env("NUCHDESK_LOGS", support::skills_dir())
            .args(args)
            .env("NUCHDESK_INSTANCE", instance)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("start app");
        App { child, instance: instance.into() }
    }
}

impl Drop for App {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn instance(name: &str) -> String {
    format!("test-{}-{name}", std::process::id())
}

/// Overview lines of Nuchdesk app windows. (The overview has no pids; the
/// user's own Nuchdesk app must not be open while these tests run.)
fn app_windows(c: &mut Client, _pid: u32) -> Vec<String> {
    let overview = c.call_text("look", json!({}));
    overview
        .lines()
        .filter(|l| l.starts_with('w') && l.contains("\"Nuchdesk\" nuchdesk.exe"))
        .map(String::from)
        .collect()
}

fn foreground_pid() -> u32 {
    use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};
    let mut pid = 0u32;
    unsafe {
        GetWindowThreadProcessId(GetForegroundWindow(), Some(&mut pid));
    }
    pid
}

fn wait_for(limit: Duration, mut f: impl FnMut() -> bool) -> bool {
    let t = Instant::now();
    while t.elapsed() < limit {
        if f() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    false
}

#[test]
#[ignore]
fn app_window_opens_without_console() {
    let app = App::start(&instance("open"));
    let mut c = Client::start(&[]);
    let pid = app.child.id();
    assert!(wait_for(Duration::from_secs(8), || !app_windows(&mut c, pid).is_empty()), "no Nuchdesk window from pid {pid}");
    let kids = Command::new("powershell")
        .args(["-NoProfile", "-Command", &format!("(Get-CimInstance Win32_Process -Filter 'ParentProcessId={pid}').Name")])
        .output()
        .unwrap();
    let kids = String::from_utf8_lossy(&kids.stdout);
    assert!(!kids.to_lowercase().contains("conhost"), "console child: {kids}");
}

#[test]
#[ignore]
fn second_launch_shows_first() {
    let inst = instance("single");
    let first = App::start(&inst);
    let mut c = Client::start(&[]);
    let pid = first.child.id();
    assert!(wait_for(Duration::from_secs(8), || !app_windows(&mut c, pid).is_empty()));
    // Something else is in front, as when the user double-clicks the exe again.
    let _fx = support::Fixture::open();
    std::thread::sleep(Duration::from_millis(500));
    assert_ne!(foreground_pid(), pid, "fixture should be in front");
    let mut second = App::start(&inst);
    let t = Instant::now();
    let exited = loop {
        if let Ok(Some(_)) = second.child.try_wait() {
            break true;
        }
        if t.elapsed() > Duration::from_secs(3) {
            break false;
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    assert!(exited, "second app did not exit");
    assert_eq!(app_windows(&mut c, pid).len(), 1);
    assert!(wait_for(Duration::from_secs(2), || foreground_pid() == pid), "first app's window not brought to the front");
}

#[test]
#[ignore]
fn connect_buttons_present() {
    let app = App::start(&instance("connect"));
    let mut c = Client::start(&[]);
    let pid = app.child.id();
    assert!(wait_for(Duration::from_secs(8), || !app_windows(&mut c, pid).is_empty()));
    let id = app_windows(&mut c, pid)[0].split(' ').next().unwrap().to_string();
    let mut text = String::new();
    let found = wait_for(Duration::from_secs(5), || {
        text = c.call_text("look", json!({"win": id}));
        ["Claude Desktop", "Claude Code", "Codex"].iter().all(|s| text.contains(s))
    });
    assert!(found, "{text}");
}

#[test]
#[ignore]
fn close_hides_to_tray() {
    let inst = instance("tray");
    let mut app = App::start(&inst);
    let mut c = Client::start(&[]);
    let pid = app.child.id();
    assert!(wait_for(Duration::from_secs(8), || !app_windows(&mut c, pid).is_empty()));
    let id = app_windows(&mut c, pid)[0].split(' ').next().unwrap().to_string();
    c.call_text("app", json!({"op": "close", "win": id}));
    assert!(wait_for(Duration::from_secs(3), || app_windows(&mut c, pid).is_empty()), "window still shown");
    std::thread::sleep(Duration::from_secs(2));
    assert!(matches!(app.child.try_wait(), Ok(None)), "app exited on close");
    let _second = App::start(&inst);
    assert!(wait_for(Duration::from_secs(5), || app_windows(&mut c, pid).len() == 1), "window did not come back");
}

/// Two AI sessions working at once get one popup, the app's, and its Stop
/// button stops both.
#[test]
#[ignore]
fn one_popup_for_two_servers() {
    use support::{visible_windows_of_class, windows_titled};
    let inst = instance("popup");
    let app = App::start(&inst);
    let app_pid = app.child.id();
    let mut a = Client::start_in(&inst, &[]);
    let mut b = Client::start_in(&inst, &[]);
    std::thread::sleep(Duration::from_millis(3000)); // servers find the hub
    let (pa, pb) = (a.pid(), b.pid());
    let ta = std::thread::spawn(move || {
        let out = a.call_text("act", json!({"steps": [{"wait": {"ms": 6000}}]}));
        (a, out)
    });
    let tb = std::thread::spawn(move || {
        let out = b.call_text("act", json!({"steps": [{"wait": {"ms": 6000}}]}));
        (b, out)
    });
    assert!(wait_for(Duration::from_secs(3), || windows_titled("Nuchdesk status", app_pid).len() == 1), "app popup not shown");
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(visible_windows_of_class("NuchdeskPopup", pa) + visible_windows_of_class("NuchdeskPopup", pb), 0, "servers showed their own popup");
    // Stop is the right pill: 72x26, 12 px from the right and bottom edges.
    let (x, y) = {
        use windows::Win32::Foundation::RECT;
        use windows::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext};
        use windows::Win32::UI::WindowsAndMessaging::GetWindowRect;
        let h = windows_titled("Nuchdesk status", app_pid)[0];
        let mut rc = RECT::default();
        unsafe {
            let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            GetWindowRect(h, &mut rc).unwrap();
        }
        let k = (rc.right - rc.left) as f32 / 330.0;
        (rc.right - (48.0 * k) as i32, rc.bottom - (25.0 * k) as i32)
    };
    support::mouse::click(x, y);
    let (mut a, out_a) = ta.join().unwrap();
    let (mut b, out_b) = tb.join().unwrap();
    assert!(out_a.contains("stopped by user"), "{out_a}");
    assert!(out_b.contains("stopped by user"), "{out_b}");
    // Leave both servers (and the shared events of this instance) resumed.
    let _ = (a.call_text("status", json!({})), b.call_text("status", json!({})));
}

/// If the app dies, each server shows its own popup again within 3 s, and its
/// Stop works. (Stop is pressed on the server's popup, not with the hotkey,
/// which would also stop the user's own sessions.)
#[test]
#[ignore]
fn app_killed_servers_fall_back() {
    use support::{visible_windows_of_class, windows_of_class, windows_titled};
    let inst = instance("fallback");
    let mut app = App::start(&inst);
    let app_pid = app.child.id();
    let mut a = Client::start_in(&inst, &[]);
    std::thread::sleep(Duration::from_millis(3000));
    let pa = a.pid();
    let t = std::thread::spawn(move || {
        let out = a.call_text("act", json!({"steps": [{"wait": {"ms": 9000}}]}));
        (a, out)
    });
    assert!(wait_for(Duration::from_secs(3), || windows_titled("Nuchdesk status", app_pid).len() == 1), "app popup not shown");
    assert_eq!(visible_windows_of_class("NuchdeskPopup", pa), 0);
    let _ = app.child.kill();
    let _ = app.child.wait();
    let t0 = Instant::now();
    assert!(wait_for(Duration::from_secs(3), || visible_windows_of_class("NuchdeskPopup", pa) == 1), "server popup did not return");
    eprintln!("fallback after {} ms", t0.elapsed().as_millis());
    unsafe {
        use windows::Win32::Foundation::{LPARAM, RECT, WPARAM};
        use windows::Win32::UI::WindowsAndMessaging::{GetClientRect, PostMessageW, WM_LBUTTONUP};
        let h = windows_of_class("NuchdeskPopup", pa)[0];
        let mut rc = RECT::default();
        GetClientRect(h, &mut rc).unwrap();
        let k = rc.right as f32 / 330.0;
        let (x, y) = (rc.right - (48.0 * k) as i32, rc.bottom - (25.0 * k) as i32);
        PostMessageW(Some(h), WM_LBUTTONUP, WPARAM(0), LPARAM(((y as isize) << 16) | (x as isize & 0xFFFF))).unwrap();
    }
    let (_a, out) = t.join().unwrap();
    assert!(out.contains("stopped by user"), "{out}");
}

/// The popup can be dragged away and closed with ×; it stays where it was put,
/// closing does not stop the AI, and the next batch shows it again.
#[test]
#[ignore]
fn app_popup_drags_and_closes() {
    use support::{mouse, window_rect, windows_titled};
    let inst = instance("drag");
    let app = App::start(&inst);
    let app_pid = app.child.id();
    let mut a = Client::start_in(&inst, &[]);
    std::thread::sleep(Duration::from_millis(3000));
    let t = std::thread::spawn(move || {
        let out = a.call_text("act", json!({"steps": [{"wait": {"ms": 8000}}]}));
        (a, out)
    });
    assert!(wait_for(Duration::from_secs(3), || windows_titled("Nuchdesk status", app_pid).len() == 1), "popup not shown");
    let h = windows_titled("Nuchdesk status", app_pid)[0];
    std::thread::sleep(Duration::from_millis(400));
    let r0 = window_rect(h);
    let (sw, sh) = unsafe {
        use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXSCREEN, SM_CYSCREEN};
        (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN))
    };
    assert!(r0.2 > sw * 3 / 4 && r0.3 > sh * 3 / 4, "popup not in the bottom-right corner: {r0:?}");
    let k = (r0.2 - r0.0) as f32 / 330.0;
    let grip = (r0.0 + (120.0 * k) as i32, r0.1 + (22.0 * k) as i32);
    mouse::drag(grip, (grip.0 - 300, grip.1 - 200));
    std::thread::sleep(Duration::from_millis(600));
    let r1 = window_rect(h);
    assert!((r1.0 - (r0.0 - 300)).abs() < 12 && (r1.1 - (r0.1 - 200)).abs() < 12, "not moved: {r0:?} -> {r1:?}");
    mouse::click(r1.2 - (17.0 * k) as i32, r1.1 + (17.0 * k) as i32);
    assert!(wait_for(Duration::from_secs(1), || windows_titled("Nuchdesk status", app_pid).is_empty()), "× did not hide the popup");
    std::thread::sleep(Duration::from_millis(600));
    assert!(windows_titled("Nuchdesk status", app_pid).is_empty(), "popup came back in the same batch");
    let (mut a, out) = t.join().unwrap();
    assert!(out.starts_with("ok"), "closing or moving the popup stopped the AI: {out}");
    std::thread::sleep(Duration::from_millis(3500));
    let t = std::thread::spawn(move || a.call_text("act", json!({"steps": [{"wait": {"ms": 2000}}]})));
    assert!(wait_for(Duration::from_secs(2), || windows_titled("Nuchdesk status", app_pid).len() == 1), "next batch did not show the popup");
    let r2 = window_rect(windows_titled("Nuchdesk status", app_pid)[0]);
    assert!((r2.0 - r1.0).abs() < 12 && (r2.1 - r1.1).abs() < 12, "popup did not keep its place: {r1:?} -> {r2:?}");
    let _ = t.join();
}

/// "Always hide" on the popup keeps it away for good, and says so in the settings.
#[test]
#[ignore]
fn always_hide_keeps_the_popup_away() {
    use support::{mouse, window_rect, windows_titled};
    let inst = instance("never");
    let app = App::start(&inst);
    let pid = app.child.id();
    let mut a = Client::start_in(&inst, &[]);
    std::thread::sleep(Duration::from_millis(3000));
    let t = std::thread::spawn(move || {
        let out = a.call_text("act", json!({"steps": [{"wait": {"ms": 4000}}]}));
        (a, out)
    });
    assert!(wait_for(Duration::from_secs(3), || windows_titled("Nuchdesk status", pid).len() == 1), "popup not shown");
    std::thread::sleep(Duration::from_millis(500));
    let r = window_rect(windows_titled("Nuchdesk status", pid)[0]);
    let k = (r.2 - r.0) as f32 / 330.0;
    mouse::click(r.0 + (34.0 * k) as i32, r.3 - (18.0 * k) as i32);
    assert!(wait_for(Duration::from_secs(1), || windows_titled("Nuchdesk status", pid).is_empty()), "still shown");
    let (mut a, out) = t.join().unwrap();
    assert!(out.starts_with("ok"), "{out}");
    std::thread::sleep(Duration::from_millis(3500));
    let t = std::thread::spawn(move || a.call_text("act", json!({"steps": [{"wait": {"ms": 1500}}]})));
    std::thread::sleep(Duration::from_millis(1000));
    assert!(windows_titled("Nuchdesk status", pid).is_empty(), "came back in the next batch");
    let _ = t.join();
    let cfg = std::fs::read_to_string(support::skills_dir().join(format!("{inst}.toml"))).unwrap();
    assert!(cfg.contains("popup = false"), "{cfg}");
}

/// A config file the app cannot read is never overwritten with defaults from
/// the Settings page; the page says why.
#[test]
#[ignore]
fn unreadable_settings_not_overwritten() {
    let d = tempfile::tempdir().unwrap();
    let cfg = d.path().join("config.toml");
    let original = "enable_system = true\ndeny_apps = [\"KeePass.exe\"]\nallow_apps = \"notepad.exe\"\n";
    std::fs::write(&cfg, original).unwrap();
    let app = App::start_with(&instance("badcfg"), &["--app", "--config", cfg.to_str().unwrap()]);
    let mut c = Client::start(&[]);
    let pid = app.child.id();
    assert!(wait_for(Duration::from_secs(8), || !app_windows(&mut c, pid).is_empty()));
    let id = app_windows(&mut c, pid)[0].split(' ').next().unwrap().to_string();
    let el = |c: &mut Client, needle: &str| -> String {
        let word = needle.trim_start_matches("button ").trim_matches('"');
        let t = c.call_text("look", json!({"win": id, "find": word}));
        t.lines().find(|l| l.contains(needle)).and_then(|l| l.split(' ').next()).unwrap_or_else(|| panic!("{needle} not in:\n{t}")).to_string()
    };
    let gear = el(&mut c, "button \"Settings\"");
    c.call_text("act", json!({"win": id, "steps": [{"click": {"target": gear}}]}));
    std::thread::sleep(Duration::from_millis(500));
    let page = c.call_text("look", json!({"win": id}));
    assert!(page.contains("Could not read"), "no load error shown:\n{page}");
    let sw = el(&mut c, "Action log");
    c.call_text("act", json!({"win": id, "steps": [{"click": {"target": sw}}]}));
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(std::fs::read_to_string(&cfg).unwrap(), original);
}
