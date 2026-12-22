#[path = "support/fake.rs"]
mod fake;

use fake::{FakeDesktop, node, rect, win};
use nuchdesk::config::Config;
use nuchdesk::core::pixels::{Cache, Line, blank_area, diff, read, split_words, text};
use nuchdesk::core::policy::Policy;

fn l(t: &str, x: i32, y: i32) -> Line {
    Line { text: t.into(), rect: rect(x, y, 40, 10) }
}

fn buttons(n: i32) -> Vec<nuchdesk::core::model::Node> {
    (0..n).map(|i| node(10 + i, "button", "B", rect(i * 50, 0, 40, 20), vec![])).collect()
}

#[test]
fn a_normal_window_has_no_blank_area() {
    let t = node(1, "window", "App", rect(0, 0, 800, 600), buttons(8));
    assert_eq!(blank_area(&t, rect(0, 0, 800, 600)), None);
}

#[test]
fn a_big_canvas_without_text_is_blank() {
    let mut kids = buttons(8);
    kids.push(node(50, "pane", "canvas", rect(0, 100, 800, 500), vec![]));
    let t = node(1, "window", "App", rect(0, 0, 800, 600), kids);
    assert_eq!(blank_area(&t, rect(0, 0, 800, 600)), Some(rect(0, 100, 800, 500)));
}

#[test]
fn a_window_with_almost_no_elements_is_read_whole() {
    let t = node(1, "window", "Game", rect(0, 0, 800, 600), vec![]);
    assert_eq!(blank_area(&t, rect(0, 0, 800, 600)), Some(rect(0, 0, 800, 600)));
}

#[test]
fn words_far_apart_become_separate_targets() {
    let w = |t: &str, x| Line { text: t.into(), rect: rect(x, 0, 30, 10) };
    let got = split_words(vec![w("Save", 0), w("as", 34), w("Edit", 90)]);
    assert_eq!(got.iter().map(|l| l.text.as_str()).collect::<Vec<_>>(), ["Save as", "Edit"]);
    assert_eq!(got[0].rect, rect(0, 0, 64, 10));
}

#[test]
fn text_gives_a_point_to_click_and_diff_ignores_moves() {
    assert_eq!(text(&[l("Play", 100, 20)]), "\"Play\" 120,25");
    let d = diff(&[l("Play", 0, 0), l("Quit", 0, 20)], &[l("Quit", 5, 25), l("Paused", 100, 20)]);
    assert_eq!(d, "+ \"Paused\" 120,25\n- \"Play\"");
    assert_eq!(diff(&[l("Play", 0, 0)], &[l("Play", 9, 9)]), "");
}

#[test]
fn covering_and_denied_windows_are_hidden_and_known_text_is_dropped() {
    let desk = FakeDesktop::default();
    let target = win(10, "game.exe", rect(0, 0, 800, 600));
    let wins = vec![win(1, "chat.exe", rect(700, 0, 300, 300)), target.clone(), win(20, "KeePass.exe", rect(0, 500, 100, 100))];
    *desk.wins.lock().unwrap() = wins.clone();
    let tree = node(1, "window", "Game", target.rect, vec![node(2, "button", "Menu", rect(0, 0, 60, 20), vec![])]);
    *desk.ocr.lock().unwrap() = vec![l("Menu", 5, 5), l("Score 7", 300, 300)];
    let policy = Policy::from_config(&Config { deny_apps: vec!["keepass.exe".into()], ..Config::default() });
    let got = read(&desk, &policy, &target, &wins, &tree, false, &mut Cache::default()).unwrap().unwrap();
    assert_eq!(got.lines, vec![l("Score 7", 300, 300)]);
    assert!(got.covered);
    assert_eq!(*desk.ocr_blackout.lock().unwrap(), vec![rect(700, 0, 100, 300), rect(0, 500, 100, 100)]);
}

#[test]
fn a_fully_covered_window_says_so() {
    let desk = FakeDesktop::default();
    let target = win(10, "game.exe", rect(0, 0, 800, 600));
    let wins = vec![win(1, "chat.exe", rect(0, 0, 900, 700)), target.clone()];
    *desk.wins.lock().unwrap() = wins.clone();
    let tree = node(1, "window", "Game", target.rect, vec![]);
    let e = read(&desk, &Policy::default(), &target, &wins, &tree, false, &mut Cache::default()).unwrap().unwrap_err();
    assert!(e.contains("covered"), "{e}");
}

