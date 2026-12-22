//! A desktop that lives in memory and records what was done to it.

use nuchdesk::core::model::{AppOp, Node, Point, Rect, ScreenInfo, WinInfo};
use nuchdesk::core::pixels::Line;
use nuchdesk::core::watch::Frame;
use nuchdesk::core::steps::{Button, KeyCombo};
use nuchdesk::platform::Desktop;
use std::collections::{HashMap, HashSet};
use std::sync::Mutex;

type Hook = Box<dyn Fn(&str) + Send + Sync>;

#[derive(Default)]
pub struct FakeDesktop {
    pub wins: Mutex<Vec<WinInfo>>,
    pub trees: Mutex<HashMap<u64, Node>>,
    pub calls: Mutex<Vec<String>>,
    /// Elements that disappeared since the last look.
    pub gone: Mutex<HashSet<Vec<i32>>>,
    pub set_value_supported: bool,
    /// Called after every recorded call, e.g. to simulate the user moving the mouse.
    pub hook: Mutex<Option<Hook>>,
    pub menus: Mutex<Vec<WinInfo>>,
    pub password_focus: Mutex<bool>,
    /// What the screen shows, one per read; the last one stays.
    pub frames: Mutex<Vec<Frame>>,
    /// Text drawn as pixels, and the areas hidden from the last read of it.
    pub ocr: Mutex<Vec<Line>>,
    pub ocr_blackout: Mutex<Vec<Rect>>,
    pub ocr_region: Mutex<Option<Rect>>,
}

pub fn rect(x: i32, y: i32, w: i32, h: i32) -> Rect {
    Rect { x, y, w, h }
}

pub fn win(handle: u64, exe: &str, r: Rect) -> WinInfo {
    WinInfo {
        handle,
        title: format!("{exe} window"),
        exe: exe.into(),
        pid: handle as u32,
        rect: r,
        screen: 1,
        minimized: false,
        focused: false,
        elevated: false,
    }
}

pub fn node(key: i32, role: &str, name: &str, r: Rect, children: Vec<Node>) -> Node {
    Node { key: vec![key], role: role.into(), name: name.into(), rect: r, children, ..Node::default() }
}

fn find(n: &Node, key: &[i32]) -> Option<Rect> {
    if n.key == key {
        return Some(n.rect);
    }
    n.children.iter().find_map(|c| find(c, key))
}

impl FakeDesktop {
    pub fn record(&self, call: String) {
        self.calls.lock().unwrap().push(call.clone());
        if let Some(h) = self.hook.lock().unwrap().as_ref() {
            h(&call);
        }
    }

    #[allow(dead_code)]
    pub fn calls(&self) -> Vec<String> {
        self.calls.lock().unwrap().clone()
    }

    pub fn set_foreground(&self, handle: u64) {
        for w in self.wins.lock().unwrap().iter_mut() {
            w.focused = w.handle == handle;
        }
    }
}

impl Desktop for FakeDesktop {
    fn screens(&self) -> anyhow::Result<Vec<ScreenInfo>> {
        Ok(vec![ScreenInfo { index: 1, rect: rect(0, 0, 1920, 1080), work: rect(0, 0, 1920, 1040), scale_pct: 100, primary: true }])
    }

    fn windows(&self) -> anyhow::Result<Vec<WinInfo>> {
        Ok(self.wins.lock().unwrap().clone())
    }

    fn foreground(&self) -> anyhow::Result<Option<WinInfo>> {
        Ok(self.wins.lock().unwrap().iter().find(|w| w.focused).cloned())
    }

    fn popups(&self, pid: u32) -> Vec<WinInfo> {
        self.menus.lock().unwrap().iter().filter(|w| w.pid == pid).cloned().collect()
    }

    fn app_of(&self, handle: u64) -> Option<String> {
        self.wins.lock().unwrap().iter().find(|w| w.handle == handle).map(|w| format!("C:\\Apps\\{}", w.exe))
    }

    fn focus_is_password(&self) -> bool {
        *self.password_focus.lock().unwrap()
    }

