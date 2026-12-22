//! Text that apps draw as pixels and do not expose to accessibility (games,
//! canvases, remote desktops), read on this PC so no picture has to be sent.

use super::format::{TreeOpts, prune};
use super::model::{Node, Rect, WinInfo};
use super::policy::Policy;
use super::watch::Frame;
use crate::platform::Desktop;
use std::collections::HashMap;

/// A piece of text and where it is on screen.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub text: String,
    pub rect: Rect,
}

/// What was recognized last in each window, reused while its pixels stay the same.
#[derive(Default)]
pub struct Cache(HashMap<u64, (Frame, Vec<Rect>, Vec<Line>)>);

/// The drawn text of one window.
#[derive(Clone, Debug, PartialEq)]
pub struct Drawn {
    pub lines: Vec<Line>,
    /// Part of the area is behind another window, so text may be missing.
    pub covered: bool,
}

/// Roles that may hide drawn text behind them.
const CANVAS_ROLES: &[&str] = &["window", "pane", "custom", "image", "doc", "group", "table"];

/// Fewer elements than this below the window itself: read the whole window.
const FEW_ELEMENTS: usize = 4;

fn silent(n: &Node) -> bool {
    !n.flags.password && n.value.as_deref().unwrap_or("").is_empty()
}

fn area(r: &Rect) -> i64 {
    r.w.max(0) as i64 * r.h.max(0) as i64
}

fn leaves<'a>(n: &'a Node, out: &mut Vec<&'a Node>) {
    if n.flags.offscreen || ["scrollbar", "thumb", "titlebar", "separator"].contains(&n.role.as_str()) {
        return;
    }
    let before = out.len();
    n.children.iter().for_each(|c| leaves(c, out));
    if out.len() == before {
        out.push(n);
    }
}

/// The part of a window whose content accessibility does not describe, if it is big.
pub fn blank_area(tree: &Node, win: Rect) -> Option<Rect> {
    let (lines, _) = prune(tree, &TreeOpts::default());
    let has_long_text = lines.iter().any(|l| l.value.as_ref().is_some_and(|v| v.chars().count() > 40));
    if lines.iter().filter(|l| l.key != tree.key).count() < FEW_ELEMENTS && !has_long_text {
        return Some(win);
    }
    let mut all = Vec::new();
    leaves(tree, &mut all);
    all.into_iter()
        .filter(|n| CANVAS_ROLES.contains(&n.role.as_str()) && silent(n))
        .filter_map(|n| n.rect.intersect(&win))
        .filter(|r| area(r) * 4 >= area(&win))
        .max_by_key(area)
}

/// Join words of one recognized row, starting a new piece at wide gaps, so
/// "File   Edit" becomes two things to click.
pub fn split_words(words: Vec<Line>) -> Vec<Line> {
    let mut out: Vec<Line> = Vec::new();
    for w in words {
        match out.last_mut() {
            Some(l) if w.rect.x - (l.rect.x + l.rect.w) <= l.rect.h.max(w.rect.h) => {
                l.text.push(' ');
                l.text.push_str(&w.text);
                let (x1, y1) = (l.rect.x.min(w.rect.x), l.rect.y.min(w.rect.y));
                let x2 = (l.rect.x + l.rect.w).max(w.rect.x + w.rect.w);
                let y2 = (l.rect.y + l.rect.h).max(w.rect.y + w.rect.h);
                l.rect = Rect { x: x1, y: y1, w: x2 - x1, h: y2 - y1 };
            }
            _ => out.push(w),
        }
    }
    out
}

fn line_text(l: &Line) -> String {
    let p = l.rect.center();
    format!("{:?} {},{}", l.text, p.x, p.y)
}

/// One line per piece of text, with the point to click.
pub fn text(lines: &[Line]) -> String {
    lines.iter().map(line_text).collect::<Vec<_>>().join("\n")
}

/// `out` followed by the drawn text, or by why it could not be read.
pub fn append(out: String, drawn: &Option<Result<Drawn, String>>) -> String {
    match drawn {
        Some(Ok(d)) if !d.lines.is_empty() || d.covered => {
            let part = if d.covered { "; partly covered by another window, focus it to see all" } else { "" };
            format!("{out}\ndrawn text (click by x,y{part}):\n{}", text(&d.lines)).trim_end().to_string()
        }
        Some(Err(e)) => format!("{out}\n(drawn text not read: {e})"),
        _ => out,
    }
}

/// New and gone text; text that only moved is left out. Empty when nothing changed.
pub fn diff(before: &[Line], after: &[Line]) -> String {
    let has = |list: &[Line], t: &str| list.iter().any(|l| l.text == t);
    let new = after.iter().filter(|l| !has(before, &l.text)).map(|l| format!("+ {}", line_text(l)));
    let gone = before.iter().filter(|l| !has(after, &l.text)).map(|l| format!("- {:?}", l.text));
    new.chain(gone).collect::<Vec<_>>().join("\n")
}

/// The window without what lies under the taskbar or off screen. A window that
/// fills its screen is in front of the taskbar.
fn visible_part(desk: &dyn Desktop, win: &WinInfo) -> Rect {
    let screens = desk.screens().unwrap_or_default();
    let Some(s) = screens.iter().find(|s| s.index == win.screen) else { return win.rect };
    let on = |r: &Rect| win.rect.intersect(r);
    let elsewhere = screens.iter().any(|o| o.index != s.index && on(&o.rect).is_some_and(|r| area(&r) * 20 > area(&win.rect)));
    if elsewhere || on(&s.rect) == Some(s.rect) { win.rect } else { on(&s.work).unwrap_or(win.rect) }
}

