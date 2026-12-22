use nuchdesk::core::skills::{Skill, Store, fill, params};
use nuchdesk::core::steps::Step;
use serde_json::json;
use std::collections::BTreeMap;

fn steps(v: serde_json::Value) -> Vec<Step> {
    serde_json::from_value(v).unwrap()
}

#[test]
fn placeholders_are_found_and_filled_everywhere() {
    let s = steps(json!([
        {"open": {"name": "{{app}}"}},
        {"type": {"text": "Halo {{nama}}, {x}", "into": "Pesan"}},
        {"set": {"values": {"Kota": "{{kota}}"}}}
    ]));
    assert_eq!(params(&s), ["app", "nama", "kota"]);
    let args = BTreeMap::from([("app".to_string(), "wa".to_string()), ("nama".into(), "Budi \"B\"".into()), ("kota".into(), "Solo".into())]);
    let out = serde_json::to_value(fill(&s, &args).unwrap()).unwrap();
    assert_eq!(out[1]["type"]["text"], "Halo Budi \"B\", {x}");
    assert_eq!(out[2]["set"]["values"]["Kota"], "Solo");
    let e = fill(&s, &BTreeMap::new()).unwrap_err();
    assert!(e.contains("app") && e.contains("nama") && e.contains("kota"), "{e}");
}

#[test]
fn a_filled_value_is_not_filled_again() {
    let s = steps(json!([{"type": {"text": "{{a}} {{b}}"}}]));
    let args = BTreeMap::from([("a".to_string(), "{{b}}".to_string()), ("b".into(), "x".into())]);
    let out = serde_json::to_value(fill(&s, &args).unwrap()).unwrap();
    assert_eq!(out[0]["type"]["text"], "{{b}} x");
}

#[test]
fn store_round_trip_and_safe_names() {
    let dir = tempfile::tempdir().unwrap();
    let st = Store::at(dir.path().join("skills"));
    assert!(st.list().is_empty());
    let sk = Skill { note: "kirim laporan".into(), steps: steps(json!([{"key": {"keys": "enter"}}])), daily: None, auto: false };
    st.save("Laporan harian", &sk).unwrap();
    assert_eq!(st.load("laporan HARIAN").unwrap(), sk);
    assert_eq!(st.list().iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>(), ["laporan harian"]);
    for bad in ["", "../x", "a/b", "a\\b", "c:x", "con", "a.b"] {
        assert!(st.save(bad, &sk).is_err(), "{bad:?}");
    }
    st.delete("laporan harian").unwrap();
    assert!(st.load("laporan harian").unwrap_err().to_string().contains("laporan harian"));
}

#[test]
fn a_broken_file_does_not_hide_the_others() {
    let dir = tempfile::tempdir().unwrap();
    let st = Store::at(dir.path().into());
    st.save("ok", &Skill::default()).unwrap();
    std::fs::write(dir.path().join("rusak.json"), "{").unwrap();
    assert_eq!(st.list().len(), 1);
    assert!(st.load("rusak").unwrap_err().to_string().contains("rusak"));
}

#[test]
fn overwriting_turns_the_daily_run_off() {
    let dir = tempfile::tempdir().unwrap();
    let st = Store::at(dir.path().into());
    let old = Skill { daily: Some("08:00".into()), steps: steps(json!([{"key": {"keys": "a"}}])), ..Skill::default() };
    st.save("x", &old).unwrap();
    let was = st.replace("x", Skill { steps: steps(json!([{"key": {"keys": "b"}}])), ..Skill::default() }).unwrap();
    assert!(was, "says the daily run was on");
    assert_eq!(st.load("x").unwrap().daily, None);
}

#[test]
fn due_once_a_day_at_or_after_the_time() {
    use nuchdesk::core::skills::due;
    assert!(!due("08:00", None, "2026-12-22", "07:59"));
    assert!(due("08:00", None, "2026-12-22", "08:00"));
    assert!(due("08:00", Some("2026-12-21"), "2026-12-22", "13:30"));
    assert!(!due("08:00", Some("2026-12-22"), "2026-12-22", "13:30"));
    assert!(!due("8", None, "2026-12-22", "13:30"));
}

