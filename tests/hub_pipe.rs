//! The named-pipe hub: a server (MCP side) trusts a hub only if the pipe's
//! owner runs the same exe and keeps answering pings.

use nuchdesk::core::control::{Control, Mode};
use nuchdesk::hub::link::HubLink;
use nuchdesk::hub::pipe::{HubServer, same_exe};
use nuchdesk::hub::proto::{ToApp, ToServer};
use std::path::Path;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

static N: AtomicU32 = AtomicU32::new(0);

fn pipe_name() -> String {
    format!(r"\\.\pipe\Nuchdesk.Test.{}.{}", std::process::id(), N.fetch_add(1, Ordering::SeqCst))
}

fn wait_until(limit_ms: u64, f: impl Fn() -> bool) -> bool {
    let t = Instant::now();
    while t.elapsed() < Duration::from_millis(limit_ms) {
        if f() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    f()
}

#[test]
fn link_trusts_real_hub_and_relays() {
    let name = pipe_name();
    let got: Arc<Mutex<Vec<ToApp>>> = Arc::default();
    let g2 = got.clone();
    let hub = HubServer::start(&name, move |_pid, m| {
        if let Some(m) = m {
            g2.lock().unwrap().push(m);
        }
    })
    .unwrap();
    let ctl = Control::new();
    let link = HubLink::spawn(name, ctl.clone(), Arc::new(Mutex::new("claude-code".into())));
    assert!(wait_until(3000, || link.trusted()), "never trusted");
    assert!(wait_until(1000, || got.lock().unwrap().iter().any(|m| matches!(m, ToApp::Hello { client, .. } if client == "claude-code"))));

    ctl.begin().unwrap();
    ctl.set_step("x".into());
    assert!(wait_until(1000, || got
        .lock()
        .unwrap()
        .iter()
        .any(|m| matches!(m, ToApp::State { mode, step, .. } if mode == "working" && step == "x"))));

    hub.send_all(&ToServer::Stop);
    assert!(wait_until(1000, || ctl.mode() == Mode::Stopped));
    hub.send_all(&ToServer::Popup { visible: true, x: 1, y: 2, w: 3, h: 4 });
    assert!(wait_until(1000, || link.app_popup().is_some()));
}

/// A pipe owned by our own exe that never answers pings is not trusted.
#[test]
fn stale_heartbeat_untrusts() {
    use windows::Win32::Storage::FileSystem::PIPE_ACCESS_DUPLEX;
    use windows::Win32::System::Pipes::*;
    let name = pipe_name();
    let wide: Vec<u16> = name.encode_utf16().chain([0]).collect();
    let n2 = wide.clone();
    std::thread::spawn(move || unsafe {
        let h = CreateNamedPipeW(windows::core::PCWSTR(n2.as_ptr()), PIPE_ACCESS_DUPLEX, PIPE_TYPE_BYTE | PIPE_WAIT, 1, 4096, 4096, 0, None);
        let _ = ConnectNamedPipe(h, None);
        std::thread::sleep(Duration::from_secs(10));
    });
    std::thread::sleep(Duration::from_millis(200));
    let link = HubLink::spawn(name, Control::new(), Arc::new(Mutex::new(String::new())));
    let t = Instant::now();
    while t.elapsed() < Duration::from_secs(3) {
        assert!(!link.trusted(), "trusted a hub that never pongs");
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[test]
fn same_exe_ignores_case() {
    assert!(same_exe(Path::new(r"C:\A\b.exe"), Path::new(r"c:\a\B.EXE")));
    assert!(!same_exe(Path::new(r"C:\A\b.exe"), Path::new(r"C:\A\c.exe")));
}

#[test]
fn send_never_blocks() {
    let link = HubLink::spawn(pipe_name(), Control::new(), Arc::new(Mutex::new(String::new())));
    let t = Instant::now();
    for _ in 0..10_000 {
        link.send(ToApp::Ping);
    }
    assert!(t.elapsed() < Duration::from_millis(200), "{:?}", t.elapsed());
}

/// A pipe created by another program (powershell here) is never trusted, even
/// if it answers pings: it could be pretending to be the app to hide the border.
#[test]
fn foreign_pipe_owner_untrusted() {
    let name = pipe_name();
    let short = name.trim_start_matches(r"\\.\pipe\").to_string();
    let script = format!(
        "$p = New-Object System.IO.Pipes.NamedPipeServerStream('{short}', 'InOut', 1, 'Byte', 'None', 65536, 65536); $p.WaitForConnection(); \
         $r = New-Object System.IO.StreamReader($p); $w = New-Object System.IO.StreamWriter($p); $w.AutoFlush = $true; \
         while ($true) {{ $l = $r.ReadLine(); if ($l -eq $null) {{ break }}; $w.WriteLine('{{\"t\":\"pong\"}}') }}"
    );
    // -EncodedCommand: PowerShell 5.1 would strip the JSON's quotes from -Command.
    use base64::Engine;
    let utf16: Vec<u8> = script.encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
    let encoded = base64::engine::general_purpose::STANDARD.encode(utf16);
    let mut child = std::process::Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-EncodedCommand", &encoded])
        .spawn()
        .unwrap();
    std::thread::sleep(Duration::from_millis(6000)); // powershell starts and creates the pipe
    let link = HubLink::spawn(name, Control::new(), Arc::new(Mutex::new(String::new())));
    let t = Instant::now();
    while t.elapsed() < Duration::from_secs(4) {
        assert!(!link.trusted(), "trusted a pipe owned by powershell");
        std::thread::sleep(Duration::from_millis(50));
    }
    let _ = child.kill();
}

/// The app's pipe threads keep running when its window thread hangs; then
/// the servers must stop trusting it (and show their own popup).
#[test]
fn frozen_hub_ui_untrusts() {
    use nuchdesk::hub::pipe::Liveness;
    let name = pipe_name();
    let live = Arc::new(Liveness::new());
    let _hub = HubServer::start_watched(&name, live.clone(), |_, _| {}).unwrap();
    let beating = Arc::new(std::sync::atomic::AtomicBool::new(true));
    {
        let (live, beating) = (live.clone(), beating.clone());
        std::thread::spawn(move || {
            while beating.load(std::sync::atomic::Ordering::SeqCst) {
                live.beat();
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
        });
    }
    let link = HubLink::spawn(name, Control::new(), Arc::new(Mutex::new("x".into())));
    assert!(wait_until(3000, || link.trusted()), "never trusted while the UI beats");
    beating.store(false, std::sync::atomic::Ordering::SeqCst);
    assert!(wait_until(4000, || !link.trusted()), "still trusted after the UI froze");
}
