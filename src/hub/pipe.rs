//! The hub's named pipe. The app creates it; each MCP server connects as a client.
//!
//! I/O is polled (PeekNamedPipe) instead of blocking reads, because a pending
//! synchronous read on a pipe handle would block writes from other threads.

use super::proto::{ToApp, ToServer, decode, encode};
use std::fs::File;
use std::io::{Read, Write};
use std::os::windows::io::{AsRawHandle, FromRawHandle};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use windows::Win32::Foundation::{CloseHandle, HANDLE, HLOCAL, LocalFree};
use windows::Win32::Security::Authorization::{ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1};
use windows::Win32::Security::{GetTokenInformation, PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES, TOKEN_QUERY, TOKEN_USER, TokenUser};
use windows::Win32::Storage::FileSystem::{FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_DUPLEX};
use windows::Win32::System::Pipes::*;
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcess, OpenProcessToken, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW};
use windows::core::{PCWSTR, PWSTR};

const POLL: Duration = Duration::from_millis(20);

/// The current user's SID, e.g. S-1-5-21-...
pub fn user_sid() -> Option<String> {
    unsafe {
        let mut token = HANDLE::default();
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).ok()?;
        let mut len = 0u32;
        let _ = GetTokenInformation(token, TokenUser, None, 0, &mut len);
        let mut buf = vec![0u8; len as usize];
        let ok = GetTokenInformation(token, TokenUser, Some(buf.as_mut_ptr() as _), len, &mut len);
        let _ = CloseHandle(token);
        ok.ok()?;
        let user = &*(buf.as_ptr() as *const TOKEN_USER);
        let mut s = PWSTR::null();
        ConvertSidToStringSidW(user.User.Sid, &mut s).ok()?;
        let out = s.to_string().ok();
        let _ = LocalFree(Some(HLOCAL(s.0 as _)));
        out
    }
}

pub fn hub_pipe_name() -> String {
    super::scoped(&format!(r"\\.\pipe\Nuchdesk.Hub.{}", user_sid().unwrap_or_else(|| "user".into())))
}

/// Same file, ignoring case and `\\?\` prefixes.
pub fn same_exe(a: &Path, b: &Path) -> bool {
    let norm = |p: &Path| {
        let p = std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
        let s = p.to_string_lossy().to_lowercase();
        s.trim_start_matches(r"\\?\").to_string()
    };
    norm(a) == norm(b)
}

fn process_exe(pid: u32) -> Option<PathBuf> {
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len);
        let _ = CloseHandle(h);
        ok.ok()?;
        Some(PathBuf::from(String::from_utf16_lossy(&buf[..len as usize])))
    }
}

/// The exe of the process that created the pipe this client handle is connected to.
pub fn pipe_server_exe(f: &File) -> Option<PathBuf> {
    let mut pid = 0u32;
    unsafe { GetNamedPipeServerProcessId(HANDLE(f.as_raw_handle()), &mut pid).ok()? };
    process_exe(pid)
}

fn client_pid(f: &File) -> u32 {
    let mut pid = 0u32;
    let _ = unsafe { GetNamedPipeClientProcessId(HANDLE(f.as_raw_handle()), &mut pid) };
    pid
}

/// Bytes waiting to be read, or Err when the other side is gone.
fn available(f: &File) -> std::io::Result<usize> {
    let mut n = 0u32;
    unsafe { PeekNamedPipe(HANDLE(f.as_raw_handle()), None, 0, None, Some(&mut n), None) }
        .map_err(|e| std::io::Error::other(e.to_string()))?;
    Ok(n as usize)
}

/// Reads whatever complete lines are waiting, without blocking.
pub struct LineReader {
    buf: Vec<u8>,
}

impl LineReader {
    pub fn new() -> LineReader {
        LineReader { buf: Vec::new() }
    }

    pub fn poll(&mut self, mut f: &File) -> std::io::Result<Vec<String>> {
        let n = available(f)?;
        if n > 0 {
            let mut chunk = vec![0u8; n];
            let got = f.read(&mut chunk)?;
            self.buf.extend_from_slice(&chunk[..got]);
            if self.buf.len() > 1 << 20 {
                self.buf.clear(); // a peer flooding us without newlines
            }
        }
        let mut lines = Vec::new();
        while let Some(i) = self.buf.iter().position(|&b| b == b'\n') {
            let line: Vec<u8> = self.buf.drain(..=i).collect();
            lines.push(String::from_utf8_lossy(&line).into_owned());
        }
        Ok(lines)
    }
}

impl Default for LineReader {
    fn default() -> Self {
        Self::new()
    }
}

/// Each connection: (id, server pid, queue its own thread writes from).
type Conns = Arc<Mutex<Vec<(u64, u32, std::sync::mpsc::Sender<String>)>>>;

/// The app's "I am alive" stamp. Pongs are sent only while it is fresh, so
/// servers stop trusting an app whose window thread hangs even though its
/// pipe threads still run.
pub struct Liveness {
    start: std::time::Instant,
    last_ms: std::sync::atomic::AtomicU64,
}

/// How old the stamp may be before pings go unanswered.
pub const LIVE_FOR: Duration = Duration::from_millis(1000);

impl Liveness {
    pub fn new() -> Liveness {
        let l = Liveness { start: std::time::Instant::now(), last_ms: std::sync::atomic::AtomicU64::new(0) };
        l.beat();
        l
    }

    pub fn beat(&self) {
        self.last_ms.store(self.start.elapsed().as_millis() as u64, std::sync::atomic::Ordering::SeqCst);
    }

    pub fn fresh(&self) -> bool {
        let now = self.start.elapsed().as_millis() as u64;
        now.saturating_sub(self.last_ms.load(std::sync::atomic::Ordering::SeqCst)) < LIVE_FOR.as_millis() as u64
    }
}

