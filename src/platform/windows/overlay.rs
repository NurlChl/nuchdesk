//! The small status popup (Pause / Resume / Stop) and the orange screen border
//! shown while the AI is in control. Lives on the guard thread. This is the
//! MCP server's own copy, used whenever the Nuchdesk app is not running; it
//! follows the app's clean look and the Windows light/dark setting.

use super::border::{Border, create, register};
use super::theme::{self, ORANGE, Palette};
use super::windows_list;
use crate::core::control::{Control, Mode, Status};
use crate::core::model::Rect;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{CloseHandle, COLORREF, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::System::Threading::CreateEventW;
use windows::Win32::Graphics::Dwm::{DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DwmSetWindowAttribute};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, w};

static CTL: OnceLock<Arc<Control>> = OnceLock::new();
static SCALE: AtomicI32 = AtomicI32::new(100);
static LIGHT: AtomicBool = AtomicBool::new(true);

/// Where the popup is on screen, so the input guard can ignore clicks on it.
static POPUP_VISIBLE: AtomicBool = AtomicBool::new(false);
static POPUP: [AtomicI32; 4] = [AtomicI32::new(0), AtomicI32::new(0), AtomicI32::new(0), AtomicI32::new(0)];

/// Set by × until the next batch or state change.
static DISMISSED: AtomicBool = AtomicBool::new(false);
/// True while the user drags the popup: the mouse is theirs, not a takeover.
static DRAGGING: AtomicBool = AtomicBool::new(false);
/// Where the user dragged the popup (top-left), if they did.
static USER_SET: AtomicBool = AtomicBool::new(false);
static USER_X: AtomicI32 = AtomicI32::new(0);
static USER_Y: AtomicI32 = AtomicI32::new(0);

pub const POPUP_W: i32 = 330;
pub const POPUP_H: i32 = 76;
const HIDE_AFTER: Duration = Duration::from_secs(3);
const THEME_EVERY: Duration = Duration::from_secs(2);
const POPUP_OWNER: &str = r"Local\Nuchdesk.PopupOwner";

/// The user chose never to see the popup; the border stays.
pub static ALWAYS_HIDDEN: AtomicBool = AtomicBool::new(false);

/// True when a screen point is on the visible popup.
pub fn on_popup(x: i32, y: i32) -> bool {
    DRAGGING.load(Ordering::Relaxed)
        || POPUP_VISIBLE.load(Ordering::Relaxed)
        && x >= POPUP[0].load(Ordering::Relaxed)
        && y >= POPUP[1].load(Ordering::Relaxed)
        && x < POPUP[2].load(Ordering::Relaxed)
        && y < POPUP[3].load(Ordering::Relaxed)
}

fn s(v: i32) -> i32 {
    v * SCALE.load(Ordering::Relaxed) / 100
}

#[derive(Clone, Copy, PartialEq)]
enum Btn {
    PauseResume,
    Stop,
}

/// Buttons for a mode: (button, label, primary?, rect in client coordinates).
/// Pills on the bottom row, right-aligned: [secondary] [primary].
fn buttons(mode: Mode) -> Vec<(Btn, &'static str, bool, RECT)> {
    let (w, h) = (s(POPUP_W), s(POPUP_H));
    let (bw, bh, gap, pad) = (s(72), s(26), s(8), s(12));
    let top = h - pad - bh;
    let right = RECT { left: w - pad - bw, top, right: w - pad, bottom: top + bh };
    let left = RECT { left: right.left - gap - bw, top, right: right.left - gap, bottom: top + bh };
    match mode {
        Mode::Working => vec![(Btn::PauseResume, "Pause", false, left), (Btn::Stop, "Stop", true, right)],
        Mode::Paused => vec![(Btn::PauseResume, "Resume", false, left), (Btn::Stop, "Stop", true, right)],
        Mode::Stopped => vec![(Btn::PauseResume, "Resume", true, right)],
        Mode::Idle => vec![],
    }
}

/// × in the top-right corner: 22 px, 6 px from the edges.
fn close_rect() -> RECT {
    let w = s(POPUP_W);
    RECT { left: w - s(28), top: s(6), right: w - s(6), bottom: s(28) }
}

fn inside(r: &RECT, x: i32, y: i32) -> bool {
    x >= r.left && x < r.right && y >= r.top && y < r.bottom
}

fn title(st: &Status) -> String {
    match st.mode {
        Mode::Working => st.step.clone(),
        Mode::Paused => format!("Paused: {}", st.step),
        Mode::Stopped => "Stopped".into(),
        Mode::Idle => "Done".into(),
    }
}

