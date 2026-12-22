use nuchdesk::core::format::{TreeOpts, overview, prune, tree_text};
use nuchdesk::core::ids::IdMap;
use nuchdesk::core::model::{Flags, Node, Rect, ScreenInfo, WinInfo};

fn r(x: i32, y: i32, w: i32, h: i32) -> Rect {
    Rect { x, y, w, h }
}

fn screens() -> Vec<ScreenInfo> {
    vec![
        ScreenInfo { index: 1, rect: r(0, 0, 2560, 1600), work: r(0, 0, 2560, 1552), scale_pct: 150, primary: true },
        ScreenInfo { index: 2, rect: r(-1920, 0, 1920, 1080), work: r(-1920, 0, 1920, 1040), scale_pct: 100, primary: false },
    ]
}

fn win(handle: u64, title: &str, exe: &str, rect: Rect, screen: usize) -> WinInfo {
    WinInfo {
        handle,
        title: title.into(),
        exe: exe.into(),
        pid: handle as u32,
        rect,
        screen,
        minimized: false,
        focused: false,
        elevated: false,
    }
}

fn windows() -> Vec<WinInfo> {
    let mut excel = win(100, "Book1 - Excel", "EXCEL.EXE", r(0, 0, 1920, 1040), 1);
    excel.focused = true;
    let mut outlook = win(200, "Inbox - Outlook", "OUTLOOK.EXE", r(0, 0, 800, 600), 1);
    outlook.minimized = true;
    let mut cmd = win(300, "Administrator: cmd", "cmd.exe", r(-1900, 10, 800, 600), 2);
    cmd.elevated = true;
    vec![excel, outlook, cmd]
}

#[test]
fn overview_lists_screens_and_windows() {
    let mut ids = IdMap::default();
    let text = overview(&screens(), &windows(), &mut ids);
    let expected = "\
screen 1 primary 2560x1600 @0,0 150%
screen 2 1920x1080 @-1920,0 100%
w1 \"Book1 - Excel\" EXCEL.EXE s1 0,0 1920x1040 focused
w2 \"Inbox - Outlook\" OUTLOOK.EXE s1 min
w3 \"Administrator: cmd\" cmd.exe s2 -1900,10 800x600 admin";
    assert_eq!(text, expected);
}

#[test]
fn overview_ids_stable() {
    let mut ids = IdMap::default();
    overview(&screens(), &windows(), &mut ids);
    let mut reversed = windows();
    reversed.reverse();
    let text = overview(&screens(), &reversed, &mut ids);
    assert!(text.contains("w3 \"Administrator: cmd\""));
    assert!(text.contains("w1 \"Book1 - Excel\""));
    assert_eq!(ids.win_handle("w2"), Some(200));
}

fn node(key: i32, role: &str, name: &str, children: Vec<Node>) -> Node {
    Node {
        key: vec![key],
        role: role.into(),
        name: name.into(),
        value: None,
        rect: r(0, 0, 10, 10),
        flags: Flags::default(),
        children,
    }
}

fn opts() -> TreeOpts {
    TreeOpts { max: 400, find: None, offscreen: false }
}

fn notepad() -> WinInfo {
    win(500, "Untitled - Notepad", "Notepad.exe", r(10, 20, 800, 600), 1)
}

#[test]
fn prune_flattens_unnamed_containers() {
    let tree = node(1, "window", "Notepad", vec![node(2, "pane", "", vec![node(3, "button", "Save", vec![])])]);
    let (lines, hidden) = prune(&tree, &opts());
    assert_eq!(hidden, 0);
    let got: Vec<(usize, &str)> = lines.iter().map(|l| (l.depth, l.role.as_str())).collect();
    assert_eq!(got, vec![(0, "window"), (1, "button")]);
}

#[test]
fn prune_redacts_password() {
    let mut pw = node(2, "edit", "Password", vec![]);
    pw.value = Some("rahasia".into());
    pw.flags.password = true;
    let tree = node(1, "window", "Login", vec![pw]);
    let (lines, hidden) = prune(&tree, &opts());
    let mut ids = IdMap::default();
    let text = tree_text(&notepad(), &lines, hidden, &mut ids);
    assert!(text.contains("=\"[password]\""), "{text}");
    assert!(!text.contains("rahasia"));
}

#[test]
fn prune_drops_scrollbars() {
    let tree = node(1, "window", "W", vec![
        node(2, "scrollbar", "Vertical", vec![node(3, "button", "Line up", vec![])]),
        node(4, "button", "OK", vec![]),
    ]);
    let (lines, _) = prune(&tree, &opts());
    let names: Vec<&str> = lines.iter().map(|l| l.name.as_str()).collect();
    assert_eq!(names, vec!["W", "OK"]);
}

#[test]
fn prune_hides_offscreen_unless_asked() {
    let mut off = node(2, "item", "Far away", vec![]);
    off.flags.offscreen = true;
    let tree = node(1, "list", "Files", vec![off]);
    let (lines, hidden) = prune(&tree, &opts());
    assert_eq!((lines.len(), hidden), (1, 1));
    let (lines, hidden) = prune(&tree, &TreeOpts { offscreen: true, ..opts() });
    assert_eq!((lines.len(), hidden), (2, 0));
}

#[test]
fn find_filters_case_insensitive() {
    let tree = node(1, "window", "W", vec![
        node(2, "button", "Save As", vec![]),
        node(3, "button", "Open", vec![]),
    ]);
    let (lines, _) = prune(&tree, &TreeOpts { find: Some("save".into()), ..opts() });
    assert_eq!(lines.len(), 1);
    assert_eq!((lines[0].name.as_str(), lines[0].depth), ("Save As", 0));
}

#[test]
fn tree_text_format() {
    let mut edit = node(3, "edit", "Name Box", vec![]);
    edit.value = Some("A1".into());
    edit.flags.focused = true;
    let mut check = node(4, "check", "Bold", vec![]);
    check.flags.checked = Some(false);
    let mut save = node(5, "button", "Save", vec![]);
    save.flags.disabled = true;
    let tree = node(1, "window", "Untitled - Notepad", vec![
        node(2, "toolbar", "Ribbon", vec![edit, check, save]),
    ]);
    let (lines, hidden) = prune(&tree, &opts());
    let mut ids = IdMap::default();
    let text = tree_text(&notepad(), &lines, hidden, &mut ids);
    let expected = "\
w1 \"Untitled - Notepad\" Notepad.exe s1 10,20 800x600
e1 window \"Untitled - Notepad\"
 e2 toolbar \"Ribbon\"
  e3 edit \"Name Box\" =\"A1\" focused
  e4 check \"Bold\" unchecked
  e5 button \"Save\" disabled";
    assert_eq!(text, expected);
}

#[test]
fn caps_huge_tree() {
    let kids: Vec<Node> = (0..5000).map(|i| node(i + 10, "button", &format!("b{i}"), vec![])).collect();
    let tree = node(1, "window", "Big", kids);
    let (lines, hidden) = prune(&tree, &opts());
    assert_eq!(lines.len(), 400);
    assert_eq!(hidden, 4601);
    let mut ids = IdMap::default();
    let text = tree_text(&notepad(), &lines, hidden, &mut ids);
    assert!(text.ends_with("… 4601 more hidden (use find or offscreen)"), "{}", &text[text.len() - 80..]);
}

#[test]
fn long_names_are_cut() {
    let long = "x".repeat(200);
    let tree = node(1, "text", &long, vec![]);
    let (lines, _) = prune(&tree, &opts());
    assert_eq!(lines[0].name.chars().count(), 80);
    assert!(lines[0].name.ends_with('…'));
}
