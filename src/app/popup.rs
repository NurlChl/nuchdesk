//! The app's one status popup and one orange border, for every AI session.
//! Servers that trust the app hide their own (see guard.rs).
//!
//! The user can drag the popup anywhere (it then stays there) and hide it
//! with ×; it comes back when the next batch starts or the state changes.

use super::{ServerRow, StatusPopup, hwnd_of};
use crate::platform::windows::border::Border;
use slint::{ComponentHandle, ModelRc, PhysicalPosition, VecModel};
use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Dwm::{DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DwmSetWindowAttribute};
use windows::Win32::UI::WindowsAndMessaging::*;

/// How long the popup stays after the last session went idle.
const LINGER: Duration = Duration::from_secs(3);
const MARGIN: f32 = 16.0;

/// Where the popup is on screen, in physical pixels; `None` when hidden.
pub type Placement = Option<(i32, i32, i32, i32)>;

/// While dragging, the servers must ignore the mouse everywhere: the whole
/// virtual screen counts as "on the popup".
fn whole_desktop() -> Placement {
    unsafe {
        Some((
            GetSystemMetrics(SM_XVIRTUALSCREEN),
            GetSystemMetrics(SM_YVIRTUALSCREEN),
            GetSystemMetrics(SM_CXVIRTUALSCREEN),
            GetSystemMetrics(SM_CYVIRTUALSCREEN),
        ))
    }
}

#[derive(Default)]
struct State {
    /// The native window, once the event loop has created it.
    hwnd: Cell<Option<HWND>>,
    /// Top-left the user dragged the popup to.
    user_pos: Cell<Option<(i32, i32)>>,
    dragging: Cell<bool>,
    dismissed: Cell<bool>,
    placed: Cell<Placement>,
}

pub struct AppPopup {
    pub ui: StatusPopup,
    border: Border,
    shown: bool,
    idle_since: Option<Instant>,
    /// (active, stopped) last tick: a change brings a hidden popup back.
    last: (bool, bool),
    st: Rc<State>,
    on_place: Rc<dyn Fn(Placement)>,
}

impl AppPopup {
    /// `on_place` is told every placement change (for the servers).
    pub fn new(on_place: impl Fn(Placement) + 'static) -> anyhow::Result<AppPopup> {
        let ui = StatusPopup::new()?;
        let st = Rc::new(State::default());
        let on_place: Rc<dyn Fn(Placement)> = Rc::new(on_place);
        // The native window is created only after the event loop runs: show
        // the popup off-screen now; `attach` styles and hides it once it exists.
        ui.window().set_position(PhysicalPosition::new(-32000, -32000));
        ui.show()?;
        {
            let (st, on_place, weak) = (st.clone(), on_place.clone(), ui.as_weak());
            ui.on_drag_by(move |dx, dy| {
                let Some(ui) = weak.upgrade() else { return };
                if !st.dragging.replace(true) {
                    on_place(whole_desktop());
                }
                let k = ui.window().scale_factor();
                let p = ui.window().position();
                let (x, y) = (p.x + (dx * k) as i32, p.y + (dy * k) as i32);
                ui.window().set_position(PhysicalPosition::new(x, y));
                st.user_pos.set(Some((x, y)));
            });
        }
        {
            let (st, on_place, weak) = (st.clone(), on_place.clone(), ui.as_weak());
            ui.on_drag_end(move || {
                if !st.dragging.replace(false) {
                    return;
                }
                if let Some(ui) = weak.upgrade() {
                    let (p, s) = (ui.window().position(), ui.window().size());
                    let place = Some((p.x, p.y, s.width as i32, s.height as i32));
                    st.placed.set(place);
                    on_place(place);
                }
            });
        }
        {
            let (st, on_place) = (st.clone(), on_place.clone());
            ui.on_hide_popup(move || {
                st.dismissed.set(true);
                st.dragging.set(false);
                if let Some(h) = st.hwnd.get() {
                    unsafe {
                        let _ = ShowWindow(h, SW_HIDE);
                    }
                }
                st.placed.set(None);
                on_place(None);
            });
        }
        Ok(AppPopup { ui, border: Border::new(), shown: false, idle_since: None, last: (false, false), st, on_place })
    }

