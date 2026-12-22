use nuchdesk::core::danger;
use nuchdesk::core::steps::parse_keys;

#[test]
fn names_that_lose_or_send_something_are_asked_about() {
    for n in ["Delete", "Delete permanently", "Hapus", "Kosongkan Recycle Bin", "Send (Ctrl+Enter)", "Uninstall", "Pay now"] {
        assert!(danger::name(n), "{n}");
    }
    for n in ["Save", "Open", "Sender name", "Payment history", "Informat", "Press me", "Deleted items"] {
        assert!(!danger::name(n), "{n}");
    }
}

#[test]
fn delete_keys_are_asked_about_where_they_delete_files() {
    let del = parse_keys("delete").unwrap();
    assert!(!danger::key(&del, "notepad.exe"));
    assert!(danger::key(&del, "Explorer.exe"));
    assert!(danger::key(&parse_keys("shift+delete").unwrap(), "app.exe"));
}
