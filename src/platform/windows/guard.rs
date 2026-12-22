//! The user's side: an emergency hotkey and noticing real mouse or keyboard
//! use while the AI works. Runs on its own thread with a message loop, which
//! also hosts the popup.
//!
//! Several Nuchdesk instances can run at once (Claude Desktop starts its own,
//! Claude Code another). Each one watches the hotkey through its own keyboard
//! hook, and Stop and Pause are shared through named events, so stopping or
//! pausing any instance does the same to all.

use crate::core::control::{Control, FlagSync, Mode, SyncAction};
use crate::hub::link::HubLink;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU8, Ordering};
use std::sync::{Arc, OnceLock};
use windows::Win32::Foundation::{HANDLE, LPARAM, LRESULT, WAIT_OBJECT_0, WPARAM};
use windows::Win32::System::Threading::{CreateEventW, ResetEvent, SetEvent, WaitForSingleObject};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_BACK, VK_CONTROL, VK_MENU, VK_SHIFT};
use windows::Win32::UI::WindowsAndMessaging::*;

static CTL: OnceLock<Arc<Control>> = OnceLock::new();
/// The app hub, when this is an MCP server.
static LINK: OnceLock<Arc<HubLink>> = OnceLock::new();
static LAST_X: AtomicI32 = AtomicI32::new(i32::MIN);
static LAST_Y: AtomicI32 = AtomicI32::new(i32::MIN);
/// Physical mouse travel (pixels) since the batch started.
static TRAVEL: AtomicI32 = AtomicI32::new(0);

/// Set while any Nuchdesk instance in this Windows session is stopped.
pub const SHARED_STOP_EVENT: &str = r"Local\Nuchdesk.Stop";
/// Set while the user has paused Nuchdesk (in any instance or in the app).
pub const SHARED_PAUSE_EVENT: &str = r"Local\Nuchdesk.Pause";

/// Open (or create) one of the shared manual-reset events.
pub fn shared_event(base: &str) -> Option<HANDLE> {
    let name = windows::core::HSTRING::from(crate::hub::scoped(base));
    unsafe { CreateEventW(None, true, false, &name).ok() }
}
/// Small touchpad jitter is not the user taking over.
const MOVE_THRESHOLD: i32 = 10;

pub const HOTKEY_TEXT: &str = "Ctrl+Alt+Shift+Backspace";

/// Set when the user wants their mouse and keyboard ignored while the AI works.
pub static LOCK_INPUT: AtomicBool = AtomicBool::new(false);
/// Ctrl (1), Alt (2) and Shift (4) as seen by the hook: Windows does not record
/// keys the lock swallows.
static MODS: AtomicU8 = AtomicU8::new(0);

fn locked() -> bool {
    LOCK_INPUT.load(Ordering::Relaxed) && CTL.get().is_some_and(|c| c.locks_input())
}

fn working() -> Option<&'static Arc<Control>> {
    CTL.get().filter(|c| c.mode() == Mode::Working)
}

unsafe extern "system" fn mouse_hook(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if code >= 0 {
        let info = unsafe { &*(lp.0 as *const MSLLHOOKSTRUCT) };
        let injected = info.flags & LLMHF_INJECTED != 0;
        let up = matches!(wp.0 as u32, WM_LBUTTONUP | WM_RBUTTONUP | WM_MBUTTONUP | WM_XBUTTONUP);
        // Releases pass, so no button stays stuck down. A question is for the
        // user alone: nothing injected may answer it.
        let asking = super::confirm::asking();
        if !up && if asking { injected } else { info.dwExtraInfo != super::input::TAG && locked() } {
            return LRESULT(1);
        }
        let (x, y) = (info.pt.x, info.pt.y);
        let (px, py) = (LAST_X.swap(x, Ordering::Relaxed), LAST_Y.swap(y, Ordering::Relaxed));
        match working() {
            None => TRAVEL.store(0, Ordering::Relaxed),
            // Moving to and clicking the popup's buttons is not taking over.
            Some(_) if super::overlay::on_popup(x, y) || on_app_popup(x, y) => {}
            Some(ctl) if !injected => {
                if wp.0 as u32 == WM_MOUSEMOVE {
                    if px != i32::MIN {
                        let d = (x - px).abs() + (y - py).abs();
                        if TRAVEL.fetch_add(d, Ordering::Relaxed) + d > MOVE_THRESHOLD {
                            ctl.note_user_input();
                        }
                    }
                } else {
                    ctl.note_user_input();
                }
            }
            Some(_) => {}
        }
    }
    unsafe { CallNextHookEx(None, code, wp, lp) }
}

