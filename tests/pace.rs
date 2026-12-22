use nuchdesk::core::pace::{Pace, UNKNOWN};
use std::time::Duration;

fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

#[test]
fn an_app_is_waited_for_in_full_until_it_is_known() {
    let mut p = Pace::default();
    assert_eq!(p.no_reaction("app.exe"), UNKNOWN);
    for _ in 0..4 {
        p.reacted("app.exe", ms(10));
    }
    assert_eq!(p.no_reaction("app.exe"), UNKNOWN);
    p.reacted("App.exe", ms(10));
    assert_eq!(p.no_reaction("APP.EXE"), ms(60));
}

#[test]
fn a_slow_reaction_lengthens_the_wait_again_and_never_past_the_usual() {
    let mut p = Pace::default();
    for _ in 0..5 {
        p.reacted("app.exe", ms(20));
    }
    assert_eq!(p.no_reaction("app.exe"), ms(70));
    p.reacted("app.exe", ms(900));
    assert_eq!(p.no_reaction("app.exe"), UNKNOWN);
}

#[test]
fn what_was_learned_is_still_there_next_time() {
    let path = std::env::temp_dir().join(format!("nuchdesk-pace-{}.dat", std::process::id()));
    let mut p = Pace::at(Some(path.clone()));
    for _ in 0..5 {
        p.reacted("app.exe", ms(5));
    }
    assert_eq!(Pace::at(Some(path.clone())).no_reaction("app.exe"), ms(60));
    let _ = std::fs::remove_file(path);
}
