//! Watching the user do a task by hand, only between Record and Done in the
//! app. Hooks collect raw input; a worker names what was clicked, from the
//! window as it looked just before the click.

use super::{WinDesktop, input, windows_list};
use crate::core::format::{Line, TreeOpts, prune};
use crate::core::model::{Point, Rect, WinInfo};
use crate::core::policy::Policy;
use crate::core::record::{App, Event, Recorder, target_at};
use crate::core::steps::{Button, Step};
use crate::platform::Desktop;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

enum Raw {
    Down(Point, Button),
    Up(Point, Button, u64),
    Wheel(i32),
    Char(char),
    Key(String),
}

static TX: Mutex<Option<Sender<Raw>>> = Mutex::new(None);
/// Tests drive the mouse and keyboard with injected input.
static INJECTED_TOO: AtomicBool = AtomicBool::new(false);
static WHEEL: AtomicIsize = AtomicIsize::new(0);

/// How often to look at the window under the mouse, ready for a click.
const LOOK_EVERY: Duration = Duration::from_millis(150);
/// Mouse travel that makes a press a drag.
const DRAG_PX: i32 = 12;

fn send(r: Raw) {
    if let Some(tx) = TX.lock().unwrap().as_ref() {
        let _ = tx.send(r);
    }
}

unsafe extern "system" fn mouse_hook(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if code >= 0 {
        let i = unsafe { &*(lp.0 as *const MSLLHOOKSTRUCT) };
        if i.flags & LLMHF_INJECTED == 0 || INJECTED_TOO.load(Ordering::Relaxed) {
            let p = Point { x: i.pt.x, y: i.pt.y };
            match wp.0 as u32 {
                WM_LBUTTONDOWN => send(Raw::Down(p, Button::Left)),
                WM_RBUTTONDOWN => send(Raw::Down(p, Button::Right)),
                WM_MBUTTONDOWN => send(Raw::Down(p, Button::Middle)),
                WM_LBUTTONUP => send(Raw::Up(p, Button::Left, i.time as u64)),
                WM_RBUTTONUP => send(Raw::Up(p, Button::Right, i.time as u64)),
                WM_MBUTTONUP => send(Raw::Up(p, Button::Middle, i.time as u64)),
                WM_MOUSEWHEEL => {
                    // Touchpads send fractions of a notch.
                    let sum = WHEEL.load(Ordering::Relaxed) + (i.mouseData >> 16) as i16 as isize;
                    let n = sum / WHEEL_DELTA as isize;
                    WHEEL.store(sum - n * WHEEL_DELTA as isize, Ordering::Relaxed);
                    if n != 0 {
                        send(Raw::Wheel(n as i32));
                    }
                }
                _ => {}
            }
        }
    }
    unsafe { CallNextHookEx(None, code, wp, lp) }
}

unsafe extern "system" fn key_hook(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if code >= 0 && matches!(wp.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN) {
        let i = unsafe { &*(lp.0 as *const KBDLLHOOKSTRUCT) };
        if i.flags.0 & LLKHF_INJECTED.0 == 0 || INJECTED_TOO.load(Ordering::Relaxed) {
            if let Some(r) = key_of(i) {
                send(r);
            }
        }
    }
    unsafe { CallNextHookEx(None, code, wp, lp) }
}

