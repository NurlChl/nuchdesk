//! Shared helpers for integration tests.
#![allow(dead_code)]

use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

/// This test run's own skills, never the user's.
pub fn skills_dir() -> std::path::PathBuf {
    std::env::temp_dir().join(format!("nuchdesk-skills-{}", std::process::id()))
}

pub struct Client {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
    next_id: u64,
}

impl Client {
    /// Start a server in this test run's own Nuchdesk instance, so it never
    /// meets the user's Nuchdesk app or their own AI sessions.
    pub fn start(args: &[&str]) -> Client {
        Client::start_in(&format!("testrun-{}", std::process::id()), args)
    }

    /// Start a server inside Nuchdesk instance `instance` ("" = the default).
    pub fn start_in(instance: &str, args: &[&str]) -> Client {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_nuchdesk"));
        cmd.env("NUCHDESK_SKILLS", skills_dir());
        cmd.env("NUCHDESK_LOGS", skills_dir());
        cmd.env("NUCHDESK_TEST_OWN_WINDOWS", "1");
        if !instance.is_empty() {
            cmd.env("NUCHDESK_INSTANCE", instance);
        }
        // Unless the test says otherwise: never lock the user's input or stop
        // to ask while tests run.
        if !args.contains(&"--config") {
            let cfg = skills_dir().join("test-config.toml");
            std::fs::create_dir_all(skills_dir()).unwrap();
            std::fs::write(&cfg, "lock_input = false\nask_first = false\n").unwrap();
            cmd.arg("--config").arg(cfg);
        }
        let mut child = cmd
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("start nuchdesk");
        let stdin = child.stdin.take().unwrap();
        let stdout = BufReader::new(child.stdout.take().unwrap());
        let mut c = Client { child, stdin, stdout, next_id: 1 };
        c.request(
            "initialize",
            json!({
                "protocolVersion": "2025-06-18",
                "capabilities": {},
                "clientInfo": {"name": "test", "version": "0"}
            }),
        );
        c.send(json!({"jsonrpc": "2.0", "method": "notifications/initialized"}));
        c
    }

    fn send(&mut self, v: Value) {
        writeln!(self.stdin, "{v}").unwrap();
        self.stdin.flush().unwrap();
    }

    /// Process id of this nuchdesk server, to find its own popup.
    #[allow(dead_code)]
    pub fn pid(&self) -> u32 {
        self.child.id()
    }

    pub fn request(&mut self, method: &str, params: Value) -> Value {
        let id = self.next_id;
        self.next_id += 1;
        self.send(json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}));
        loop {
            let mut line = String::new();
            let n = self.stdout.read_line(&mut line).unwrap();
            assert!(n > 0, "server closed stdout");
            let v: Value = serde_json::from_str(&line).expect("stdout must be JSON-RPC only");
            if v.get("id") == Some(&json!(id)) {
                return v;
            }
        }
    }

    pub fn tool_names(&mut self) -> Vec<String> {
        let r = self.request("tools/list", json!({}));
        r["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["name"].as_str().unwrap().to_string())
            .collect()
    }

    /// Returns the concatenated text content of a tool call.
    pub fn call_text(&mut self, name: &str, args: Value) -> String {
        let r = self.request("tools/call", json!({"name": name, "arguments": args}));
        r["result"]["content"]
            .as_array()
            .unwrap_or_else(|| panic!("no content: {r}"))
            .iter()
            .filter_map(|c| c["text"].as_str())
            .collect::<Vec<_>>()
            .join("\n")
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        let _ = self.child.kill();
    }
}


/// Finds the `wN` id of the first window whose overview line contains `needle`.
pub fn win_id(overview: &str, needle: &str) -> Option<String> {
    overview
        .lines()
        .find(|l| l.starts_with('w') && l.contains(needle))
        .and_then(|l| l.split(' ').next())
        .map(str::to_string)
}

/// Visible top-level windows of `class` owned by process `pid`. Other Nuchdesk
/// instances (the user's own Claude sessions) may show popups at the same time.
pub fn windows_of_class(class: &str, pid: u32) -> Vec<windows::Win32::Foundation::HWND> {
    use windows::Win32::Foundation::{HWND, LPARAM, TRUE};
    use windows::Win32::UI::WindowsAndMessaging::{EnumWindows, GetClassNameW, GetWindowThreadProcessId, IsWindowVisible};
    use windows::core::BOOL;
    struct Ctx(String, u32, Vec<HWND>);
    unsafe extern "system" fn cb(h: HWND, lp: LPARAM) -> BOOL {
        let ctx = unsafe { &mut *(lp.0 as *mut Ctx) };
        let mut buf = [0u16; 64];
        let n = unsafe { GetClassNameW(h, &mut buf) } as usize;
        let mut owner = 0u32;
        unsafe { GetWindowThreadProcessId(h, Some(&mut owner)) };
        if owner == ctx.1 && String::from_utf16_lossy(&buf[..n]) == ctx.0 && unsafe { IsWindowVisible(h) }.as_bool() {
            ctx.2.push(h);
        }
        TRUE
    }
    let mut ctx = Ctx(class.to_string(), pid, Vec::new());
    unsafe {
        let _ = EnumWindows(Some(cb), LPARAM(&mut ctx as *mut _ as isize));
    }
    ctx.2
}

