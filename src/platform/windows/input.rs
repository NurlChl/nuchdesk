//! Mouse and keyboard through SendInput. Every event is marked injected by
//! Windows, which is how the guard tells our input from the user's.

use crate::core::model::{Point, Rect};
use crate::core::steps::{Button, KeyCombo, KeyName};
use std::thread::sleep;
use std::time::Duration;
use windows::Win32::Foundation::POINT;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::{
    GetCursorPos, GetSystemMetrics, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN,
    SM_YVIRTUALSCREEN, WHEEL_DELTA,
};

/// Time for a window to notice the mouse over it before it is pressed.
/// Marks Nuchdesk's own input, which passes the input lock.
pub const TAG: usize = 0x4E55_4348;
const HOVER: Duration = Duration::from_millis(8);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InputUnit {
    Unicode(u16),
    Enter,
}

/// UTF-16 units to send; any newline (\n, \r\n, \r) becomes one Enter.
pub fn unicode_units(text: &str) -> Vec<InputUnit> {
    let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
    let mut out = Vec::new();
    for c in normalized.chars() {
        if c == '\n' {
            out.push(InputUnit::Enter);
        } else {
            let mut buf = [0u16; 2];
            out.extend(c.encode_utf16(&mut buf).iter().map(|u| InputUnit::Unicode(*u)));
        }
    }
    out
}

/// A virtual-desktop pixel to SendInput's 0..=65535 absolute range.
pub fn normalize(p: Point, vd: Rect) -> (i32, i32) {
    let fx = ((p.x - vd.x) as i64 * 65535 / (vd.w - 1).max(1) as i64).clamp(0, 65535);
    let fy = ((p.y - vd.y) as i64 * 65535 / (vd.h - 1).max(1) as i64).clamp(0, 65535);
    (fx as i32, fy as i32)
}

pub fn virtual_desktop() -> Rect {
    unsafe {
        Rect {
            x: GetSystemMetrics(SM_XVIRTUALSCREEN),
            y: GetSystemMetrics(SM_YVIRTUALSCREEN),
            w: GetSystemMetrics(SM_CXVIRTUALSCREEN),
            h: GetSystemMetrics(SM_CYVIRTUALSCREEN),
        }
    }
}

fn send(inputs: &[INPUT]) -> anyhow::Result<()> {
    let n = unsafe { SendInput(inputs, std::mem::size_of::<INPUT>() as i32) };
    if n as usize != inputs.len() {
        anyhow::bail!("Windows blocked input (another app may be running as administrator)");
    }
    Ok(())
}

fn mouse(flags: MOUSE_EVENT_FLAGS, dx: i32, dy: i32, data: i32) -> INPUT {
    INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT { dx, dy, mouseData: data as u32, dwFlags: flags, time: 0, dwExtraInfo: TAG },
        },
    }
}

fn key_input(vk: VIRTUAL_KEY, scan: u16, flags: KEYBD_EVENT_FLAGS) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: vk, wScan: scan, dwFlags: flags, time: 0, dwExtraInfo: TAG } },
    }
}

pub fn move_to(p: Point) -> anyhow::Result<()> {
    let (x, y) = normalize(p, virtual_desktop());
    send(&[mouse(MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK, x, y, 0)])
}

fn button_flags(b: Button) -> (MOUSE_EVENT_FLAGS, MOUSE_EVENT_FLAGS) {
    match b {
        Button::Left => (MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP),
        Button::Right => (MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP),
        Button::Middle => (MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP),
    }
}

pub fn click(p: Point, b: Button, count: u8) -> anyhow::Result<()> {
    move_to(p)?;
    sleep(HOVER);
    let (down, up) = button_flags(b);
    for i in 0..count.max(1) {
        if i > 0 {
            sleep(Duration::from_millis(20));
        }
        send(&[mouse(down, 0, 0, 0), mouse(up, 0, 0, 0)])?;
    }
    Ok(())
}

pub fn ctrl_click(p: Point) -> anyhow::Result<()> {
    move_to(p)?;
    sleep(HOVER);
    send(&[
        key_input(VK_CONTROL, 0, KEYBD_EVENT_FLAGS(0)),
        mouse(MOUSEEVENTF_LEFTDOWN, 0, 0, 0),
        mouse(MOUSEEVENTF_LEFTUP, 0, 0, 0),
        key_input(VK_CONTROL, 0, KEYEVENTF_KEYUP),
    ])
}