fn subtitle(st: &Status) -> String {
    match st.mode {
        Mode::Stopped => "Press Resume to let the AI continue".into(),
        Mode::Idle => String::new(),
        _ => format!("{}+Backspace stops", "Ctrl+Alt+Shift"),
    }
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

fn font(px: i32, weight: i32) -> HFONT {
    unsafe {
        let f = CreateFontW(-s(px), 0, 0, 0, weight, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, CLEARTYPE_QUALITY, 0, w!("Segoe UI Variable Text"));
        if f.is_invalid() {
            CreateFontW(-s(px), 0, 0, 0, weight, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, CLEARTYPE_QUALITY, 0, w!("Segoe UI"))
        } else {
            f
        }
    }
}

unsafe fn text(dc: HDC, s: &str, mut r: RECT, color: COLORREF, flags: DRAW_TEXT_FORMAT) {
    if s.is_empty() || r.right <= r.left {
        return;
    }
    unsafe {
        SetTextColor(dc, color);
        let mut t = wide(s);
        DrawTextW(dc, &mut t, &mut r, flags | DT_NOPREFIX | DT_SINGLELINE | DT_VCENTER);
    }
}

unsafe fn pill(dc: HDC, r: RECT, fill: COLORREF, edge: COLORREF) {
    unsafe {
        let b = CreateSolidBrush(fill);
        let p = CreatePen(PS_SOLID, 1, edge);
        let ob = SelectObject(dc, b.into());
        let op = SelectObject(dc, p.into());
        let h = r.bottom - r.top;
        let _ = RoundRect(dc, r.left, r.top, r.right, r.bottom, h, h);
        SelectObject(dc, ob);
        SelectObject(dc, op);
        let _ = DeleteObject(b.into());
        let _ = DeleteObject(p.into());
    }
}

unsafe fn paint(hwnd: HWND) {
    let Some(ctl) = CTL.get() else { return };
    let st = ctl.status();
    let pal: Palette = theme::palette(LIGHT.load(Ordering::Relaxed));
    unsafe {
        let mut ps = PAINTSTRUCT::default();
        let dc = BeginPaint(hwnd, &mut ps);
        let mut rc = RECT::default();
        let _ = GetClientRect(hwnd, &mut rc);
        let bg = CreateSolidBrush(pal.bg);
        FillRect(dc, &rc, bg);
        let _ = DeleteObject(bg.into());
        SetBkMode(dc, TRANSPARENT);
        let pad = s(14);

        // Row 1: live dot, what is happening, "i of n".
        let bold = font(13, FW_SEMIBOLD.0 as i32);
        let old_font = SelectObject(dc, bold.into());
        let mut left = pad;
        if st.mode == Mode::Working {
            let d = s(8);
            let cy = s(12) + s(10);
            pill(dc, RECT { left, top: cy - d / 2, right: left + d, bottom: cy + d / 2 }, ORANGE, ORANGE);
            left += d + s(8);
        }
        let row1 = RECT { left, top: s(12), right: rc.right - pad - s(84), bottom: s(32) };
        text(dc, &title(&st), row1, pal.text, DT_END_ELLIPSIS);
        let body = font(12, FW_NORMAL.0 as i32);
        SelectObject(dc, body.into());
        if st.n > 0 && matches!(st.mode, Mode::Working | Mode::Paused) {
            let r = RECT { left: rc.right - pad - s(84), top: s(12), right: rc.right - pad - s(24), bottom: s(32) };
            text(dc, &format!("{} of {}", st.i, st.n), r, pal.muted, DT_RIGHT);
        }

        // Row 2: hint on the left, pills on the right.
        let btns = buttons(st.mode);
        let first_btn = btns.iter().map(|b| b.3.left).min().unwrap_or(rc.right - pad);
        let hint = RECT { left: pad, top: rc.bottom - s(12) - s(26), right: first_btn - s(8), bottom: rc.bottom - s(12) };
        text(dc, &subtitle(&st), hint, pal.muted, DT_END_ELLIPSIS);
        for (_, label, primary, r) in btns {
            if primary {
                pill(dc, r, pal.primary_bg, pal.primary_bg);
                text(dc, label, r, pal.primary_fg, DT_CENTER);
            } else {
                pill(dc, r, pal.bg, pal.secondary_border);
                text(dc, label, r, pal.text, DT_CENTER);
            }
        }
        // ×
        let x = close_rect();
        let (cx, cy, a) = ((x.left + x.right) / 2, (x.top + x.bottom) / 2, s(5));
        let pen = CreatePen(PS_SOLID, (s(3) / 2).max(1), pal.muted);
        let old_pen = SelectObject(dc, pen.into());
        let _ = MoveToEx(dc, cx - a, cy - a, None);
        let _ = LineTo(dc, cx + a + 1, cy + a + 1);
        let _ = MoveToEx(dc, cx + a, cy - a, None);
        let _ = LineTo(dc, cx - a - 1, cy + a + 1);
        SelectObject(dc, old_pen);
        let _ = DeleteObject(pen.into());
        SelectObject(dc, old_font);
        let _ = DeleteObject(bold.into());
        let _ = DeleteObject(body.into());
        let _ = EndPaint(hwnd, &ps);
    }
}

unsafe extern "system" fn popup_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_PAINT => {
            unsafe { paint(hwnd) };
            LRESULT(0)
        }
        WM_ERASEBKGND => LRESULT(1),
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        // Buttons and × are clicks; anywhere else drags the popup.
        WM_NCHITTEST => {
            let (sx, sy) = ((lp.0 & 0xFFFF) as i16 as i32, ((lp.0 >> 16) & 0xFFFF) as i16 as i32);
            let mut p = windows::Win32::Foundation::POINT { x: sx, y: sy };
            unsafe {
                let _ = windows::Win32::Graphics::Gdi::ScreenToClient(hwnd, &mut p);
            }
            let mode = CTL.get().map(|c| c.mode()).unwrap_or(Mode::Idle);
            let on_button = inside(&close_rect(), p.x, p.y) || buttons(mode).iter().any(|b| inside(&b.3, p.x, p.y));
            LRESULT(if on_button { HTCLIENT } else { HTCAPTION } as isize)
        }
        WM_ENTERSIZEMOVE => {
            DRAGGING.store(true, Ordering::Relaxed);
            LRESULT(0)
        }
        WM_EXITSIZEMOVE => {
            let mut r = RECT::default();
            unsafe {
                let _ = GetWindowRect(hwnd, &mut r);
            }
            USER_X.store(r.left, Ordering::Relaxed);
            USER_Y.store(r.top, Ordering::Relaxed);
            USER_SET.store(true, Ordering::Relaxed);
            for (a, v) in POPUP.iter().zip([r.left, r.top, r.right, r.bottom]) {
                a.store(v, Ordering::Relaxed);
            }
            DRAGGING.store(false, Ordering::Relaxed);
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let (x, y) = ((lp.0 & 0xFFFF) as i16 as i32, ((lp.0 >> 16) & 0xFFFF) as i16 as i32);
            if inside(&close_rect(), x, y) {
                DISMISSED.store(true, Ordering::Relaxed);
                POPUP_VISIBLE.store(false, Ordering::Relaxed);
                unsafe {
                    let _ = ShowWindow(hwnd, SW_HIDE);
                }
                return LRESULT(0);
            }
            if let Some(ctl) = CTL.get() {
                let mode = ctl.mode();
                for (b, _, _, r) in buttons(mode) {
                    if inside(&r, x, y) {
                        match (b, mode) {
                            (Btn::Stop, _) => ctl.stop(),
                            (Btn::PauseResume, Mode::Working) => ctl.pause(),
                            (Btn::PauseResume, _) => ctl.resume(),
                        }
                        unsafe {
                            let _ = InvalidateRect(Some(hwnd), None, false);
                        }
                    }
                }
            }
            LRESULT(0)
        }
        WM_SETCURSOR => unsafe {
            let hit = (lp.0 & 0xFFFF) as u32;
            SetCursor(LoadCursorW(None, if hit == HTCAPTION { IDC_SIZEALL } else { IDC_HAND }).ok());
            LRESULT(1)
        },
        _ => unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
}