pub fn visible_windows_of_class(class: &str, pid: u32) -> usize {
    windows_of_class(class, pid).len()
}

/// Visible top-level windows titled `title` owned by process `pid`.
pub fn windows_titled(title: &str, pid: u32) -> Vec<windows::Win32::Foundation::HWND> {
    use windows::Win32::Foundation::{HWND, LPARAM, TRUE};
    use windows::Win32::UI::WindowsAndMessaging::{EnumWindows, GetWindowTextW, GetWindowThreadProcessId, IsWindowVisible};
    use windows::core::BOOL;
    struct Ctx(String, u32, Vec<HWND>);
    unsafe extern "system" fn cb(h: HWND, lp: LPARAM) -> BOOL {
        let ctx = unsafe { &mut *(lp.0 as *mut Ctx) };
        let mut buf = [0u16; 128];
        let n = unsafe { GetWindowTextW(h, &mut buf) } as usize;
        let mut owner = 0u32;
        unsafe { GetWindowThreadProcessId(h, Some(&mut owner)) };
        if owner == ctx.1 && String::from_utf16_lossy(&buf[..n]) == ctx.0 && unsafe { IsWindowVisible(h) }.as_bool() {
            ctx.2.push(h);
        }
        TRUE
    }
    let mut ctx = Ctx(title.to_string(), pid, Vec::new());
    unsafe {
        let _ = EnumWindows(Some(cb), LPARAM(&mut ctx as *mut _ as isize));
    }
    ctx.2
}

/// A test window from `examples/fixture.rs`, so live tests never touch the
/// user's own apps or files. Killed on drop.
pub struct Fixture {
    child: std::process::Child,
    /// Text that appears only in this fixture's window title.
    pub title: String,
}

impl Fixture {
    pub fn open() -> Fixture {
        let exe = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/debug/examples/fixture.exe");
        let child = std::process::Command::new(&exe)
            .spawn()
            .unwrap_or_else(|e| panic!("{}: {e} (run cargo build --examples)", exe.display()));
        std::thread::sleep(std::time::Duration::from_millis(800));
        let title = format!("Nuchdesk Fixture {}", child.id());
        Fixture { child, title }
    }

    pub fn pid(&self) -> u32 {
        self.child.id()
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = self.child.kill();
    }
}

/// Real (injected) mouse input from the test, in physical screen pixels.
pub mod mouse {
    use windows::Win32::UI::Input::KeyboardAndMouse::*;
    use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN};

    pub fn dpi_aware() {
        use windows::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext};
        unsafe {
            let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        }
    }

    fn send(flags: MOUSE_EVENT_FLAGS, x: i32, y: i32) {
        dpi_aware();
        let (vx, vy, vw, vh) = unsafe {
            (GetSystemMetrics(SM_XVIRTUALSCREEN), GetSystemMetrics(SM_YVIRTUALSCREEN), GetSystemMetrics(SM_CXVIRTUALSCREEN), GetSystemMetrics(SM_CYVIRTUALSCREEN))
        };
        let nx = ((x - vx) as i64 * 65535 / (vw - 1).max(1) as i64) as i32;
        let ny = ((y - vy) as i64 * 65535 / (vh - 1).max(1) as i64) as i32;
        let input = INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 {
                mi: MOUSEINPUT { dx: nx, dy: ny, dwFlags: flags | MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK, ..Default::default() },
            },
        };
        unsafe {
            SendInput(&[input], std::mem::size_of::<INPUT>() as i32);
        }
        std::thread::sleep(std::time::Duration::from_millis(30));
    }

    pub fn click(x: i32, y: i32) {
        send(MOUSE_EVENT_FLAGS(0), x, y);
        send(MOUSEEVENTF_LEFTDOWN, x, y);
        send(MOUSEEVENTF_LEFTUP, x, y);
    }

    pub fn drag(from: (i32, i32), to: (i32, i32)) {
        send(MOUSE_EVENT_FLAGS(0), from.0, from.1);
        send(MOUSEEVENTF_LEFTDOWN, from.0, from.1);
        for k in 1..=12 {
            let x = from.0 + (to.0 - from.0) * k / 12;
            let y = from.1 + (to.1 - from.1) * k / 12;
            send(MOUSE_EVENT_FLAGS(0), x, y);
        }
        send(MOUSEEVENTF_LEFTUP, to.0, to.1);
        std::thread::sleep(std::time::Duration::from_millis(150));
    }
}

/// Screen rectangle (left, top, right, bottom) of a window, in physical pixels.
pub fn window_rect(h: windows::Win32::Foundation::HWND) -> (i32, i32, i32, i32) {
    mouse::dpi_aware();
    let mut rc = windows::Win32::Foundation::RECT::default();
    unsafe {
        let _ = windows::Win32::UI::WindowsAndMessaging::GetWindowRect(h, &mut rc);
    }
    (rc.left, rc.top, rc.right, rc.bottom)
}
