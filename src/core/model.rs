use rmcp::schemars::{self, JsonSchema};
use serde::{Deserialize, Serialize};

/// A rectangle in physical pixels of the virtual desktop (may be negative).
#[derive(Serialize, Deserialize, JsonSchema, Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

#[derive(Serialize, Deserialize, JsonSchema, Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Point {
    pub x: i32,
    pub y: i32,
}

impl Rect {
    pub fn center(&self) -> Point {
        Point { x: self.x + self.w / 2, y: self.y + self.h / 2 }
    }

    pub fn contains(&self, p: Point) -> bool {
        p.x >= self.x && p.y >= self.y && p.x < self.x + self.w && p.y < self.y + self.h
    }

    pub fn intersect(&self, o: &Rect) -> Option<Rect> {
        let x1 = self.x.max(o.x);
        let y1 = self.y.max(o.y);
        let x2 = (self.x + self.w).min(o.x + o.w);
        let y2 = (self.y + self.h).min(o.y + o.h);
        (x2 > x1 && y2 > y1).then(|| Rect { x: x1, y: y1, w: x2 - x1, h: y2 - y1 })
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ScreenInfo {
    /// 1-based, as shown to the AI.
    pub index: usize,
    pub rect: Rect,
    pub work: Rect,
    pub scale_pct: u32,
    pub primary: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct WinInfo {
    pub handle: u64,
    pub title: String,
    pub exe: String,
    pub pid: u32,
    pub rect: Rect,
    pub screen: usize,
    pub minimized: bool,
    pub focused: bool,
    pub elevated: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Flags {
    pub focused: bool,
    pub disabled: bool,
    pub offscreen: bool,
    pub password: bool,
    pub selected: bool,
    pub checked: Option<bool>,
    pub expanded: Option<bool>,
}

/// One UI element as read from the accessibility tree.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Node {
    /// Stable runtime id from the OS.
    pub key: Vec<i32>,
    /// Short role name such as `button` or `edit`.
    pub role: String,
    pub name: String,
    pub value: Option<String>,
    pub rect: Rect,
    pub flags: Flags,
    pub children: Vec<Node>,
}

/// What the `app` tool does.
#[derive(Serialize, Deserialize, JsonSchema, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum AppOp {
    /// Open an app by name, path or URL (needs name).
    Launch,
    Focus,
    /// Move and resize (needs rect).
    Move,
    Min,
    Max,
    Restore,
    Close,
}
