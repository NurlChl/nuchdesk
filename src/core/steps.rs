//! The steps `act` runs, as the AI writes them.

use super::model::Point;
use rmcp::schemars::{self, JsonSchema};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Visible text ("Save"; "Save#2" = second), id from `look` (e5) or screen point.
#[derive(Serialize, Deserialize, JsonSchema, Clone, Debug, PartialEq)]
#[serde(untagged)]
pub enum Target {
    Id(String),
    Point(Point),
    /// Pixels from the window's top-left corner; how skills keep a bare point.
    #[schemars(skip)]
    InWindow { wx: i32, wy: i32 },
}

#[derive(Serialize, Deserialize, JsonSchema, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Button {
    Left,
    Right,
    Middle,
}

#[derive(Serialize, Deserialize, JsonSchema, Clone, Debug, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Step {
    Click { target: Target, button: Option<Button>, count: Option<u8> },
    Move { target: Target },
    Drag { from: Target, to: Target },
    /// Wheel notches; negative dy is down. Default target: the cursor.
    Scroll { target: Option<Target>, dx: Option<i32>, dy: i32 },
    /// Open an app and use its window from here on.
    Open { name: String },
    /// Use another window from here on: id, title or exe.
    Use {
        win: String,
        /// What to open when no such window is there; recorded skills carry it.
        #[schemars(skip)]
        #[serde(default, skip_serializing_if = "Option::is_none")]
        open: Option<String>,
    },
    /// `into`: field to focus first; `clear` empties it; `enter` presses Enter after.
    Type { text: String, into: Option<String>, clear: Option<bool>, enter: Option<bool> },
    /// Key combo like ctrl+s, alt+tab, f5, win+r.
    Key { keys: String, repeat: Option<u8> },
    /// Fill several fields at once: field -> text.
    Set { values: BTreeMap<String, String> },
    /// Select several items (ctrl+click).
    Select { ids: Vec<String> },
    Wait { ms: u64 },
    /// Wait until text appears (gone=true: disappears).
    Waitfor { text: String, gone: Option<bool>, timeout_ms: Option<u64> },
}

#[derive(Serialize, Deserialize, JsonSchema, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum Report {
    #[default]
    Diff,
    Full,
    None,
    /// Nothing when every step worked; the window when one did not.
    #[schemars(skip)]
    OnStop,
}

#[derive(Serialize, Deserialize, JsonSchema, Clone, Debug, PartialEq)]
pub struct ActArgs {
    pub steps: Vec<Step>,
    /// Window the steps are for: id (w1), title or exe. Default: the one in front.
    pub win: Option<String>,
    /// What to return: only changes (diff, default), full, none.
    pub report: Option<Report>,
    /// Longest wait for the screen to be still (default 1500).
    pub settle_ms: Option<u64>,
    /// Add a picture, to check by eye.
    pub shot: Option<bool>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyName {
    Char(char),
    Enter,
    Esc,
    Tab,
    Space,
    Backspace,
    Delete,
    Insert,
    Home,
    End,
    PageUp,
    PageDown,
    Up,
    Down,
    Left,
    Right,
    PrintScreen,
    F(u8),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyCombo {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub win: bool,
    pub key: KeyName,
}

fn key_name(s: &str) -> Option<KeyName> {
    use KeyName::*;
    Some(match s {
        "enter" | "return" => Enter,
        "esc" | "escape" => Esc,
        "tab" => Tab,
        "space" => Space,
        "backspace" => Backspace,
        "delete" | "del" => Delete,
        "insert" | "ins" => Insert,
        "home" => Home,
        "end" => End,
        "pageup" | "pgup" => PageUp,
        "pagedown" | "pgdn" => PageDown,
        "up" => Up,
        "down" => Down,
        "left" => Left,
        "right" => Right,
        "printscreen" | "prtsc" => PrintScreen,
        _ => {
            let mut chars = s.chars();
            match (chars.next(), chars.next()) {
                (Some(c), None) => Char(c),
                (Some('f'), Some(_)) => {
                    let n: u8 = s[1..].parse().ok()?;
                    if (1..=24).contains(&n) { F(n) } else { return None }
                }
                _ => return None,
            }
        }
    })
}

/// "ctrl+shift+s" -> combo. Case-insensitive.
pub fn parse_keys(s: &str) -> Result<KeyCombo, String> {
    let lower = s.trim().to_lowercase();
    let parts: Vec<&str> = lower.split('+').collect();
    let (last, mods) = parts.split_last().ok_or("empty keys")?;
    let mut combo = KeyCombo { ctrl: false, alt: false, shift: false, win: false, key: KeyName::Enter };
    for m in mods {
        match *m {
            "ctrl" | "control" => combo.ctrl = true,
            "alt" => combo.alt = true,
            "shift" => combo.shift = true,
            "win" | "meta" | "super" => combo.win = true,
            other => return Err(format!("unknown modifier '{other}'")),
        }
    }
    if last.is_empty() {
        return Err(format!("missing key in '{s}'"));
    }
    combo.key = key_name(last).ok_or_else(|| format!("unknown key '{last}'"))?;
    Ok(combo)
}

fn target_text(t: &Target) -> String {
    match t {
        Target::Id(id) => id.clone(),
        Target::Point(p) => format!("{},{}", p.x, p.y),
        Target::InWindow { wx, wy } => format!("{wx},{wy} in the window"),
    }
}

/// Short text for the popup and the log. Never contains typed text.
pub fn describe(step: &Step) -> String {
    match step {
        Step::Click { target, .. } => format!("click {}", target_text(target)),
        Step::Move { target } => format!("move {}", target_text(target)),
        Step::Drag { from, to } => format!("drag {} to {}", target_text(from), target_text(to)),
        Step::Scroll { dy, .. } => format!("scroll {dy}"),
        Step::Open { name } => format!("open {name}"),
        Step::Use { win, .. } => format!("use {win}"),
        Step::Type { text, .. } => format!("type {} chars", text.chars().count()),
        Step::Key { keys, .. } => format!("key {keys}"),
        Step::Set { values } => format!("fill {} fields", values.len()),
        Step::Select { ids } => format!("select {} items", ids.len()),
        Step::Wait { ms } => format!("wait {ms} ms"),
        Step::Waitfor { .. } => "wait for text".into(),
    }
}
