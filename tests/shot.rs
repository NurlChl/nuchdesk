use nuchdesk::config::Config;
use nuchdesk::core::ids::IdMap;
use nuchdesk::core::model::{Rect, ScreenInfo, WinInfo};
use nuchdesk::core::policy::Policy;
use nuchdesk::core::shot::{ShotArgs, plan, scaled_size};

fn r(x: i32, y: i32, w: i32, h: i32) -> Rect {
    Rect { x, y, w, h }
}

fn screens() -> Vec<ScreenInfo> {
    vec![
        ScreenInfo { index: 1, rect: r(0, 0, 2560, 1600), work: r(0, 0, 2560, 1552), scale_pct: 150, primary: true },
        ScreenInfo { index: 2, rect: r(-1920, 0, 1920, 1080), work: r(-1920, 0, 1920, 1040), scale_pct: 100, primary: false },
    ]
}

fn win(handle: u64, exe: &str, rect: Rect) -> WinInfo {
    WinInfo { handle, title: exe.into(), exe: exe.into(), pid: 1, rect, screen: 1, minimized: false, focused: false, elevated: false }
}

fn policy() -> Policy {
    Policy::from_config(&Config { deny_apps: vec!["keepass.exe".into()], ..Config::default() })
}

#[test]
fn scaled_size_keeps_ratio_and_never_upscales() {
    assert_eq!(scaled_size(2560, 1600, 1280), (1280, 800));
    assert_eq!(scaled_size(800, 600, 1280), (800, 600));
    assert_eq!(scaled_size(1001, 333, 500), (500, 166));
}

#[test]
fn default_is_primary_screen() {
    let p = plan(&ShotArgs::default(), &screens(), &[], &policy(), &IdMap::default()).unwrap();
    assert_eq!(p.region, r(0, 0, 2560, 1600));
}

#[test]
fn screen_two_has_negative_origin() {
    let args = ShotArgs { screen: Some(2), ..ShotArgs::default() };
    let p = plan(&args, &screens(), &[], &policy(), &IdMap::default()).unwrap();
    assert_eq!(p.region, r(-1920, 0, 1920, 1080));
}

#[test]
fn denied_windows_are_blacked_out() {
    let wins = vec![win(1, "editor.exe", r(0, 0, 800, 600)), win(2, "KeePass.exe", r(700, 100, 400, 300)), win(3, "KeePass.exe", r(-1000, 0, 100, 100))];
    let p = plan(&ShotArgs::default(), &screens(), &wins, &policy(), &IdMap::default()).unwrap();
    assert_eq!(p.blackout, vec![r(700, 100, 400, 300)]);
}

#[test]
fn denied_window_cannot_be_shot() {
    let mut ids = IdMap::default();
    let id = ids.win_id(2);
    let wins = vec![win(2, "KeePass.exe", r(700, 100, 400, 300))];
    let args = ShotArgs { win: Some(id), ..ShotArgs::default() };
    let e = plan(&args, &screens(), &wins, &policy(), &ids).unwrap_err();
    assert!(e.contains("deny_apps"), "{e}");
}

#[test]
fn region_is_clipped_to_the_desktop() {
    let args = ShotArgs { region: Some(r(2400, 1500, 500, 500)), ..ShotArgs::default() };
    let p = plan(&args, &screens(), &[], &policy(), &IdMap::default()).unwrap();
    assert_eq!(p.region, r(2400, 1500, 160, 100));
}
