use nuchdesk::core::format::Line;
use nuchdesk::core::model::{Flags, Point, Rect};
use nuchdesk::core::record::{App, Event, Recorder, target_at};
use nuchdesk::core::skills::compact;
use nuchdesk::core::steps::{Button, Target};
use serde_json::json;

fn app(exe: &str) -> App {
    App { exe: exe.into(), open: Some(format!("C:\\{exe}")) }
}

fn click(name: &str, at_ms: u64) -> Event {
    Event::Click { target: Target::Id(name.into()), button: Button::Left, at_ms }
}

fn typed(r: &mut Recorder, a: &App, text: &str, secret: bool) {
    text.chars().for_each(|c| r.push(a, Event::Char { c, secret }));
}

#[test]
fn a_small_task_becomes_readable_steps() {
    let (a, b) = (app("mail.exe"), app("notes.exe"));
    let mut r = Recorder::default();
    r.push(&a, click("Baru", 0));
    typed(&mut r, &a, "Halox", false);
    r.push(&a, Event::Key("backspace".into()));
    typed(&mut r, &a, "!", false);
    r.push(&a, Event::Key("enter".into()));
    r.push(&a, Event::Key("tab".into()));
    r.push(&a, Event::Key("tab".into()));
    r.push(&b, click("File", 5000));
    r.push(&b, click("File", 5200));
    r.push(&b, Event::Scroll(-1));
    r.push(&b, Event::Scroll(-2));
    assert_eq!(compact(&r.finish()), json!([
        {"use": {"win": "mail.exe", "open": "C:\\mail.exe"}},
        {"click": {"target": "Baru"}},
        {"type": {"text": "Halo!", "enter": true}},
        {"key": {"keys": "tab", "repeat": 2}},
        {"use": {"win": "notes.exe", "open": "C:\\notes.exe"}},
        {"click": {"target": "File", "count": 2}},
        {"scroll": {"dy": -3}}
    ]));
}

#[test]
fn passwords_become_a_blank() {
    let a = app("bank.exe");
    let mut r = Recorder::default();
    typed(&mut r, &a, "s3cret", true);
    r.push(&a, Event::Key("backspace".into()));
    typed(&mut r, &a, "t", true);
    r.push(&a, Event::Key("enter".into()));
    assert_eq!(compact(&r.finish())[1], json!({"type": {"text": "{{password}}", "enter": true}}));
}

#[test]
fn slow_clicks_are_two_clicks() {
    let a = app("x.exe");
    let mut r = Recorder::default();
    r.push(&a, click("Lanjut", 0));
    r.push(&a, click("Lanjut", 900));
    assert_eq!(r.len(), 3);
}

#[test]
fn the_smallest_named_control_is_the_target() {
    let l = |key: i32, role: &str, name: &str, rect: Rect| Line { depth: 0, key: vec![key], role: role.into(), name: name.into(), value: None, rect, flags: Flags::default() };
    let win = Rect { x: 100, y: 100, w: 800, h: 600 };
    let lines = [
        l(1, "window", "App", win),
        l(2, "item", "Baris", Rect { x: 100, y: 200, w: 800, h: 40 }),
        l(3, "button", "Hapus", Rect { x: 700, y: 205, w: 60, h: 30 }),
        l(5, "doc", "Catatan", Rect { x: 100, y: 600, w: 400, h: 90 }),
        l(6, "doc", "Halaman", win),
        l(4, "text", "Hapus", Rect { x: 710, y: 210, w: 40, h: 20 }),
    ];
    assert_eq!(target_at(&lines, Point { x: 715, y: 215 }, win), Target::Id("Hapus".into()));
    assert_eq!(target_at(&lines, Point { x: 150, y: 215 }, win), Target::Id("Baris".into()));
    assert_eq!(target_at(&lines, Point { x: 150, y: 620 }, win), Target::Id("Catatan".into()));
    assert_eq!(target_at(&lines, Point { x: 150, y: 500 }, win), Target::InWindow { wx: 50, wy: 400 });
}
