//! The orange frame around every screen while the AI is in control.
//! Four thin click-through windows per monitor, kept out of screenshots.

use super::theme::ORANGE;
use super::windows_list;
use crate::core::model::Rect;
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Gdi::CreateSolidBrush;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, w};

const THICK: i32 = 4;

unsafe extern "system" fn border_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if msg == WM_NCHITTEST {
        return LRESULT(HTTRANSPARENT as isize);
    }
    unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
}

pub(crate) fn register(name: PCWSTR, proc_: WNDPROC, bg: COLORREF) {
    unsafe {
        let wc = WNDCLASSW {
            lpfnWndProc: proc_,
            hInstance: GetModuleHandleW(None).unwrap_or_default().into(),
            lpszClassName: name,
            hbrBackground: CreateSolidBrush(bg),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            ..Default::default()
        };
        RegisterClassW(&wc);
    }
}

/// A topmost tool window that never takes focus and never shows in screenshots.
pub(crate) fn create(class: PCWSTR, ex: WINDOW_EX_STYLE, r: Rect) -> Option<HWND> {
    unsafe {
        let h = CreateWindowExW(
            ex | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            class,
            w!("Nuchdesk"),
            WS_POPUP,
            r.x,
            r.y,
            r.w,
            r.h,
            None,
            None,
            GetModuleHandleW(None).ok().map(|m| m.into()),
            None,
        )
        .ok()?;
        let _ = SetWindowDisplayAffinity(h, WDA_EXCLUDEFROMCAPTURE);
        Some(h)
    }
}

pub struct Border {
    windows: Vec<HWND>,
    made_for: Vec<Rect>,
}

impl Border {
    pub fn new() -> Border {
        register(w!("NuchdeskBorder"), Some(border_proc), ORANGE);
        Border { windows: Vec::new(), made_for: Vec::new() }
    }

    pub fn show(&mut self, shown: bool) {
        if !shown {
            for h in &self.windows {
                unsafe {
                    let _ = ShowWindow(*h, SW_HIDE);
                }
            }
            return;
        }
        let screens: Vec<Rect> = windows_list::screens().unwrap_or_default().iter().map(|s| s.rect).collect();
        if screens != self.made_for {
            for h in self.windows.drain(..) {
                unsafe {
                    let _ = DestroyWindow(h);
                }
            }
            for m in &screens {
                for r in [
                    Rect { x: m.x, y: m.y, w: m.w, h: THICK },
                    Rect { x: m.x, y: m.y + m.h - THICK, w: m.w, h: THICK },
                    Rect { x: m.x, y: m.y, w: THICK, h: m.h },
                    Rect { x: m.x + m.w - THICK, y: m.y, w: THICK, h: m.h },
                ] {
                    if let Some(h) = create(w!("NuchdeskBorder"), WS_EX_LAYERED | WS_EX_TRANSPARENT, r) {
                        unsafe {
                            let _ = SetLayeredWindowAttributes(h, COLORREF(0), 255, LWA_ALPHA);
                        }
                        self.windows.push(h);
                    }
                }
            }
            self.made_for = screens;
        }
        for h in &self.windows {
            unsafe {
                let _ = ShowWindow(*h, SW_SHOWNOACTIVATE);
            }
        }
    }
}

impl Default for Border {
    fn default() -> Self {
        Self::new()
    }
}
