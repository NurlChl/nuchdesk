use nuchdesk::core::find::{by_name, name_of};
use nuchdesk::core::format::Line;
use nuchdesk::core::model::{Flags, Rect};

fn l(key: i32, role: &str, name: &str) -> Line {
    Line { depth: 0, key: vec![key], role: role.into(), name: name.into(), value: None, rect: Rect { x: key * 100, y: 0, w: 50, h: 20 }, flags: Flags::default() }
}

fn keys(lines: &[Line], name: &str, field: bool) -> Vec<i32> {
    by_name(lines, name, field).iter().map(|l| l.key[0]).collect()
}

#[test]
fn exact_beats_partial_and_clickable_beats_text() {
    let v = [l(1, "text", "Save"), l(2, "button", "Save as"), l(3, "button", "Save")];
    assert_eq!(keys(&v, "save", false), [3]);
    assert_eq!(keys(&v, "Save a", false), [2]);
    assert_eq!(keys(&v, "Open", false), [] as [i32; 0]);
}

#[test]
fn fields_are_chosen_for_typing() {
    let v = [l(1, "text", "Name"), l(2, "edit", "Name"), l(3, "button", "Name")];
    assert_eq!(keys(&v, "Name", true), [2]);
}

#[test]
fn equals_are_all_returned_and_a_number_picks_one() {
    let v = [l(1, "button", "Edit"), l(2, "button", "Edit")];
    assert_eq!(keys(&v, "Edit", false), [1, 2]);
    assert_eq!(keys(&v, "Edit#2", false), [2]);
    assert_eq!(keys(&v, "Edit#3", false), [] as [i32; 0]);
    let hash = [l(1, "button", "Issue #2")];
    assert_eq!(keys(&hash, "Issue #2", false), [1]);
}

#[test]
fn an_element_wrapped_in_its_namesake_is_one_target() {
    let mut inner = l(2, "link", "News");
    inner.rect = Rect { x: 105, y: 2, w: 30, h: 10 };
    assert_eq!(keys(&[l(1, "item", "News"), inner], "News", false), [2]);
}

#[test]
fn name_of_finds_its_way_back() {
    let v = [l(1, "button", "Edit"), l(2, "button", "Edit"), l(3, "button", ""), l(4, "text", "Total"), l(5, "button", "Total")];
    assert_eq!(name_of(&v, &[2], false).as_deref(), Some("Edit#2"));
    assert_eq!(name_of(&v, &[5], false).as_deref(), Some("Total"));
    assert_eq!(name_of(&v, &[3], false), None);
    assert_eq!(name_of(&v, &[4], false), None, "clicking 'Total' would hit the button");
}