impl Default for Liveness {
    fn default() -> Self {
        Self::new()
    }
}

pub struct HubServer {
    conns: Conns,
}

fn create_instance(wide: &[u16], first: bool) -> anyhow::Result<File> {
    unsafe {
        let sid = user_sid().ok_or_else(|| anyhow::anyhow!("no user SID"))?;
        let sddl: Vec<u16> = format!("D:P(A;;GA;;;{sid})").encode_utf16().chain([0]).collect();
        let mut sd = PSECURITY_DESCRIPTOR::default();
        ConvertStringSecurityDescriptorToSecurityDescriptorW(PCWSTR(sddl.as_ptr()), SDDL_REVISION_1, &mut sd, None)?;
        let sa = SECURITY_ATTRIBUTES { nLength: size_of::<SECURITY_ATTRIBUTES>() as u32, lpSecurityDescriptor: sd.0, bInheritHandle: false.into() };
        let mut mode = PIPE_ACCESS_DUPLEX;
        if first {
            mode |= FILE_FLAG_FIRST_PIPE_INSTANCE;
        }
        let h = CreateNamedPipeW(
            PCWSTR(wide.as_ptr()),
            mode,
            PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
            PIPE_UNLIMITED_INSTANCES,
            65536,
            65536,
            0,
            Some(&sa),
        );
        let _ = LocalFree(Some(HLOCAL(sd.0)));
        if h.is_invalid() {
            anyhow::bail!("cannot create the hub pipe: {}", windows::core::Error::from_thread());
        }
        Ok(File::from_raw_handle(h.0))
    }
}

impl HubServer {
    /// Serve the hub on `name`. `on_msg(pid, Some(msg))` for each message,
    /// `on_msg(pid, None)` when that server disconnects. Pings are answered here.
    pub fn start(name: &str, on_msg: impl Fn(u32, Option<ToApp>) + Send + Sync + 'static) -> anyhow::Result<HubServer> {
        Self::serve(name, None, on_msg)
    }

    /// Like `start`, but pings are answered only while `live` is fresh.
    pub fn start_watched(name: &str, live: Arc<Liveness>, on_msg: impl Fn(u32, Option<ToApp>) + Send + Sync + 'static) -> anyhow::Result<HubServer> {
        Self::serve(name, Some(live), on_msg)
    }

    fn serve(name: &str, live: Option<Arc<Liveness>>, on_msg: impl Fn(u32, Option<ToApp>) + Send + Sync + 'static) -> anyhow::Result<HubServer> {
        let wide: Vec<u16> = name.encode_utf16().chain([0]).collect();
        let first = create_instance(&wide, true)?;
        let conns: Conns = Arc::default();
        let on_msg = Arc::new(on_msg);
        let c2 = conns.clone();
        std::thread::Builder::new().name("hub-accept".into()).spawn(move || {
            let mut next = Some(first);
            let mut next_id = 0u64;
            loop {
                let pipe = match next.take() {
                    Some(p) => p,
                    None => match create_instance(&wide, false) {
                        Ok(p) => p,
                        Err(_) => {
                            std::thread::sleep(Duration::from_millis(500));
                            continue;
                        }
                    },
                };
                let h = HANDLE(pipe.as_raw_handle());
                let connected = match unsafe { ConnectNamedPipe(h, None) } {
                    Ok(()) => true,
                    Err(e) => e.code() == windows::Win32::Foundation::ERROR_PIPE_CONNECTED.to_hresult(),
                };
                if !connected {
                    continue;
                }
                let pid = client_pid(&pipe);
                next_id += 1;
                let id = next_id;
                let (tx, rx) = std::sync::mpsc::channel::<String>();
                c2.lock().unwrap().push((id, pid, tx));
                let (c3, on_msg, live) = (c2.clone(), on_msg.clone(), live.clone());
                let _ = std::thread::Builder::new().name("hub-conn".into()).spawn(move || {
                    let mut rd = LineReader::new();
                    'conn: loop {
                        // Writes happen here, never on the app's window thread.
                        while let Ok(line) = rx.try_recv() {
                            if (&pipe).write_all(line.as_bytes()).is_err() {
                                break 'conn;
                            }
                        }
                        match rd.poll(&pipe) {
                            Ok(lines) => {
                                for l in lines {
                                    match decode::<ToApp>(&l) {
                                        Some(ToApp::Ping) => {
                                            if live.as_ref().is_some_and(|l| !l.fresh()) {
                                                continue;
                                            }
                                            if (&pipe).write_all(encode(&ToServer::Pong).as_bytes()).is_err() {
                                                break 'conn;
                                            }
                                        }
                                        Some(m) => on_msg(pid, Some(m)),
                                        None => {}
                                    }
                                }
                            }
                            Err(_) => break,
                        }
                        std::thread::sleep(POLL);
                    }
                    c3.lock().unwrap().retain(|(i, _, _)| *i != id);
                    on_msg(pid, None);
                    unsafe {
                        let _ = DisconnectNamedPipe(HANDLE(pipe.as_raw_handle()));
                    }
                });
            }
        })?;
        Ok(HubServer { conns })
    }

    /// Queue a message for every server; never blocks.
    pub fn send_all(&self, m: &ToServer) {
        let line = encode(m);
        for (_, _, tx) in self.conns.lock().unwrap().iter() {
            let _ = tx.send(line.clone());
        }
    }

    pub fn connected(&self) -> usize {
        self.conns.lock().unwrap().len()
    }
}

/// Open the hub pipe as a client.
pub fn connect(name: &str) -> std::io::Result<File> {
    let f = std::fs::OpenOptions::new().read(true).write(true).open(name)?;
    Ok(f)
}
