use nuchdesk::core::diff::diff;
use nuchdesk::core::format::Line;
use nuchdesk::core::ids::IdMap;
use nuchdesk::core::model::{Flags, Rect};

fn line(key: i32, role: &str, name: &str, value: Option<&str>) -> Line {
    Line {
        depth: 0,
        key: vec![key],
        role: role.into(),
        name: name.into(),
        value: value.map(Into::into),
        rect: Rect { x: 0, y: 0, w: 10, h: 10 },
        flags: Flags::default(),
    }
}

#[test]
fn diff_added_removed_changed() {
    let mut ids = IdMap::default();
    for k in 1..=3 {
        ids.elem_id(7, &[k]);
    }
    let before = vec![line(1, "edit", "Name Box", Some("A1")), line(2, "text", "Saving...", None), line(3, "button", "Close", None)];
    let after = vec![line(1, "edit", "Name Box", Some("B2")), line(3, "button", "Close", None), line(4, "button", "OK", None)];
    let text = diff(&before, &after, 7, &mut ids);
    assert_eq!(text, "~ e1 edit \"Name Box\" =\"B2\"\n+ e4 button \"OK\"\n- e2 text \"Saving...\"");
}

#[test]
fn diff_no_changes() {
    let mut ids = IdMap::default();
    let a = vec![line(1, "button", "OK", None)];
    assert_eq!(diff(&a, &a.clone(), 7, &mut ids), "no changes");
}

#[test]
fn diff_ignores_moves() {
    let mut ids = IdMap::default();
    let a = vec![line(1, "button", "OK", None)];
    let mut b = a.clone();
    b[0].rect.x = 500;
    assert_eq!(diff(&a, &b, 7, &mut ids), "no changes");
}

#[test]
fn diff_reports_flag_changes() {
    let mut ids = IdMap::default();
    let a = vec![line(1, "check", "Bold", None)];
    let mut b = a.clone();
    b[0].flags.checked = Some(true);
    assert_eq!(diff(&a, &b, 7, &mut ids), "~ e1 check \"Bold\" checked");
}

#[test]
fn diff_ids_match_look() {
    let mut ids = IdMap::default();
    let shown = ids.elem_id(7, &[42]);
    let text = diff(&[], &[line(42, "button", "Go", None)], 7, &mut ids);
    assert_eq!(text, format!("+ {shown} button \"Go\""));
}
