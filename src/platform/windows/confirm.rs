//! "The AI wants to do something dangerous": a yes/no box only the user can
//! answer. While it is open every injected click and key is dropped.

use std::sync::atomic::{AtomicBool, Ordering};
use windows::Win32::Foundation::{CloseHandle, HANDLE, LPARAM, WPARAM};
use windows::Win32::System::Threading::{CreateEventW, CreateMutexW, OpenEventW, ReleaseMutex, SYNCHRONIZATION_SYNCHRONIZE, WaitForSingleObject};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::HSTRING;

/// Exists while any Nuchdesk has a question open. Windows removes it when the
/// last handle closes, so a crash cannot leave it behind.
const ASK_EVENT: &str = r"Local\Nuchdesk.Asking";

fn event_name() -> HSTRING {
    HSTRING::from(crate::hub::scoped(ASK_EVENT))
}

/// Read by the input hooks of every session.
pub fn asking() -> bool {
    match unsafe { OpenEventW(SYNCHRONIZATION_SYNCHRONIZE, false, &event_name()) } {
        Ok(h) => {
            let _ = unsafe { CloseHandle(h) };
            true
        }
        Err(_) => false,
    }
}
/// Nobody there to answer means no.
const ANSWER_WITHIN: std::time::Duration = std::time::Duration::from_secs(60);

/// Questions from several sessions wait their turn instead of piling up.
fn turn() -> Option<HANDLE> {
    let name = HSTRING::from(crate::hub::scoped(r"Local\Nuchdesk.AskTurn"));
    let m = unsafe { CreateMutexW(None, false, &name) }.ok()?;
    unsafe { WaitForSingleObject(m, ANSWER_WITHIN.as_millis() as u32 * 3) };
    Some(m)
}

pub fn ask(what: &str) -> bool {
    let turn = turn();
    let yes = show(what);
    if let Some(m) = turn {
        unsafe {
            let _ = ReleaseMutex(m);
            let _ = CloseHandle(m);
        }
    }
    yes
}

fn show(what: &str) -> bool {
    let indonesian = unsafe { windows::Win32::Globalization::GetUserDefaultUILanguage() } & 0x3ff == 0x21;
    let title = HSTRING::from(format!("Nuchdesk ({})", std::process::id()));
    let body = HSTRING::from(if indonesian {
        format!("AI ingin melakukan tindakan berisiko:\n\n{what}\n\nIzinkan? (Tidak dijawab dalam 60 detik = Tidak)")
    } else {
        format!("The AI wants to do something risky:\n\n{what}\n\nAllow it? (No answer within 60 seconds means No)")
    });
    let mark = unsafe { CreateEventW(None, true, false, &event_name()) };
    let open = std::sync::Arc::new(AtomicBool::new(true));
    let (still, name) = (open.clone(), title.clone());
    std::thread::spawn(move || {
        let start = std::time::Instant::now();
        while still.load(Ordering::SeqCst) {
            if start.elapsed() >= ANSWER_WITHIN {
                if let Ok(w) = unsafe { FindWindowW(windows::core::w!("#32770"), &name) } {
                    let _ = unsafe { PostMessageW(Some(w), WM_COMMAND, WPARAM(IDNO.0 as usize), LPARAM(0)) };
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
    });
    let answer = unsafe { MessageBoxW(None, &body, &title, MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2 | MB_TOPMOST | MB_SETFOREGROUND) };
    open.store(false, Ordering::SeqCst);
    if let Ok(h) = mark {
        let _ = unsafe { CloseHandle(h) };
    }
    answer == IDYES
}