pub struct Overlay {
    ctl: Arc<Control>,
    popup: Option<HWND>,
    border: Border,
    last: Option<Status>,
    idle_since: Option<Instant>,
    theme_checked: Option<Instant>,
    refused: u64,
    /// Held while this session is the one that shows the popup.
    claim: Option<HANDLE>,
}

impl Overlay {
    pub fn new(ctl: Arc<Control>) -> Overlay {
        let _ = CTL.set(ctl.clone());
        LIGHT.store(theme::is_light(), Ordering::Relaxed);
        register(w!("NuchdeskPopup"), Some(popup_proc), theme::palette(true).bg);
        Overlay { ctl, popup: None, border: Border::new(), last: None, idle_since: None, theme_checked: None, refused: 0, claim: None }
    }

    /// Called every 100 ms on the guard thread. `suppressed`: the app shows
    /// the popup and border for us.
    pub fn tick(&mut self, suppressed: bool) {
        let st = self.ctl.status();
        if suppressed {
            self.last = Some(st);
            self.idle_since = None;
            self.release();
            self.show_popup(false, false);
            self.border.show(false);
            return;
        }
        let mut changed = self.last.as_ref() != Some(&st);
        if self.theme_checked.is_none_or(|t| t.elapsed() >= THEME_EVERY) {
            self.theme_checked = Some(Instant::now());
            let light = theme::is_light();
            changed |= LIGHT.swap(light, Ordering::Relaxed) != light;
        }
        let was_idle = self.last.as_ref().is_none_or(|l| l.mode == Mode::Idle);
        // A new batch, a stop or resume, or a batch refused while stopped
        // brings a hidden popup back.
        let refused = self.ctl.refused();
        if self.last.as_ref().is_some_and(|l| l.mode != st.mode) || refused != self.refused {
            DISMISSED.store(false, Ordering::Relaxed);
        }
        self.refused = refused;
        if st.mode == Mode::Idle && !was_idle {
            self.idle_since = Some(Instant::now());
        }
        let active = st.mode != Mode::Idle || self.idle_since.is_some_and(|t| t.elapsed() < HIDE_AFTER);
        // One popup on screen, however many sessions are at work. The one that
        // shows it keeps the place even while hidden with ×.
        let mine = if active && !ALWAYS_HIDDEN.load(Ordering::Relaxed) { self.claim() } else { self.release() };
        let shown = mine && !DISMISSED.load(Ordering::Relaxed);
        let working = matches!(st.mode, Mode::Working | Mode::Paused);
        self.last = Some(st);
        self.show_popup(shown, changed);
        self.border.show(working);
    }

