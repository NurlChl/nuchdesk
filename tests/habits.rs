use nuchdesk::core::habits::Habits;
use nuchdesk::core::steps::Step;
use serde_json::json;

fn steps(v: serde_json::Value) -> Vec<Step> {
    serde_json::from_value(v).unwrap()
}

#[test]
fn the_same_task_with_other_text_counts_across_sessions() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("habits.dat");
    let task = |t: &str| steps(json!([{"click": {"target": "Baru"}}, {"type": {"text": t, "into": "Nama"}}, {"wait": {"ms": 5}}, {"click": {"target": "Simpan"}}]));
    assert_eq!(Habits::at(Some(path.clone())).note(&task("rahasia satu")), 1);
    assert_eq!(Habits::at(Some(path.clone())).note(&task("dua")), 2);
    let with_app: Vec<Step> = steps(json!([{"use": {"win": "a.exe"}}])).into_iter().chain(task("tiga")).collect();
    assert_eq!(Habits::at(Some(path.clone())).note(&with_app), 3);
    let other = steps(json!([{"click": {"target": "Baru"}}, {"click": {"target": "Hapus"}}, {"click": {"target": "Ya"}}]));
    assert_eq!(Habits::at(Some(path.clone())).note(&other), 1);
    let file = std::fs::read_to_string(&path).unwrap();
    assert!(!file.contains("rahasia") && !file.contains("Simpan"), "{file}");
}

#[test]
fn short_sequences_and_damaged_files_are_harmless() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("habits.dat");
    std::fs::write(&path, "{rusak").unwrap();
    let h = Habits::at(Some(path));
    assert_eq!(h.note(&steps(json!([{"key": {"keys": "a"}}]))), 0);
    assert_eq!(h.note(&steps(json!([{"key": {"keys": "a"}}, {"key": {"keys": "b"}}, {"key": {"keys": "c"}}]))), 1);
}