unsafe extern "system" fn key_hook(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if code >= 0 {
        let info = unsafe { &*(lp.0 as *const KBDLLHOOKSTRUCT) };
        let down = matches!(wp.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
        let ours = info.dwExtraInfo == super::input::TAG;
        let modifier = match info.vkCode {
            0x11 | 0xA2 | 0xA3 => 1,
            0x12 | 0xA4 | 0xA5 => 2,
            0x10 | 0xA0 | 0xA1 => 4,
            _ => 0,
        };
        if modifier != 0 && !ours {
            if down {
                MODS.fetch_or(modifier, Ordering::Relaxed);
            } else {
                MODS.fetch_and(!modifier, Ordering::Relaxed);
            }
        }
        if down && (MODS.load(Ordering::Relaxed) == 7 || hotkey_modifiers_held()) {
            if let Some(ctl) = CTL.get() {
                if info.vkCode == VK_BACK.0 as u32 {
                    ctl.stop();
                } else if info.vkCode == 'P' as u32 {
                    // Pause frees the mouse and keyboard; the same keys resume.
                    if ctl.held() { ctl.unhold() } else { ctl.pause() }
                }
            }
        }
        // Releases pass, so no key stays stuck down.
        let asking = super::confirm::asking();
        if down && if asking { info.flags.0 & LLKHF_INJECTED.0 != 0 } else { !ours && locked() } {
            return LRESULT(1);
        }
        if info.flags.0 & LLKHF_INJECTED.0 == 0 {
            if let Some(ctl) = working() {
                ctl.note_user_input();
            }
        }
    }
    unsafe { CallNextHookEx(None, code, wp, lp) }
}

fn on_app_popup(x: i32, y: i32) -> bool {
    LINK.get().and_then(|l| l.app_popup()).is_some_and(|r| x >= r.x && y >= r.y && x < r.x + r.w && y < r.y + r.h)
}

fn hotkey_modifiers_held() -> bool {
    let held = |vk: windows::Win32::UI::Input::KeyboardAndMouse::VIRTUAL_KEY| unsafe { GetAsyncKeyState(vk.0 as i32) } as u16 & 0x8000 != 0;
    held(VK_CONTROL) && held(VK_MENU) && held(VK_SHIFT)
}

fn apply_shared(ev: HANDLE, sync: &mut FlagSync, local: bool, set_local: impl Fn(bool)) {
    let shared = unsafe { WaitForSingleObject(ev, 0) } == WAIT_OBJECT_0;
    match sync.step(local, shared) {
        SyncAction::None => {}
        SyncAction::SetShared(true) => unsafe {
            let _ = SetEvent(ev);
        },
        SyncAction::SetShared(false) => unsafe {
            let _ = ResetEvent(ev);
        },
        SyncAction::SetLocal(v) => set_local(v),
    }
}

/// Keep this instance's Stop and Pause in step with the shared events.
fn sync_shared(ctl: &Control, stop: Option<HANDLE>, pause: Option<HANDLE>, s: &mut (FlagSync, FlagSync)) {
    if let Some(ev) = stop {
        apply_shared(ev, &mut s.0, ctl.mode() == Mode::Stopped, |v| if v { ctl.stop() } else { ctl.resume() });
    }
    if let Some(ev) = pause {
        apply_shared(ev, &mut s.1, ctl.held(), |v| if v { ctl.pause() } else { ctl.unhold() });
    }
}

/// Start the guard thread: hotkey, input hooks and, with `overlay`, the popup
/// and border. With a `link`, the popup and border step aside while the app
/// (a trusted hub) shows them for every server.
pub fn spawn(ctl: Arc<Control>, overlay: bool, link: Option<Arc<HubLink>>) -> std::thread::JoinHandle<()> {
    let _ = CTL.set(ctl.clone());
    if let Some(l) = &link {
        let _ = LINK.set(l.clone());
    }
    std::thread::Builder::new()
        .name("guard".into())
        .spawn(move || unsafe {
            let stop_ev = shared_event(SHARED_STOP_EVENT);
            let pause_ev = shared_event(SHARED_PAUSE_EVENT);
            if stop_ev.is_none() || pause_ev.is_none() {
                eprintln!("nuchdesk: Stop/Pause is not shared with other Nuchdesk instances");
            }
            let mut sync = (FlagSync::new(), FlagSync::new());
            let mh = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_hook), None, 0);
            let kh = SetWindowsHookExW(WH_KEYBOARD_LL, Some(key_hook), None, 0);
            if mh.is_err() || kh.is_err() {
                eprintln!("nuchdesk: input hooks unavailable; {HOTKEY_TEXT} and user takeover will not work");
            }
            let mut overlay = overlay.then(|| super::overlay::Overlay::new(ctl.clone()));
            let timer = SetTimer(None, 0, 100, None);
            let mut msg = MSG::default();
            while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                if msg.message == WM_TIMER && msg.hwnd.0.is_null() && msg.wParam.0 == timer {
                    sync_shared(&ctl, stop_ev, pause_ev, &mut sync);
                    if let Some(o) = overlay.as_mut() {
                        o.tick(link.as_ref().is_some_and(|l| l.trusted()));
                    }
                }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        })
        .expect("start guard thread")
}
