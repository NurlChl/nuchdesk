//! Compact text the AI reads. Every byte here costs tokens on every call.

use super::ids::IdMap;
use super::model::{ScreenInfo, WinInfo};
use std::fmt::Write;

/// One line per screen, then one line per window (top of z-order first).
pub fn overview(screens: &[ScreenInfo], wins: &[WinInfo], ids: &mut IdMap) -> String {
    let mut out = String::new();
    for s in screens {
        let primary = if s.primary { " primary" } else { "" };
        let _ = writeln!(
            out,
            "screen {}{primary} {}x{} @{},{} {}%",
            s.index, s.rect.w, s.rect.h, s.rect.x, s.rect.y, s.scale_pct
        );
    }
    for w in wins {
        out.push_str(&win_line(w, ids));
        out.push('\n');
    }
    out.pop();
    out
}

/// The summary line for one window, also used as the header of a window tree.
pub fn win_line(w: &WinInfo, ids: &mut IdMap) -> String {
    let mut line = format!("{} {:?} {} s{}", ids.win_id(w.handle), w.title, w.exe, w.screen);
    if w.minimized {
        line.push_str(" min");
    } else {
        let _ = write!(line, " {},{} {}x{}", w.rect.x, w.rect.y, w.rect.w, w.rect.h);
    }
    if w.focused {
        line.push_str(" focused");
    }
    if w.elevated {
        line.push_str(" admin");
    }
    line
}

use super::model::{Flags, Node, Rect};

/// Roles dropped together with everything inside them.
const DROPPED_ROLES: &[&str] = &["scrollbar", "thumb", "titlebar", "separator"];

/// Roles kept even without a name, because the AI can act on them.
pub const INTERACTIVE_ROLES: &[&str] = &[
    "button", "edit", "link", "check", "radio", "combo", "item", "menuitem", "tabitem",
    "treeitem", "cell", "slider", "split", "spinner", "headeritem",
];

const NAME_MAX: usize = 80;
const VALUE_MAX: usize = 120;

/// One kept element, flattened, with its depth in the pruned tree.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub depth: usize,
    pub key: Vec<i32>,
    pub role: String,
    pub name: String,
    pub value: Option<String>,
    pub rect: Rect,
    pub flags: Flags,
}

#[derive(Clone, Debug)]
pub struct TreeOpts {
    pub max: usize,
    pub find: Option<String>,
    pub offscreen: bool,
}

impl Default for TreeOpts {
    fn default() -> Self {
        TreeOpts { max: 400, find: None, offscreen: false }
    }
}

/// Cut to `max` characters, ending in `…` when cut.
pub fn cut(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    let mut out: String = s.chars().take(max - 1).collect();
    out.push('…');
    out
}

fn count(n: &Node) -> usize {
    1 + n.children.iter().map(count).sum::<usize>()
}

/// Turn a raw tree into the few lines worth showing. Returns the lines and how
/// many elements were left out (offscreen or over `max`).
pub fn prune(root: &Node, opts: &TreeOpts) -> (Vec<Line>, usize) {
    let mut lines = Vec::new();
    let mut hidden = 0;
    let find = opts.find.as_ref().map(|f| f.to_lowercase());
    walk(root, 0, opts, find.as_deref(), &mut lines, &mut hidden);
    (lines, hidden)
}

fn walk(n: &Node, depth: usize, opts: &TreeOpts, find: Option<&str>, lines: &mut Vec<Line>, hidden: &mut usize) {
    if DROPPED_ROLES.contains(&n.role.as_str()) {
        return;
    }
    if n.flags.offscreen && !opts.offscreen {
        *hidden += count(n);
        return;
    }
    let value = if n.flags.password {
        Some("[password]".to_string())
    } else {
        n.value.as_ref().filter(|v| !v.is_empty()).map(|v| cut(v, VALUE_MAX))
    };
    let keep = !n.name.is_empty() || value.is_some() || INTERACTIVE_ROLES.contains(&n.role.as_str());
    let matches = match find {
        None => true,
        Some(f) => {
            n.name.to_lowercase().contains(f)
                || n.role.contains(f)
                || (!n.flags.password && value.as_deref().is_some_and(|v| v.to_lowercase().contains(f)))
        }
    };
    let mut child_depth = depth;
    if keep {
        if lines.len() >= opts.max {
            *hidden += count(n);
            return;
        }
        if matches {
            lines.push(Line {
                depth: if find.is_some() { 0 } else { depth },
                key: n.key.clone(),
                role: n.role.clone(),
                name: cut(&n.name, NAME_MAX),
                value,
                rect: n.rect,
                flags: n.flags,
            });
        }
        child_depth = depth + 1;
    }
    for c in &n.children {
        walk(c, child_depth, opts, find, lines, hidden);
    }
}

/// Text for one line, without indentation.
pub fn line_text(l: &Line, handle: u64, ids: &mut IdMap) -> String {
    let mut s = format!("{} {} {:?}", ids.elem_id(handle, &l.key), l.role, l.name);
    if let Some(v) = &l.value {
        let _ = write!(s, " ={v:?}");
    }
    let f = &l.flags;
    for (on, word) in [(f.focused, "focused"), (f.disabled, "disabled"), (f.selected, "selected")] {
        if on {
            s.push(' ');
            s.push_str(word);
        }
    }
    match f.checked {
        Some(true) => s.push_str(" checked"),
        Some(false) => s.push_str(" unchecked"),
        None => {}
    }
    match f.expanded {
        Some(true) => s.push_str(" expanded"),
        Some(false) => s.push_str(" collapsed"),
        None => {}
    }
    s
}

/// The window's summary line, then one indented line per element.
pub fn tree_text(win: &WinInfo, lines: &[Line], hidden: usize, ids: &mut IdMap) -> String {
    let mut out = win_line(win, ids);
    for l in lines {
        out.push('\n');
        out.push_str(&" ".repeat(l.depth));
        out.push_str(&line_text(l, win.handle, ids));
    }
    if hidden > 0 {
        let _ = write!(out, "\n… {hidden} more hidden (use find or offscreen)");
    }
    out
}
