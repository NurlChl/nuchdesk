//! What changed in a window between two reads, so the AI does not re-read it whole.

use super::format::{Line, line_text};
use super::ids::IdMap;
use std::collections::HashMap;

fn same(a: &Line, b: &Line) -> bool {
    a.name == b.name && a.value == b.value && a.flags == b.flags && a.role == b.role
}

/// `+` new, `-` gone, `~` changed (shown with its new state). Position changes are ignored.
pub fn diff(before: &[Line], after: &[Line], handle: u64, ids: &mut IdMap) -> String {
    let old: HashMap<&[i32], &Line> = before.iter().map(|l| (l.key.as_slice(), l)).collect();
    let new: HashMap<&[i32], &Line> = after.iter().map(|l| (l.key.as_slice(), l)).collect();
    let mut out = Vec::new();
    for l in after {
        match old.get(l.key.as_slice()) {
            None => out.push(format!("+ {}", line_text(l, handle, ids))),
            Some(o) if !same(o, l) => out.push(format!("~ {}", line_text(l, handle, ids))),
            _ => {}
        }
    }
    for l in before {
        if !new.contains_key(l.key.as_slice()) {
            out.push(format!("- {}", line_text(l, handle, ids)));
        }
    }
    if out.is_empty() { "no changes".into() } else { out.join("\n") }
}