/// A key press as text or as a combo; None for a bare modifier.
fn key_of(i: &KBDLLHOOKSTRUCT) -> Option<Raw> {
    let vk = VIRTUAL_KEY(i.vkCode as u16);
    let held = |k: VIRTUAL_KEY| unsafe { GetAsyncKeyState(k.0 as i32) } as u16 & 0x8000 != 0;
    let (ctrl, alt, shift) = (held(VK_CONTROL), held(VK_MENU), held(VK_SHIFT));
    let win = held(VK_LWIN) || held(VK_RWIN);
    if vk == VK_PACKET {
        return char::from_u32(i.scanCode).map(Raw::Char);
    }
    let name = match vk {
        VK_RETURN => "enter",
        VK_ESCAPE => "esc",
        VK_TAB => "tab",
        VK_BACK => "backspace",
        VK_DELETE => "delete",
        VK_INSERT => "insert",
        VK_HOME => "home",
        VK_END => "end",
        VK_PRIOR => "pageup",
        VK_NEXT => "pagedown",
        VK_UP => "up",
        VK_DOWN => "down",
        VK_LEFT => "left",
        VK_RIGHT => "right",
        VK_SPACE if ctrl || alt || win => "space",
        _ => "",
    };
    let mut name = name.to_string();
    if name.is_empty() && (VK_F1.0..=VK_F24.0).contains(&vk.0) {
        name = format!("f{}", vk.0 - VK_F1.0 + 1);
    }
    if name.is_empty() {
        let mut state = [0u8; 256];
        for (k, on) in [(VK_SHIFT, shift), (VK_CONTROL, ctrl), (VK_MENU, alt)] {
            state[k.0 as usize] = if on { 0x80 } else { 0 };
        }
        state[VK_CAPITAL.0 as usize] = unsafe { GetKeyState(VK_CAPITAL.0 as i32) } as u8 & 1;
        let mut buf = [0u16; 8];
        // Flag 4: leave the keyboard's own dead-key state alone.
        let n = unsafe {
            let layout = GetKeyboardLayout(GetWindowThreadProcessId(GetForegroundWindow(), None));
            ToUnicodeEx(vk.0 as u32, i.scanCode, &state, &mut buf, 4, Some(layout))
        };
        let c = (n > 0).then(|| char::decode_utf16(buf[..n as usize].iter().copied()).next()?.ok()).flatten();
        // Ctrl+Alt that yields a character is AltGr.
        if let Some(c) = c.filter(|c| !c.is_control() && !win && ctrl == alt) {
            return Some(Raw::Char(c));
        }
        if !(b'0' as u16..=b'9' as u16).contains(&vk.0) && !(b'A' as u16..=b'Z' as u16).contains(&vk.0) {
            return None;
        }
        name = (vk.0 as u8 as char).to_ascii_lowercase().to_string();
    }
    let mut out = String::new();
    for (on, m) in [(ctrl, "ctrl+"), (alt, "alt+"), (shift, "shift+"), (win, "win+")] {
        if on {
            out.push_str(m);
        }
    }
    Some(Raw::Key(out + &name))
}

/// The taskbar, Start, search and the desktop: how an app was reached does not
/// matter, the switch to it is recorded anyway.
fn is_shell(w: &WinInfo) -> bool {
    // Nor do clicks on Nuchdesk itself.
    if w.pid == std::process::id() {
        return true;
    }
    let mut buf = [0u16; 64];
    let n = unsafe { GetClassNameW(HWND(w.handle as *mut _), &mut buf) } as usize;
    let class = String::from_utf16_lossy(&buf[..n]);
    let exe = w.exe.to_lowercase();
    ["Shell_TrayWnd", "Shell_SecondaryTrayWnd", "Progman", "WorkerW", "XamlExplorerHostIslandWindow", "TaskListThumbnailWnd"].contains(&class.as_str())
        || ["searchhost.exe", "startmenuexperiencehost.exe", "shellexperiencehost.exe"].contains(&exe.as_str())
}

/// A window as it looked a moment ago.
struct Seen {
    handle: u64,
    rect: Rect,
    lines: Vec<Line>,
    at: Instant,
}

struct Worker {
    desk: WinDesktop,
    seen: Vec<Seen>,
    down: Option<(Point, Button, Option<(WinInfo, App)>)>,
    secret: Option<bool>,
    /// Screen recording, when asked for: what must not be in it, the pictures
    /// by step, and the window last worked in.
    hide: Option<Policy>,
    frames: Vec<(usize, Vec<u8>)>,
    last: Option<u64>,
}

/// Pictures kept per recording.
const MAX_FRAMES: usize = 60;
const FRAME_WIDTH: u32 = 800;
const FRAME_QUALITY: u8 = 50;

