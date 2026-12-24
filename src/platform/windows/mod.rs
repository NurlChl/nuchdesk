//! Windows implementation of `Desktop`.

pub mod apps;
pub mod autostart;
pub mod border;
pub mod capture;
pub mod confirm;
pub mod install;
pub mod guard;
pub mod input;
pub mod ocr;
pub mod package;
pub mod overlay;
pub mod record;
pub mod theme;
pub mod uia;
mod windows_list;

use crate::core::model::{AppOp, Node, Point, Rect, ScreenInfo, WinInfo};
use crate::core::pixels::Line;
use crate::core::steps::{Button, KeyCombo};
use crate::core::watch::Frame;
use crate::platform::Desktop;
use uia::UiaThread;

pub struct WinDesktop {
    uia: UiaThread,
}

impl WinDesktop {
    pub fn new() -> anyhow::Result<Self> {
        Ok(WinDesktop { uia: UiaThread::start()? })
    }
}

/// Coordinates everywhere are physical pixels; call before creating any window.
pub fn set_dpi_awareness() {
    use windows::Win32::UI::HiDpi::{
        DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext,
    };
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
}

impl Desktop for WinDesktop {
    fn confirm(&self, what: &str) -> bool {
        confirm::ask(what)
    }

    fn screens(&self) -> anyhow::Result<Vec<ScreenInfo>> {
        windows_list::screens()
    }

    fn windows(&self) -> anyhow::Result<Vec<WinInfo>> {
        windows_list::windows()
    }

    fn foreground(&self) -> anyhow::Result<Option<WinInfo>> {
        Ok(windows_list::foreground())
    }

    fn popups(&self, pid: u32) -> Vec<WinInfo> {
        windows_list::popups(pid)
    }

    fn app_of(&self, handle: u64) -> Option<String> {
        apps::app_of(handle)
    }

    fn focus_is_password(&self) -> bool {
        self.uia.call(|u| u.focus_is_password()).unwrap_or(false)
    }

    fn tree(&self, handle: u64) -> anyhow::Result<Node> {
        self.uia.call(move |u| u.tree(handle))?
    }

    fn elem_rect(&self, handle: u64, key: &[i32]) -> anyhow::Result<Option<Rect>> {
        let key = key.to_vec();
        self.uia.call(move |u| u.elem_rect(handle, &key))
    }

    fn click(&self, p: Point, b: Button, count: u8) -> anyhow::Result<()> {
        input::click(p, b, count)
    }

    fn move_to(&self, p: Point) -> anyhow::Result<()> {
        input::move_to(p)
    }

    fn drag(&self, from: Point, to: Point) -> anyhow::Result<()> {
        input::drag(from, to)
    }

    fn scroll(&self, p: Option<Point>, dx: i32, dy: i32) -> anyhow::Result<()> {
        input::scroll(p, dx, dy)
    }

    fn type_text(&self, text: &str) -> anyhow::Result<()> {
        input::type_text(text)
    }

    fn key(&self, k: &KeyCombo, repeat: u8) -> anyhow::Result<()> {
        input::key(k, repeat)
    }

    fn set_value(&self, handle: u64, key: &[i32], v: &str) -> anyhow::Result<bool> {
        let (key, v) = (key.to_vec(), v.to_string());
        self.uia.call(move |u| u.set_value(handle, &key, &v))?
    }

    fn focus_elem(&self, handle: u64, key: &[i32]) -> anyhow::Result<()> {
        let key = key.to_vec();
        self.uia.call(move |u| u.focus(handle, &key))?
    }

    fn focus_window(&self, handle: u64) -> anyhow::Result<()> {
        windows_list::focus(handle)
    }

    fn cursor(&self) -> anyhow::Result<Point> {
        Ok(input::cursor())
    }

    fn ctrl_click(&self, p: Point) -> anyhow::Result<()> {
        input::ctrl_click(p)
    }

    fn window_of_point(&self, p: Point) -> anyhow::Result<Option<WinInfo>> {
        Ok(windows_list::window_at(p))
    }

    fn capture(&self, region: Rect, blackout: &[Rect], max_width: u32, quality: u8) -> anyhow::Result<Vec<u8>> {
        capture::capture(region, blackout, max_width, quality)
    }

    fn frame(&self, region: Rect) -> anyhow::Result<Frame> {
        Ok(Frame::from_bgra(region, &capture::grab(region)?))
    }

    fn ocr(&self, region: Rect, blackout: &[Rect]) -> anyhow::Result<Vec<Line>> {
        ocr::read(region, blackout)
    }

    fn launch(&self, name: &str) -> anyhow::Result<()> {
        apps::launch(name)
    }

    fn window_op(&self, handle: u64, op: AppOp, rect: Option<Rect>) -> anyhow::Result<()> {
        apps::window_op(handle, op, rect)
    }

    fn page_text(&self, handle: u64, max_chars: usize) -> anyhow::Result<String> {
        let text = self.uia.call(move |u| u.page_text(handle))??;
        Ok(crate::tools::web::cap(&text, max_chars))
    }
}