pub fn drag(from: Point, to: Point) -> anyhow::Result<()> {
    move_to(from)?;
    sleep(HOVER);
    send(&[mouse(MOUSEEVENTF_LEFTDOWN, 0, 0, 0)])?;
    for i in 1..=12 {
        let p = Point { x: from.x + (to.x - from.x) * i / 12, y: from.y + (to.y - from.y) * i / 12 };
        move_to(p)?;
        sleep(Duration::from_millis(8));
    }
    send(&[mouse(MOUSEEVENTF_LEFTUP, 0, 0, 0)])
}

/// Wheel notches; positive dy scrolls up, negative down (like the wheel).
pub fn scroll(at: Option<Point>, dx: i32, dy: i32) -> anyhow::Result<()> {
    if let Some(p) = at {
        move_to(p)?;
        sleep(HOVER);
    }
    if dy != 0 {
        send(&[mouse(MOUSEEVENTF_WHEEL, 0, 0, dy * WHEEL_DELTA as i32)])?;
    }
    if dx != 0 {
        send(&[mouse(MOUSEEVENTF_HWHEEL, 0, 0, dx * WHEEL_DELTA as i32)])?;
    }
    Ok(())
}

pub fn type_text(text: &str) -> anyhow::Result<()> {
    for chunk in unicode_units(text).chunks(32) {
        let mut inputs = Vec::with_capacity(chunk.len() * 2);
        for u in chunk {
            match u {
                InputUnit::Unicode(c) => {
                    inputs.push(key_input(VIRTUAL_KEY(0), *c, KEYEVENTF_UNICODE));
                    inputs.push(key_input(VIRTUAL_KEY(0), *c, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP));
                }
                InputUnit::Enter => {
                    inputs.push(key_input(VK_RETURN, 0, KEYBD_EVENT_FLAGS(0)));
                    inputs.push(key_input(VK_RETURN, 0, KEYEVENTF_KEYUP));
                }
            }
        }
        send(&inputs)?;
        sleep(Duration::from_millis(1));
    }
    Ok(())
}

/// Virtual key, plus whether Shift is needed (for punctuation like `?`).
fn vk_of(k: KeyName) -> anyhow::Result<(VIRTUAL_KEY, bool)> {
    use KeyName::*;
    Ok(match k {
        Enter => (VK_RETURN, false),
        Esc => (VK_ESCAPE, false),
        Tab => (VK_TAB, false),
        Space => (VK_SPACE, false),
        Backspace => (VK_BACK, false),
        Delete => (VK_DELETE, false),
        Insert => (VK_INSERT, false),
        Home => (VK_HOME, false),
        End => (VK_END, false),
        PageUp => (VK_PRIOR, false),
        PageDown => (VK_NEXT, false),
        Up => (VK_UP, false),
        Down => (VK_DOWN, false),
        Left => (VK_LEFT, false),
        Right => (VK_RIGHT, false),
        PrintScreen => (VK_SNAPSHOT, false),
        F(n) => (VIRTUAL_KEY(VK_F1.0 + (n as u16 - 1)), false),
        Char(c) => {
            let r = unsafe { VkKeyScanW(c as u16) };
            if r == -1 {
                anyhow::bail!("no key for '{c}' on this keyboard layout; use type instead");
            }
            (VIRTUAL_KEY((r & 0xff) as u16), (r >> 8) & 1 == 1)
        }
    })
}

fn is_extended(vk: VIRTUAL_KEY) -> bool {
    matches!(
        vk,
        VK_INSERT | VK_DELETE | VK_HOME | VK_END | VK_PRIOR | VK_NEXT | VK_UP | VK_DOWN | VK_LEFT | VK_RIGHT
    )
}

pub fn key(k: &KeyCombo, repeat: u8) -> anyhow::Result<()> {
    let (vk, needs_shift) = vk_of(k.key)?;
    let mut mods = Vec::new();
    if k.ctrl {
        mods.push(VK_CONTROL);
    }
    if k.alt {
        mods.push(VK_MENU);
    }
    if k.shift || needs_shift {
        mods.push(VK_SHIFT);
    }
    if k.win {
        mods.push(VK_LWIN);
    }
    let ext = if is_extended(vk) { KEYEVENTF_EXTENDEDKEY } else { KEYBD_EVENT_FLAGS(0) };
    let mut inputs: Vec<INPUT> = mods.iter().map(|m| key_input(*m, 0, KEYBD_EVENT_FLAGS(0))).collect();
    for _ in 0..repeat.max(1) {
        inputs.push(key_input(vk, 0, ext));
        inputs.push(key_input(vk, 0, ext | KEYEVENTF_KEYUP));
    }
    inputs.extend(mods.iter().rev().map(|m| key_input(*m, 0, KEYEVENTF_KEYUP)));
    send(&inputs)
}

pub fn cursor() -> Point {
    let mut p = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut p);
    }
    Point { x: p.x, y: p.y }
}