impl Worker {
    fn look(&mut self, w: &WinInfo) {
        let Ok(tree) = self.desk.tree(w.handle) else { return };
        let (lines, _) = prune(&tree, &TreeOpts { max: 5000, ..TreeOpts::default() });
        self.seen.retain(|s| s.handle != w.handle && s.at.elapsed() < Duration::from_secs(5));
        self.seen.push(Seen { handle: w.handle, rect: w.rect, lines, at: Instant::now() });
    }

    fn target(&mut self, w: &WinInfo, p: Point) -> crate::core::steps::Target {
        if !self.seen.iter().any(|s| s.handle == w.handle && s.rect == w.rect) {
            self.look(w);
        }
        let lines = self.seen.iter().find(|s| s.handle == w.handle).map_or(&[][..], |s| &s.lines);
        target_at(lines, p, w.rect)
    }

    fn app(&self, w: &WinInfo) -> App {
        App { exe: w.exe.clone(), open: self.desk.app_of(w.handle) }
    }

    /// A picture of the window, with blocked apps blacked out.
    fn picture(&self, handle: u64) -> Option<Vec<u8>> {
        let policy = self.hide.as_ref()?;
        let wins = self.desk.windows().ok()?;
        let w = wins.iter().find(|w| w.handle == handle).filter(|w| !policy.hidden(w))?;
        let black: Vec<Rect> = wins.iter().filter(|x| !x.minimized && policy.hidden(x)).filter_map(|x| x.rect.intersect(&w.rect)).collect();
        self.desk.capture(w.rect, &black, FRAME_WIDTH, FRAME_QUALITY).ok()
    }

    /// Record the window when `rec` got a new step.
    fn film(&mut self, rec: &Recorder, before: usize, handle: u64) {
        self.last = Some(handle);
        if rec.len() > before && self.frames.len() < MAX_FRAMES {
            if let Some(jpeg) = self.picture(handle) {
                self.frames.push((rec.len(), jpeg));
            }
        }
    }

    fn take(&mut self, r: Raw, rec: &mut Recorder) {
        match r {
            Raw::Down(p, b) => {
                self.secret = None;
                // Now, not on release: a click may close its window.
                let w = windows_list::window_at(p).filter(|w| !is_shell(w));
                self.down = Some((p, b, w.map(|w| (w.clone(), self.app(&w)))));
            }
            Raw::Up(p, b, at_ms) => {
                let Some((from, button, Some((w, app)))) = self.down.take() else { return };
                if button != b {
                    return;
                }
                let before = rec.len();
                if (p.x - from.x).abs().max((p.y - from.y).abs()) > DRAG_PX && b == Button::Left {
                    let place = |p: Point| crate::core::steps::Target::InWindow { wx: p.x - w.rect.x, wy: p.y - w.rect.y };
                    rec.push(&app, Event::Drag { from: place(from), to: place(p) });
                } else {
                    let target = self.target(&w, from);
                    rec.push(&app, Event::Click { target, button: b, at_ms });
                }
                self.film(rec, before, w.handle);
            }
            Raw::Wheel(n) => {
                if let Some(w) = windows_list::window_at(input::cursor()).filter(|w| !is_shell(w)) {
                    let before = rec.len();
                    rec.push(&self.app(&w), Event::Scroll(n));
                    self.film(rec, before, w.handle);
                }
            }
            Raw::Char(_) | Raw::Key(_) => {
                let Some(w) = windows_list::foreground().filter(|w| !is_shell(w)) else { return };
                let app = self.app(&w);
                let before = rec.len();
                match r {
                    Raw::Char(c) => {
                        let desk = &self.desk;
                        let secret = *self.secret.get_or_insert_with(|| desk.focus_is_password());
                        rec.push(&app, Event::Char { c, secret });
                    }
                    Raw::Key(k) => {
                        if k != "backspace" {
                            self.secret = None;
                        }
                        rec.push(&app, Event::Key(k));
                    }
                    _ => {}
                }
                self.film(rec, before, w.handle);
            }
        }
    }
}

/// What was recorded: the steps, and pictures of them by step number (0: the end).
pub type Taped = (Vec<Step>, Vec<(usize, Vec<u8>)>);