#[test]
fn times_are_checked() {
    use nuchdesk::core::skills::parse_time;
    assert_eq!(parse_time(" 8:05 ").as_deref(), Some("08:05"));
    assert_eq!(parse_time("08.30").as_deref(), Some("08:30"));
    for bad in ["", "24:00", "8", "08:60", "ab:cd"] {
        assert_eq!(parse_time(bad), None, "{bad}");
    }
}

#[test]
fn values_become_blanks_longest_first() {
    use nuchdesk::core::skills::blank;
    let s = steps(json!([{"type": {"text": "Halo Budi Santoso, a", "into": "Budi"}}]));
    let args = BTreeMap::from([("a".to_string(), "Budi".to_string()), ("lengkap".into(), "Budi Santoso".into())]);
    let out = serde_json::to_value(blank(&s, &args)).unwrap();
    assert_eq!(out[0]["type"]["text"], "Halo {{lengkap}}, a");
    assert_eq!(out[0]["type"]["into"], "{{a}}");
}

#[test]
fn tidy_drops_pauses_the_replay_does_not_need() {
    use nuchdesk::core::skills::{compact, tidy};
    let s = steps(json!([
        {"use": {"win": "a.exe"}}, {"use": {"win": "a.exe"}},
        {"wait": {"ms": 2000}}, {"click": {"target": "Kirim"}},
        {"wait": {"ms": 500}}, {"key": {"keys": "enter"}},
        {"wait": {"ms": 9000}}, {"click": {"target": "Tutup"}}
    ]));
    assert_eq!(compact(&tidy(s)), json!([
        {"use": {"win": "a.exe"}},
        {"click": {"target": "Kirim"}},
        {"wait": {"ms": 500}}, {"key": {"keys": "enter"}},
        {"wait": {"ms": 9000}}, {"click": {"target": "Tutup"}}
    ]));
}

#[test]
fn recent_steps_keep_their_app() {
    use nuchdesk::core::skills::{compact, recent};
    let h = steps(json!([
        {"use": {"win": "a.exe", "open": "C:\\a.exe"}}, {"key": {"keys": "a"}}, {"key": {"keys": "b"}},
        {"open": {"name": "calc"}}, {"key": {"keys": "c"}}, {"key": {"keys": "d"}}
    ]));
    let show = |n, app| compact(&recent(&h, n, app));
    assert_eq!(show(1, Some("Calculator.exe")), json!([{"use": {"win": "Calculator.exe", "open": "calc"}}, {"key": {"keys": "d"}}]));
    assert_eq!(show(3, None)[0], json!({"open": {"name": "calc"}}));
    assert_eq!(show(4, None)[0], json!({"use": {"win": "a.exe", "open": "C:\\a.exe"}}));
    assert_eq!(show(usize::MAX, None).as_array().unwrap().len(), 6);
}

#[test]
fn a_recordings_pictures_follow_the_skill() {
    let dir = tempfile::tempdir().unwrap();
    let st = Store::at(dir.path().into());
    let sk = Skill { steps: steps(json!([{"key": {"keys": "a"}}, {"key": {"keys": "b"}}])), ..Skill::default() };
    st.save("x", &sk).unwrap();
    st.save_frames("x", &[(1, vec![1]), (2, vec![2]), (0, vec![9])]).unwrap();
    assert_eq!(st.frame_count("x"), 3);
    assert_eq!(st.frame("x", Some(2)), Some(vec![2]));
    assert_eq!(st.frame("x", None), Some(vec![9]));
    st.replace("x", sk.clone()).unwrap();
    assert_eq!(st.frame_count("x"), 3, "same steps keep their pictures");
    st.replace("x", Skill { steps: steps(json!([{"key": {"keys": "c"}}])), ..Skill::default() }).unwrap();
    assert_eq!(st.frame_count("x"), 0, "other steps do not");
    st.save_frames("x", &[(0, vec![9])]).unwrap();
    st.delete("x").unwrap();
    assert!(!st.frames_dir("x").unwrap().exists());
}
