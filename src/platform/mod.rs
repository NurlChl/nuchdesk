//! The seam between Nuchdesk's logic and the operating system.

use crate::core::model::{AppOp, Node, Point, Rect, ScreenInfo, WinInfo};
use crate::core::pixels::Line;
use crate::core::steps::{Button, KeyCombo};
use crate::core::watch::Frame;

#[cfg(windows)]
pub mod windows;

pub trait Desktop: Send + Sync {
    /// Ask the user to allow something risky. No answer is no.
    fn confirm(&self, _what: &str) -> bool {
        false
    }
    fn screens(&self) -> anyhow::Result<Vec<ScreenInfo>>;
    /// Visible top-level windows, top of the z-order first, excluding Nuchdesk's own.
    fn windows(&self) -> anyhow::Result<Vec<WinInfo>>;
    /// The window in front, unless it is Nuchdesk's own. Much cheaper than `windows`.
    fn foreground(&self) -> anyhow::Result<Option<WinInfo>>;
    /// Whether the keyboard is in a password field.
    fn focus_is_password(&self) -> bool;
    /// Open menus and drop-down lists of a process, which `windows` leaves out.
    fn popups(&self, pid: u32) -> Vec<WinInfo>;
    /// What `launch` needs to start this window's app again.
    fn app_of(&self, handle: u64) -> Option<String>;
    /// The whole element tree of one window.
    fn tree(&self, handle: u64) -> anyhow::Result<Node>;
    /// Current rectangle of an element from the last `tree` read; None if it is gone.
    fn elem_rect(&self, handle: u64, key: &[i32]) -> anyhow::Result<Option<Rect>>;

    fn click(&self, p: Point, b: Button, count: u8) -> anyhow::Result<()>;
    fn move_to(&self, p: Point) -> anyhow::Result<()>;
    fn drag(&self, from: Point, to: Point) -> anyhow::Result<()>;
    /// Wheel notches at `p` (or the cursor); positive dy scrolls up.
    fn scroll(&self, p: Option<Point>, dx: i32, dy: i32) -> anyhow::Result<()>;
    fn type_text(&self, text: &str) -> anyhow::Result<()>;
    fn key(&self, k: &KeyCombo, repeat: u8) -> anyhow::Result<()>;
    /// Set an element's value directly; Ok(false) when it does not support that.
    fn set_value(&self, handle: u64, key: &[i32], v: &str) -> anyhow::Result<bool>;
    fn focus_elem(&self, handle: u64, key: &[i32]) -> anyhow::Result<()>;
    fn focus_window(&self, handle: u64) -> anyhow::Result<()>;
    fn cursor(&self) -> anyhow::Result<Point>;
    /// Left click while holding Ctrl (adds to a selection).
    fn ctrl_click(&self, p: Point) -> anyhow::Result<()>;
    /// The top-level window under a point, if any.
    fn window_of_point(&self, p: Point) -> anyhow::Result<Option<WinInfo>>;
    /// JPEG of `region`, with `blackout` areas painted black, at most `max_width` wide.
    fn capture(&self, region: Rect, blackout: &[Rect], max_width: u32, quality: u8) -> anyhow::Result<Vec<u8>>;
    /// Hashes of what `region` shows now, to notice changes.
    fn frame(&self, region: Rect) -> anyhow::Result<Frame>;
    /// Text drawn in `region`, recognized on this PC, ignoring the `blackout` areas.
    fn ocr(&self, region: Rect, blackout: &[Rect]) -> anyhow::Result<Vec<Line>>;
    /// Open an app by name, path or Start Menu item.
    fn launch(&self, name: &str) -> anyhow::Result<()>;
    fn window_op(&self, handle: u64, op: AppOp, rect: Option<Rect>) -> anyhow::Result<()>;
    /// The page a browser window shows: headings (#), links [text](url), and text lines.
    fn page_text(&self, handle: u64, max_chars: usize) -> anyhow::Result<String>;
}
