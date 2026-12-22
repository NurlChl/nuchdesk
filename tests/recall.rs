use nuchdesk::core::recall::Recall;
use nuchdesk::core::skills::Store;
use nuchdesk::core::steps::{Step, Target};

fn click(name: &str) -> Step {
    Step::Click { target: Target::Id(name.into()), button: None, count: None }
}

fn typed(text: &str) -> Step {
    Step::Type { text: text.into(), into: Some("Search".into()), clear: None, enter: Some(true) }
}

fn s(v: &[&str]) -> Vec<String> {
    v.iter().map(|x| x.to_string()).collect()
}

#[test]
fn a_task_done_twice_becomes_a_skill_without_the_typed_text() {
    let dir = tempfile::tempdir().unwrap();
    let r = Recall::at(dir.path().into());
    let first = r.note("shop.exe", &[click("Orders"), typed("budi secret")], &s(&["Results", "budi secret"]), &[]).unwrap();
    assert_eq!((first.times, first.new_skill), (1, None));
    let second = r.note("shop.exe", &[click("Orders"), typed("other words")], &[], &s(&["Results"])).unwrap();
    assert_eq!(second.times, 2);
    assert_eq!(second.seen.as_deref(), Some("Results"));
    let name = second.new_skill.unwrap();
    let skill = Store::at(dir.path().into()).load(&name).unwrap();
    assert!(skill.auto && skill.daily.is_none());
    assert_eq!(nuchdesk::core::skills::params(&skill.steps), ["text"]);
    for file in std::fs::read_dir(dir.path()).unwrap() {
        let body = std::fs::read_to_string(file.unwrap().path()).unwrap();
        assert!(!body.contains("secret") && !body.contains("other words"), "{body}");
    }
    let third = r.note("shop.exe", &[click("Orders"), typed("x")], &[], &s(&["Error"])).unwrap();
    assert_eq!((third.missing.as_deref(), third.new_skill), (Some("Results"), None));
}

#[test]
fn what_worked_in_an_app_is_told_and_can_be_forgotten() {
    let dir = tempfile::tempdir().unwrap();
    let r = Recall::at(dir.path().into());
    for _ in 0..2 {
        r.note("shop.exe", &[click("Orders"), click("New")], &s(&["New order"]), &s(&["New order"]));
    }
    let known = r.known("shop.exe");
    assert!(known.len() == 1 && known[0].contains("orders") && known[0].contains("New order"), "{known:?}");
    assert!(r.known("other.exe").is_empty());
    assert_eq!(r.counts(), (1, 1));
    nuchdesk::core::memory::forget(dir.path());
    assert!(r.known("shop.exe").is_empty() && Store::at(dir.path().into()).list().is_empty());
}

#[test]
fn single_steps_are_remembered_but_make_no_skill_and_points_never_do() {
    let dir = tempfile::tempdir().unwrap();
    let r = Recall::at(dir.path().into());
    let point = Step::Click { target: Target::InWindow { wx: 1, wy: 2 }, button: None, count: None };
    for _ in 0..3 {
        assert_eq!(r.note("a.exe", &[click("OK")], &[], &[]).unwrap().new_skill, None);
        assert_eq!(r.note("a.exe", &[point.clone(), click("OK")], &[], &[]).unwrap().new_skill, None);
    }
    assert!(r.note("a.exe", &[Step::Wait { ms: 5 }], &[], &[]).is_none());
}
