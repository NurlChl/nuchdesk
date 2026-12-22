use nuchdesk::update::{checksum, newer, swap};

#[test]
fn only_higher_plain_versions_are_offered() {
    assert!(newer("0.2.0", "v0.2.1"));
    assert!(newer("0.2.0", "v0.10.0"));
    assert!(newer("0.9.9", "v1.0.0"));
    for tag in ["v0.2.0", "v0.1.9", "v0.3.0-beta", "latest", "", "v1.0"] {
        assert!(!newer("0.2.0", tag), "{tag}");
    }
}

#[test]
fn the_checksum_of_the_named_file_is_read() {
    let a = "a".repeat(64);
    let b = "b".repeat(64);
    let list = format!("{a}  LICENSE\n{b} *nuchdesk.exe\n");
    assert_eq!(checksum(&list, "nuchdesk.exe"), Some(b.as_str()));
    assert_eq!(checksum(&list, "other.exe"), None);
    assert_eq!(checksum("short  nuchdesk.exe", "nuchdesk.exe"), None);
}

#[test]
fn the_program_is_swapped_and_the_old_one_kept_aside() {
    let dir = tempfile::tempdir().unwrap();
    let exe = dir.path().join("nuchdesk.exe");
    std::fs::write(&exe, "one").unwrap();
    swap(&exe, b"two").unwrap();
    swap(&exe, b"three").unwrap();
    assert_eq!(std::fs::read_to_string(&exe).unwrap(), "three");
    assert_eq!(std::fs::read_to_string(dir.path().join("nuchdesk.old")).unwrap(), "two");
}

/// Asks the real GitHub. Run with `cargo test --test update -- --ignored`.
#[test]
#[ignore]
fn github_is_asked_for_the_latest_release() {
    let tag = nuchdesk::update::check("0.0.1").unwrap().expect("a release newer than 0.0.1");
    assert!(tag.starts_with('v'), "{tag}");
}

/// A program still running from an earlier swap cannot be removed or replaced.
#[test]
fn a_swap_works_while_the_previous_old_copy_is_in_use() {
    use std::os::windows::fs::OpenOptionsExt;
    let dir = tempfile::tempdir().unwrap();
    let exe = dir.path().join("nuchdesk.exe");
    std::fs::write(&exe, "two").unwrap();
    let old = dir.path().join("nuchdesk.old");
    std::fs::write(&old, "one").unwrap();
    let held = std::fs::OpenOptions::new().read(true).share_mode(0).open(&old).unwrap();
    swap(&exe, b"three").unwrap();
    assert_eq!(std::fs::read_to_string(&exe).unwrap(), "three");
    drop(held);
    nuchdesk::update::clean_up(&exe);
    let left: Vec<_> = std::fs::read_dir(dir.path()).unwrap().map(|e| e.unwrap().file_name()).collect();
    assert_eq!(left, ["nuchdesk.exe"]);
}