fn work(rx: Receiver<Raw>, count: Arc<AtomicUsize>, desk: WinDesktop, hide: Option<Policy>) -> Taped {
    let mut rec = Recorder::default();
    let mut w = Worker { desk, seen: vec![], down: None, secret: None, hide, frames: vec![], last: None };
    let mut looked = Instant::now() - LOOK_EVERY;
    loop {
        match rx.recv_timeout(LOOK_EVERY.saturating_sub(looked.elapsed())) {
            Ok(r) => {
                w.take(r, &mut rec);
                count.store(rec.len(), Ordering::Relaxed);
            }
            Err(RecvTimeoutError::Timeout) => {
                // Not while a button is down: the click must be named from before it.
                if w.down.is_none() {
                    if let Some(win) = windows_list::window_at(input::cursor()).filter(|x| !x.elevated && !is_shell(x)) {
                        w.look(&win);
                    }
                }
                looked = Instant::now();
            }
            Err(RecvTimeoutError::Disconnected) => {
                if let Some(end) = w.last.and_then(|h| w.picture(h)) {
                    w.frames.push((0, end));
                }
                return (rec.finish(), w.frames);
            }
        }
    }
}

/// A recording in progress. Dropping it discards it.
pub struct Recording {
    hooks: u32,
    worker: Option<std::thread::JoinHandle<Taped>>,
    count: Arc<AtomicUsize>,
}

impl Recording {
    pub fn start(injected_too: bool) -> anyhow::Result<Recording> {
        Recording::begin(injected_too, None)
    }

    /// Also keep a picture of each step, leaving out what `hide` blocks.
    pub fn with_pictures(injected_too: bool, hide: Policy) -> anyhow::Result<Recording> {
        Recording::begin(injected_too, Some(hide))
    }

    fn begin(injected_too: bool, hide: Option<Policy>) -> anyhow::Result<Recording> {
        INJECTED_TOO.store(injected_too, Ordering::Relaxed);
        let desk = WinDesktop::new()?;
        let (tx, rx) = channel();
        *TX.lock().unwrap() = Some(tx);
        let count = Arc::new(AtomicUsize::new(0));
        let c2 = count.clone();
        let worker = std::thread::Builder::new().name("record".into()).spawn(move || work(rx, c2, desk, hide))?;
        let id = Arc::new(AtomicU32::new(0));
        let (id2, (ok_tx, ok_rx)) = (id.clone(), channel());
        std::thread::Builder::new().name("record-hooks".into()).spawn(move || unsafe {
            let hooks = (SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_hook), None, 0), SetWindowsHookExW(WH_KEYBOARD_LL, Some(key_hook), None, 0));
            id2.store(GetCurrentThreadId(), Ordering::SeqCst);
            let _ = ok_tx.send(hooks.0.is_ok() && hooks.1.is_ok());
            let mut msg = MSG::default();
            while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                DispatchMessageW(&msg);
            }
            for h in [hooks.0, hooks.1].into_iter().flatten() {
                let _ = UnhookWindowsHookEx(h);
            }
        })?;
        let ok = ok_rx.recv().unwrap_or(false);
        let r = Recording { hooks: id.load(Ordering::SeqCst), worker: Some(worker), count };
        anyhow::ensure!(ok, "Windows did not allow watching the mouse and keyboard");
        Ok(r)
    }

    /// Steps so far.
    pub fn count(&self) -> usize {
        self.count.load(Ordering::Relaxed)
    }

    fn stop(&mut self) -> Taped {
        unsafe {
            let _ = PostThreadMessageW(self.hooks, WM_QUIT, WPARAM(0), LPARAM(0));
        }
        *TX.lock().unwrap() = None;
        self.worker.take().and_then(|w| w.join().ok()).unwrap_or_default()
    }

    pub fn finish(self) -> Vec<Step> {
        self.finish_taped().0
    }

    pub fn finish_taped(mut self) -> Taped {
        self.stop()
    }
}

impl Drop for Recording {
    fn drop(&mut self) {
        if self.worker.is_some() {
            self.stop();
        }
    }
}