    fn claim(&mut self) -> bool {
        if self.claim.is_none() {
            let name = HSTRING::from(crate::hub::scoped(POPUP_OWNER));
            if let Ok(h) = unsafe { CreateEventW(None, true, false, &name) } {
                if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
                    let _ = unsafe { CloseHandle(h) };
                } else {
                    self.claim = Some(h);
                }
            }
        }
        self.claim.is_some()
    }

    /// Give the place up. Windows does it too if this process dies.
    fn release(&mut self) -> bool {
        if let Some(h) = self.claim.take() {
            let _ = unsafe { CloseHandle(h) };
        }
        false
    }

    fn show_popup(&mut self, shown: bool, changed: bool) {
        if !shown {
            if let Some(h) = self.popup {
                POPUP_VISIBLE.store(false, Ordering::Relaxed);
                unsafe {
                    let _ = ShowWindow(h, SW_HIDE);
                }
            }
            return;
        }
        let Some(primary) = windows_list::screens().unwrap_or_default().into_iter().find(|s| s.primary) else { return };
        SCALE.store(primary.scale_pct as i32, Ordering::Relaxed);
        let (w, h) = (s(POPUP_W), s(POPUP_H));
        let margin = s(16);
        let r = if USER_SET.load(Ordering::Relaxed) {
            Rect { x: USER_X.load(Ordering::Relaxed), y: USER_Y.load(Ordering::Relaxed), w, h }
        } else {
            Rect { x: primary.work.x + primary.work.w - w - margin, y: primary.work.y + primary.work.h - h - margin, w, h }
        };
        if DRAGGING.load(Ordering::Relaxed) {
            return;
        }
        if self.popup.is_none() {
            self.popup = create(w!("NuchdeskPopup"), WINDOW_EX_STYLE(0), r);
            if let Some(hwnd) = self.popup {
                unsafe {
                    let pref = DWMWCP_ROUND;
                    let _ = DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, &pref as *const _ as _, size_of_val(&pref) as u32);
                }
            }
        }
        let Some(hwnd) = self.popup else { return };
        for (a, v) in POPUP.iter().zip([r.x, r.y, r.x + r.w, r.y + r.h]) {
            a.store(v, Ordering::Relaxed);
        }
        POPUP_VISIBLE.store(true, Ordering::Relaxed);
        unsafe {
            let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), r.x, r.y, r.w, r.h, SWP_NOACTIVATE | SWP_SHOWWINDOW);
            if changed {
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
        }
    }
}