#[test]
fn the_taskbar_over_a_window_is_not_read_but_a_fullscreen_window_is_read_whole() {
    let desk = FakeDesktop::default(); // 1920x1080, taskbar from y=1040
    let area = |r| {
        let w = win(10, "game.exe", r);
        *desk.wins.lock().unwrap() = vec![w.clone()];
        let got = read(&desk, &Policy::default(), &w, &[w.clone()], &node(1, "window", "Game", r, vec![]), false, &mut Cache::default());
        assert!(!got.unwrap().unwrap().covered);
        desk.ocr_region.lock().unwrap().unwrap()
    };
    assert_eq!(area(rect(100, 500, 800, 600)), rect(100, 500, 800, 540));
    assert_eq!(area(rect(0, 0, 1920, 1080)), rect(0, 0, 1920, 1080));
}

#[test]
fn unchanged_pixels_are_not_recognized_again() {
    use nuchdesk::core::watch::Frame;
    let r = rect(0, 0, 800, 600);
    let shade = |v: u8| Frame::from_bgra(r, &vec![v; 800 * 600 * 4]);
    let desk = FakeDesktop::default();
    *desk.frames.lock().unwrap() = vec![shade(1), shade(1), shade(2)];
    let w = win(10, "game.exe", r);
    let tree = node(1, "window", "Game", r, vec![]);
    let mut cache = Cache::default();
    let mut go = |t: &str| {
        *desk.ocr.lock().unwrap() = vec![l(t, 5, 5)];
        read(&desk, &Policy::default(), &w, &[w.clone()], &tree, false, &mut cache).unwrap().unwrap().lines[0].text.clone()
    };
    assert_eq!([go("one"), go("two"), go("three")], ["one", "one", "three"]);
}

#[test]
fn text_an_element_already_carries_and_icon_specks_are_dropped() {
    let desk = FakeDesktop::default();
    let w = win(10, "browser.exe", rect(0, 0, 800, 600));
    // The label belongs to a parent whose rectangle is elsewhere.
    let row = node(2, "item", "Pilih Semua akun", rect(0, 0, 10, 10), vec![node(3, "check", "", rect(0, 0, 9, 9), vec![])]);
    let tree = node(1, "window", "B", w.rect, vec![row]);
    *desk.ocr.lock().unwrap() = vec![l("Pilih Semua", 300, 300), l("O", 1, 200), l("7", 1, 300), l("Baru", 9, 400)];
    let got = read(&desk, &Policy::default(), &w, &[w.clone()], &tree, false, &mut Cache::default()).unwrap().unwrap();
    assert_eq!(got.lines.iter().map(|l| l.text.as_str()).collect::<Vec<_>>(), ["7", "Baru"]);
}

#[test]
fn only_the_changed_part_is_recognized_again() {
    use nuchdesk::core::watch::Frame;
    let r = rect(0, 0, 800, 600);
    let mut px = vec![9u8; 800 * 600 * 4];
    let before = Frame::from_bgra(r, &px);
    px[(300 * 800 + 400) * 4] = 0;
    let desk = FakeDesktop::default();
    *desk.frames.lock().unwrap() = vec![before, Frame::from_bgra(r, &px)];
    let w = win(10, "game.exe", r);
    let tree = node(1, "window", "Game", r, vec![]);
    let mut cache = Cache::default();
    // "Score" straddles the edge of the changed cell's surroundings.
    *desk.ocr.lock().unwrap() = vec![l("Title", 10, 10), l("Score 1", 350, 300)];
    read(&desk, &Policy::default(), &w, &[w.clone()], &tree, false, &mut cache);
    *desk.ocr.lock().unwrap() = vec![l("Score 2", 350, 300)];
    let got = read(&desk, &Policy::default(), &w, &[w.clone()], &tree, false, &mut cache).unwrap().unwrap();
    assert_eq!(got.lines.iter().map(|l| l.text.as_str()).collect::<Vec<_>>(), ["Title", "Score 2"]);
    let area = desk.ocr_region.lock().unwrap().unwrap();
    assert!(area.x < 350 && area.w < 200 && area.h < 100, "{area:?}");
}
