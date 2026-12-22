//! Stop/Resume shared between Nuchdesk instances: a local change is published,
//! a change made by another instance is applied here.

use nuchdesk::core::control::{StopSync, SyncAction};

#[test]
fn local_stop_is_published_and_resume_too() {
    let mut s = StopSync::new();
    assert_eq!(s.step(false, false), SyncAction::None);
    assert_eq!(s.step(true, false), SyncAction::SetShared(true));
    assert_eq!(s.step(true, true), SyncAction::None);
    assert_eq!(s.step(false, true), SyncAction::SetShared(false));
    assert_eq!(s.step(false, false), SyncAction::None);
}

#[test]
fn stop_from_another_instance_is_applied() {
    let mut s = StopSync::new();
    assert_eq!(s.step(false, true), SyncAction::SetLocal(true));
    assert_eq!(s.step(true, true), SyncAction::None);
    assert_eq!(s.step(true, false), SyncAction::SetLocal(false));
    assert_eq!(s.step(false, false), SyncAction::None);
}

#[test]
fn instance_started_while_stopped_starts_stopped() {
    let mut s = StopSync::new();
    assert_eq!(s.step(false, true), SyncAction::SetLocal(true));
}

#[test]
fn simultaneous_changes_local_wins() {
    let mut s = StopSync::new();
    assert_eq!(s.step(true, true), SyncAction::SetShared(true));
}

use nuchdesk::core::control::{Control, Mode};

#[test]
fn begin_while_held_is_paused() {
    let ctl = Control::new();
    ctl.pause();
    ctl.begin().unwrap();
    assert_eq!(ctl.mode(), Mode::Paused);
    ctl.resume();
    assert_eq!(ctl.mode(), Mode::Working);
}

#[test]
fn unhold_keeps_stopped() {
    let ctl = Control::new();
    ctl.stop();
    ctl.pause();
    ctl.unhold();
    assert_eq!(ctl.mode(), Mode::Stopped);
    assert!(!ctl.held());
}

#[test]
fn refused_batches_are_counted() {
    let c = nuchdesk::core::control::Control::new();
    assert_eq!(c.refused(), 0);
    c.stop();
    assert!(c.begin().is_err());
    assert_eq!(c.refused(), 1);
}
