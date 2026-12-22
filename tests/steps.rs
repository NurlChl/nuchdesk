use nuchdesk::core::model::{Point, Rect};
use nuchdesk::core::steps::{ActArgs, Button, KeyCombo, KeyName, Step, Target, describe, parse_keys};
use nuchdesk::platform::windows::input::{InputUnit, normalize, unicode_units};
use serde_json::json;

fn step(v: serde_json::Value) -> Step {
    serde_json::from_value(v).unwrap()
}

#[test]
fn parses_all_step_kinds() {
    let args: ActArgs = serde_json::from_value(json!({
        "win": "w1",
        "report": "full",
        "steps": [
            {"click": {"target": "e5", "button": "right", "count": 2}},
            {"move": {"target": {"x": 10, "y": -20}}},
            {"drag": {"from": "e1", "to": {"x": 5, "y": 6}}},
            {"scroll": {"dy": -3}},
            {"type": {"text": "hi", "into": "e7", "clear": true, "enter": true}},
            {"key": {"keys": "ctrl+s", "repeat": 2}},
            {"set": {"values": {"e1": "a", "e2": "b"}}},
            {"select": {"ids": ["e3", "e4"]}},
            {"wait": {"ms": 300}},
            {"waitfor": {"text": "Saved", "gone": true, "timeout_ms": 900}}
        ]
    }))
    .unwrap();
    assert_eq!(args.steps.len(), 10);
    assert_eq!(
        args.steps[0],
        Step::Click { target: Target::Id("e5".into()), button: Some(Button::Right), count: Some(2) }
    );
    assert_eq!(args.steps[3], Step::Scroll { target: None, dx: None, dy: -3 });
    assert!(matches!(&args.steps[9], Step::Waitfor { gone: Some(true), timeout_ms: Some(900), .. }));
}

#[test]
fn target_point_or_id() {
    assert_eq!(step(json!({"move": {"target": "e9"}})), Step::Move { target: Target::Id("e9".into()) });
    assert_eq!(
        step(json!({"move": {"target": {"x": 1, "y": 2}}})),
        Step::Move { target: Target::Point(Point { x: 1, y: 2 }) }
    );
}

#[test]
fn parse_keys_combos() {
    assert_eq!(
        parse_keys("Ctrl+Shift+S").unwrap(),
        KeyCombo { ctrl: true, alt: false, shift: true, win: false, key: KeyName::Char('s') }
    );
    assert_eq!(parse_keys("win+r").unwrap().key, KeyName::Char('r'));
    assert!(parse_keys("win+r").unwrap().win);
    assert_eq!(parse_keys("f5").unwrap().key, KeyName::F(5));
    assert_eq!(parse_keys("enter").unwrap().key, KeyName::Enter);
    assert_eq!(parse_keys("pagedown").unwrap().key, KeyName::PageDown);
}

#[test]
fn parse_keys_unknown() {
    assert_eq!(parse_keys("ctrl+xyz"), Err("unknown key 'xyz'".to_string()));
    assert!(parse_keys("ctrl+").is_err());
}

#[test]
fn describe_is_short_and_hides_text() {
    assert_eq!(describe(&step(json!({"type": {"text": "rahasia sekali"}}))), "type 14 chars");
    assert_eq!(describe(&step(json!({"click": {"target": "e5"}}))), "click e5");
    assert_eq!(describe(&step(json!({"key": {"keys": "ctrl+s"}}))), "key ctrl+s");
}

#[test]
fn unicode_units_surrogates_and_newline() {
    use InputUnit::*;
    assert_eq!(
        unicode_units("a😀\nb"),
        vec![Unicode('a' as u16), Unicode(0xD83D), Unicode(0xDE00), Enter, Unicode('b' as u16)]
    );
    assert_eq!(unicode_units("x\r\ny"), vec![Unicode('x' as u16), Enter, Unicode('y' as u16)]);
}

#[test]
fn normalize_negative_virtual_desktop() {
    let vd = Rect { x: -1920, y: 0, w: 4480, h: 1600 };
    assert_eq!(normalize(Point { x: -1920, y: 0 }, vd), (0, 0));
    assert_eq!(normalize(Point { x: 2559, y: 1599 }, vd), (65535, 65535));
}
