//! Finding an element by the text a person sees, so the AI needs no ids and a
//! recorded skill still works tomorrow.

use super::format::{INTERACTIVE_ROLES, Line};

const FIELD_ROLES: &[&str] = &["edit", "doc", "combo", "spinner"];

/// An id from `look`, such as `e12`.
pub fn is_elem_id(s: &str) -> bool {
    s.strip_prefix('e').is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

/// A window id from `look`, such as `w3`.
pub fn is_win_id(s: &str) -> bool {
    s.strip_prefix('w').is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

/// "Save#2" → ("Save", 2).
fn numbered(name: &str) -> Option<(&str, usize)> {
    let (text, n) = name.rsplit_once('#')?;
    Some((text, n.parse().ok().filter(|n| *n > 0)?))
}

/// How well each candidate fits: 0 is best. None: not a candidate.
fn rank(l: &Line, want: &str, field: bool) -> Option<u8> {
    let role = l.role.as_str();
    let suits = if field { FIELD_ROLES.contains(&role) } else { INTERACTIVE_ROLES.contains(&role) };
    if field && !suits {
        return None;
    }
    let name = l.name.trim().to_lowercase();
    let score = if name == want {
        0
    } else if want.chars().count() >= 2 && name.contains(want) {
        2
    } else {
        return None;
    };
    Some(score + !suits as u8)
}

fn best<'a>(lines: &'a [Line], name: &str, field: bool) -> Vec<&'a Line> {
    let want = name.trim().to_lowercase();
    if want.is_empty() {
        return vec![];
    }
    let ranked: Vec<(u8, &Line)> = lines.iter().filter_map(|l| Some((rank(l, &want, field)?, l))).collect();
    let Some(top) = ranked.iter().map(|r| r.0).min() else { return vec![] };
    let all: Vec<&Line> = ranked.into_iter().filter(|r| r.0 == top).map(|r| r.1).collect();
    // A list item around a link of the same name is one thing: keep the inner one.
    let wraps = |i: usize| all[i + 1..].iter().any(|o| o.rect.w > 0 && all[i].rect.intersect(&o.rect) == Some(o.rect));
    (0..all.len()).filter(|i| !wraps(*i)).map(|i| all[i]).collect()
}

/// The elements `name` may mean, in screen-reading order. One: that is it.
/// More: they fit equally well, and the caller must not guess.
pub fn by_name<'a>(lines: &'a [Line], name: &str, field: bool) -> Vec<&'a Line> {
    let found = best(lines, name, field);
    if found.is_empty() {
        if let Some((text, n)) = numbered(name) {
            return best(lines, text, field).into_iter().skip(n - 1).take(1).collect();
        }
    }
    found
}

/// The name that leads back to the element `key`, if there is one.
pub fn name_of(lines: &[Line], key: &[i32], field: bool) -> Option<String> {
    let l = lines.iter().find(|l| l.key == key)?;
    let name = l.name.trim();
    if name.is_empty() || is_elem_id(name) {
        return None;
    }
    let found = by_name(lines, name, field);
    let i = found.iter().position(|f| f.key == key)?;
    Some(if found.len() == 1 { name.to_string() } else { format!("{name}#{}", i + 1) })
}