/// `area` with room to recognize text in it, grown until it cuts through no known line.
fn around(area: Rect, lines: &[Line]) -> Rect {
    const ROOM: i32 = 24;
    let join = |a: Rect, b: Rect| {
        let (x, y) = (a.x.min(b.x), a.y.min(b.y));
        Rect { x, y, w: (a.x + a.w).max(b.x + b.w) - x, h: (a.y + a.h).max(b.y + b.h) - y }
    };
    let mut r = Rect { x: area.x - ROOM, y: area.y - ROOM, w: area.w + 2 * ROOM, h: area.h + 2 * ROOM };
    loop {
        let grown = lines
            .iter()
            .filter(|l| l.rect.intersect(&r).is_some())
            .map(|l| Rect { x: l.rect.x - 4, y: l.rect.y - 4, w: l.rect.w + 8, h: l.rect.h + 8 })
            .fold(r, join);
        if grown == r {
            return r;
        }
        r = grown;
    }
}

/// Windows in front of `win` over `region`, and everything the config hides.
fn covers(desk: &dyn Desktop, policy: &Policy, win: &WinInfo, wins: &[WinInfo], region: Rect) -> Vec<Rect> {
    let place = wins.iter().position(|w| w.handle == win.handle).unwrap_or(0);
    wins.iter()
        .enumerate()
        .filter(|(_, w)| w.handle != win.handle && !w.minimized)
        .filter_map(|(i, w)| Some((i, w, w.rect.intersect(&region)?)))
        .filter(|(i, w, r)| {
            // A click-through overlay lies in front but does not hide the window.
            policy.hidden(w)
                || (*i < place && !matches!(desk.window_of_point(r.center()), Ok(Some(t)) if t.handle == win.handle))
        })
        .map(|(_, _, r)| r)
        .collect()
}

/// Names and values the window's visible elements already give, lowercase.
fn spoken(n: &Node, out: &mut Vec<String>) {
    if n.flags.offscreen {
        return;
    }
    out.extend([Some(&n.name), n.value.as_ref()].into_iter().flatten().filter(|t| !t.is_empty()).map(|t| t.to_lowercase()));
    n.children.iter().for_each(|c| spoken(c, out));
}

/// Read drawn text in `win`: only its blank area, or all of it with `whole`.
/// None when accessibility already describes the window. Text it already gives is left out.
pub fn read(
    desk: &dyn Desktop,
    policy: &Policy,
    win: &WinInfo,
    wins: &[WinInfo],
    tree: &Node,
    whole: bool,
    cache: &mut Cache,
) -> Option<Result<Drawn, String>> {
    if win.minimized {
        return None;
    }
    let region = visible_part(desk, win).intersect(&if whole { win.rect } else { blank_area(tree, win.rect)? })?;
    let hide = covers(desk, policy, win, wins, region);
    if hide.contains(&region) {
        return Some(Err("covered by another window; focus it with app first".into()));
    }
    let now = desk.frame(region).ok();
    let lines = match (cache.0.get(&win.handle), &now) {
        (Some((seen, hid, lines)), Some(now)) if seen == now && *hid == hide => lines.clone(),
        (Some((seen, hid, lines)), Some(now)) if seen.region == now.region && *hid == hide => {
            // Read again only around what changed, and keep the rest.
            let area = around(seen.changed(now).map_or(region, |c| c.area), lines).intersect(&region).unwrap_or(region);
            match desk.ocr(area, &hide) {
                Ok(new) => {
                    let mut all: Vec<Line> = lines.iter().filter(|l| l.rect.intersect(&area).is_none()).cloned().collect();
                    all.extend(new);
                    all.sort_by_key(|l| (l.rect.y, l.rect.x));
                    all
                }
                Err(e) => return Some(Err(e.to_string())),
            }
        }
        _ => match desk.ocr(region, &hide) {
            Ok(l) => l,
            Err(e) => return Some(Err(e.to_string())),
        },
    };
    if let Some(now) = now {
        cache.0.insert(win.handle, (now, hide.clone(), lines.clone()));
    }
    let mut known = Vec::new();
    leaves(tree, &mut known);
    known.retain(|n| n.key != tree.key && (!n.name.is_empty() || !silent(n)));
    known.retain(|n| !(CANVAS_ROLES.contains(&n.role.as_str()) && silent(n)));
    let mut words = Vec::new();
    // Not the window itself: a title often repeats what the app draws.
    tree.children.iter().for_each(|c| spoken(c, &mut words));
    let lines = lines
        .into_iter()
        .filter(|l| !known.iter().any(|n| n.rect.contains(l.rect.center())))
        .filter(|l| {
            let t = l.text.trim().to_lowercase();
            let mut chars = t.chars();
            match (chars.next(), chars.next()) {
                (None, _) => false,
                // One lone letter is nearly always a misread icon; a digit may be a score.
                (Some(c), None) => c.is_ascii_digit(),
                _ => t.chars().count() < 3 || !words.iter().any(|w| w.contains(&t)),
            }
        })
        .collect();
    Some(Ok(Drawn { lines, covered: !hide.is_empty() }))
}