    fn tree(&self, handle: u64) -> anyhow::Result<Node> {
        self.trees.lock().unwrap().get(&handle).cloned().ok_or_else(|| anyhow::anyhow!("no tree"))
    }

    fn elem_rect(&self, handle: u64, key: &[i32]) -> anyhow::Result<Option<Rect>> {
        if self.gone.lock().unwrap().contains(key) {
            return Ok(None);
        }
        Ok(self.trees.lock().unwrap().get(&handle).and_then(|t| find(t, key)))
    }

    fn click(&self, p: Point, b: Button, count: u8) -> anyhow::Result<()> {
        self.record(format!("click {},{} {b:?} x{count}", p.x, p.y));
        Ok(())
    }

    fn move_to(&self, p: Point) -> anyhow::Result<()> {
        self.record(format!("move {},{}", p.x, p.y));
        Ok(())
    }

    fn drag(&self, from: Point, to: Point) -> anyhow::Result<()> {
        self.record(format!("drag {},{} {},{}", from.x, from.y, to.x, to.y));
        Ok(())
    }

    fn scroll(&self, p: Option<Point>, dx: i32, dy: i32) -> anyhow::Result<()> {
        self.record(format!("scroll {p:?} {dx} {dy}"));
        Ok(())
    }

    fn type_text(&self, text: &str) -> anyhow::Result<()> {
        self.record(format!("type {text}"));
        Ok(())
    }

    fn key(&self, k: &KeyCombo, repeat: u8) -> anyhow::Result<()> {
        self.record(format!("key {:?} ctrl={} x{repeat}", k.key, k.ctrl));
        Ok(())
    }

    fn set_value(&self, _handle: u64, key: &[i32], v: &str) -> anyhow::Result<bool> {
        if self.set_value_supported {
            self.record(format!("set {key:?} {v}"));
        }
        Ok(self.set_value_supported)
    }

    fn focus_elem(&self, _handle: u64, key: &[i32]) -> anyhow::Result<()> {
        self.record(format!("focus {key:?}"));
        Ok(())
    }

    fn focus_window(&self, handle: u64) -> anyhow::Result<()> {
        self.record(format!("focus_window {handle}"));
        self.set_foreground(handle);
        Ok(())
    }

    fn cursor(&self) -> anyhow::Result<Point> {
        Ok(Point::default())
    }

    fn ctrl_click(&self, p: Point) -> anyhow::Result<()> {
        self.record(format!("ctrl_click {},{}", p.x, p.y));
        Ok(())
    }

    fn capture(&self, region: Rect, blackout: &[Rect], _max_width: u32, _quality: u8) -> anyhow::Result<Vec<u8>> {
        self.record(format!("capture {region:?} blackout {blackout:?}"));
        Ok(vec![0xFF, 0xD8])
    }

    fn frame(&self, region: Rect) -> anyhow::Result<Frame> {
        let mut f = self.frames.lock().unwrap();
        Ok(match f.len() {
            0 => Frame::from_bgra(region, &vec![0; (region.w * region.h * 4) as usize]),
            1 => f[0].clone(),
            _ => f.remove(0),
        })
    }

    fn ocr(&self, region: Rect, blackout: &[Rect]) -> anyhow::Result<Vec<Line>> {
        *self.ocr_region.lock().unwrap() = Some(region);
        *self.ocr_blackout.lock().unwrap() = blackout.to_vec();
        Ok(self.ocr.lock().unwrap().clone())
    }

    fn launch(&self, name: &str) -> anyhow::Result<()> {
        self.record(format!("launch {name}"));
        Ok(())
    }

    fn window_op(&self, handle: u64, op: AppOp, _rect: Option<Rect>) -> anyhow::Result<()> {
        self.record(format!("{op:?} {handle}"));
        Ok(())
    }

    fn page_text(&self, handle: u64, _max_chars: usize) -> anyhow::Result<String> {
        self.record(format!("page_text {handle}"));
        Ok("# Page".into())
    }

    fn window_of_point(&self, p: Point) -> anyhow::Result<Option<WinInfo>> {
        Ok(self.wins.lock().unwrap().iter().find(|w| w.rect.contains(p)).cloned())
    }
}