    /// Once the native window exists: make it a no-focus tool window hidden
    /// from capture, and hide it until needed.
    fn attach(&self) -> Option<HWND> {
        if let Some(h) = self.st.hwnd.get() {
            return Some(h);
        }
        let h = hwnd_of(self.ui.window())?;
        unsafe {
            let ex = GetWindowLongPtrW(h, GWL_EXSTYLE) as u32;
            let ex = (ex | WS_EX_NOACTIVATE.0 | WS_EX_TOOLWINDOW.0 | WS_EX_TOPMOST.0) & !WS_EX_APPWINDOW.0;
            SetWindowLongPtrW(h, GWL_EXSTYLE, ex as isize);
            let _ = SetWindowDisplayAffinity(h, WDA_EXCLUDEFROMCAPTURE);
            let pref = DWMWCP_ROUND;
            let _ = DwmSetWindowAttribute(h, DWMWA_WINDOW_CORNER_PREFERENCE, &pref as *const _ as _, size_of_val(&pref) as u32);
            let _ = ShowWindow(h, SW_HIDE);
        }
        self.st.hwnd.set(Some(h));
        Some(h)
    }

    /// Bring the popup in line with the sessions.
    pub fn update(&mut self, rows: Vec<ServerRow>, more: i32, paused: bool, stopped: bool, recording: Option<usize>, never: bool) {
        let active = !rows.is_empty() || stopped && self.shown;
        let working = rows.iter().any(|r| r.mode == "working");
        // A new batch, or a stop or resume, brings a hidden popup back.
        if (active, stopped) != self.last && (active || stopped != self.last.1) {
            self.st.dismissed.set(false);
        }
        self.last = (active, stopped);
        let now = Instant::now();
        if active {
            self.idle_since = None;
        } else if self.shown && self.idle_since.is_none() {
            self.idle_since = Some(now);
        }
        self.ui.set_recording(recording.is_some());
        self.ui.set_taped(recording.unwrap_or(0) as i32);
        let want = recording.is_some() || !never && (active || self.idle_since.is_some_and(|t| now - t < LINGER)) && !self.st.dismissed.get();
        if active || !want {
            self.ui.set_rows(ModelRc::new(VecModel::from(rows.into_iter().filter(|r| r.mode != "stopped").collect::<Vec<_>>())));
            self.ui.set_more(more);
            self.ui.set_paused(paused);
            self.ui.set_stopped(stopped);
        }
        self.ui.set_done(!active);
        self.border.show(working);
        let Some(h) = self.attach() else { return };
        if !want {
            if self.shown {
                self.shown = false;
                unsafe {
                    let _ = ShowWindow(h, SW_HIDE);
                }
            }
            return self.place(None);
        }
        if self.st.dragging.get() {
            return;
        }
        let size = self.ui.window().size();
        let (w, hgt) = (size.width as i32, size.height as i32);
        let (x, y) = match self.st.user_pos.get() {
            Some(p) => p,
            None => {
                let scale = self.ui.window().scale_factor();
                let mut wa = RECT::default();
                unsafe {
                    let _ = SystemParametersInfoW(SPI_GETWORKAREA, 0, Some(&mut wa as *mut _ as _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0));
                }
                let m = (MARGIN * scale) as i32;
                (wa.right - w - m, wa.bottom - hgt - m)
            }
        };
        // Tell Slint (so it never moves the window back) and place it at
        // once, before it is shown, so it never flashes elsewhere.
        if self.ui.window().position() != PhysicalPosition::new(x, y) {
            self.ui.window().set_position(PhysicalPosition::new(x, y));
        }
        let mut now_at = RECT::default();
        unsafe {
            let _ = GetWindowRect(h, &mut now_at);
        }
        if !self.shown || (now_at.left, now_at.top) != (x, y) {
            unsafe {
                let _ = SetWindowPos(h, Some(HWND_TOPMOST), x, y, 0, 0, SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW);
            }
            self.shown = true;
        }
        self.place(Some((x, y, w, hgt)));
    }

    fn place(&mut self, p: Placement) {
        if p != self.st.placed.get() {
            self.st.placed.set(p);
            (self.on_place)(p);
        }
    }
}
