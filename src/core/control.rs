//! Who is in charge: the AI (working), nobody (idle), or the user (paused / stopped).

use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Idle,
    Working,
    Paused,
    Stopped,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Abort {
    /// The user pressed Stop or the emergency hotkey.
    Stopped,
    /// The user touched the mouse or keyboard during the batch.
    UserInput,
}

impl Abort {
    pub fn reason(self) -> &'static str {
        match self {
            Abort::Stopped => "stopped by user (Stop button or Ctrl+Alt+Shift+Backspace)",
            Abort::UserInput => "you used the mouse or keyboard",
        }
    }
}

const IDLE: u8 = 0;
const WORKING: u8 = 1;
const STOPPED: u8 = 3;

/// What the popup, the app and the status tool show.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Status {
    pub mode: Mode,
    pub step: String,
    /// Current step (1-based) and step count of the running batch; 0 when none.
    pub i: usize,
    pub n: usize,
}

pub struct Control {
    mode: AtomicU8,
    /// The user paused. Held even between batches, so a batch that starts
    /// while paused waits at its first step.
    held: AtomicBool,
    progress: Mutex<(usize, usize)>,
    /// Whether a batch is running (true even while paused).
    busy: AtomicBool,
    user_input: AtomicBool,
    step: Mutex<String>,
    /// Batches refused because Nuchdesk was stopped (so a hidden popup can
    /// come back and offer Resume).
    refused: std::sync::atomic::AtomicU64,
    /// Since when the AI has been at work without a real gap, and when its last batch ended.
    worked: Mutex<(Option<Instant>, Option<Instant>)>,
}

/// The AI thinks between batches: the user's input stays ignored this long.
pub const LOCK_GRACE: Duration = Duration::from_secs(6);
/// Whatever happens, input comes back after this long.
pub const LOCK_LIMIT: Duration = Duration::from_secs(600);

impl Control {
    pub fn new() -> Arc<Control> {
        Arc::new(Control {
            mode: AtomicU8::new(IDLE),
            held: AtomicBool::new(false),
            progress: Mutex::new((0, 0)),
            busy: AtomicBool::new(false),
            user_input: AtomicBool::new(false),
            step: Mutex::new(String::new()),
            refused: std::sync::atomic::AtomicU64::new(0),
            worked: Mutex::new((None, None)),
        })
    }

    pub fn mode(&self) -> Mode {
        match self.mode.load(Ordering::SeqCst) {
            STOPPED => Mode::Stopped,
            WORKING if self.held() => Mode::Paused,
            WORKING => Mode::Working,
            _ => Mode::Idle,
        }
    }

    /// How many batches were refused because Nuchdesk was stopped.
    pub fn refused(&self) -> u64 {
        self.refused.load(Ordering::SeqCst)
    }

    pub fn held(&self) -> bool {
        self.held.load(Ordering::SeqCst)
    }

    /// Release a pause without leaving Stopped (a pause lifted elsewhere).
    pub fn unhold(&self) {
        self.held.store(false, Ordering::SeqCst);
    }

    pub fn set_progress(&self, i: usize, n: usize) {
        *self.progress.lock().unwrap() = (i, n);
    }

    pub fn status(&self) -> Status {
        let (i, n) = *self.progress.lock().unwrap();
        Status { mode: self.mode(), step: self.step.lock().unwrap().clone(), i, n }
    }

    /// Start a batch of actions. Refused while the user has stopped Nuchdesk.
    pub fn begin(&self) -> Result<(), Abort> {
        if self.mode() == Mode::Stopped {
            self.refused.fetch_add(1, Ordering::SeqCst);
            return Err(Abort::Stopped);
        }
        self.user_input.store(false, Ordering::SeqCst);
        {
            let mut w = self.worked.lock().unwrap();
            if w.0.is_none() || w.1.is_some_and(|end| end.elapsed() >= LOCK_GRACE) {
                w.0 = Some(Instant::now());
            }
            w.1 = None;
        }
        self.busy.store(true, Ordering::SeqCst);
        let _ = self.mode.compare_exchange(IDLE, WORKING, Ordering::SeqCst, Ordering::SeqCst);
        Ok(())
    }

    /// Begin a batch and wait while paused, for tools that act in one go
    /// (system, app): Pause must hold them like `act`.
    pub fn begin_and_wait(&self) -> Result<(), Abort> {
        self.begin()?;
        if let Err(a) = self.checkpoint() {
            self.end();
            return Err(a);
        }
        Ok(())
    }

    pub fn end(&self) {
        self.busy.store(false, Ordering::SeqCst);
        self.worked.lock().unwrap().1 = Some(Instant::now());
        *self.progress.lock().unwrap() = (0, 0);
        let _ = self.mode.compare_exchange(WORKING, IDLE, Ordering::SeqCst, Ordering::SeqCst);
    }

    /// Whether the AI is in the middle of a task, so the user's input is to be
    /// ignored. Never while paused or stopped.
    pub fn locks_input(&self) -> bool {
        if self.held() || self.mode() == Mode::Stopped {
            return false;
        }
        let (since, ended) = *self.worked.lock().unwrap();
        since.is_some_and(|s| s.elapsed() < LOCK_LIMIT) && ended.is_none_or(|e| e.elapsed() < LOCK_GRACE)
    }

    /// Clicks and keys used to answer a question are not taking over.
    pub fn forgive_input(&self) {
        self.user_input.store(false, Ordering::SeqCst);
    }

    pub fn set_step(&self, desc: String) {
        *self.step.lock().unwrap() = desc;
    }

    /// Mode and the last step, for the popup and the status tool.
    pub fn view(&self) -> (Mode, String) {
        (self.mode(), self.step.lock().unwrap().clone())
    }

    /// Pause now, or the next batch if none is running.
    pub fn pause(&self) {
        self.held.store(true, Ordering::SeqCst);
    }

    /// Leave Paused or Stopped. Only the user can do this, never the AI.
    pub fn resume(&self) {
        self.held.store(false, Ordering::SeqCst);
        let next = if self.busy.load(Ordering::SeqCst) { WORKING } else { IDLE };
        let _ = self.mode.compare_exchange(STOPPED, next, Ordering::SeqCst, Ordering::SeqCst);
    }

    pub fn stop(&self) {
        self.mode.store(STOPPED, Ordering::SeqCst);
    }

    /// Called by the input guard for real (non-injected) user input.
    pub fn note_user_input(&self) {
        if self.mode() == Mode::Working {
            self.user_input.store(true, Ordering::SeqCst);
        }
    }

    /// Between steps: fail if stopped or the user took over; wait while paused.
    pub fn checkpoint(&self) -> Result<(), Abort> {
        loop {
            match self.mode() {
                Mode::Stopped => return Err(Abort::Stopped),
                Mode::Paused => std::thread::sleep(Duration::from_millis(50)),
                _ => break,
            }
        }
        if self.user_input.load(Ordering::SeqCst) {
            return Err(Abort::UserInput);
        }
        Ok(())
    }

    /// Sleep in small slices so Stop and user input still interrupt.
    pub fn sleep(&self, ms: u64) -> Result<(), Abort> {
        let mut left = ms;
        while left > 0 {
            self.checkpoint()?;
            let d = left.min(50);
            std::thread::sleep(Duration::from_millis(d));
            left -= d;
        }
        self.checkpoint()
    }
}

/// What to do to keep this instance's Stop in step with the other Nuchdesk
/// instances (Claude Desktop and Claude Code may each run their own).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SyncAction {
    None,
    /// Publish this instance's stopped state to the others.
    SetShared(bool),
    /// Another instance stopped or resumed: do the same here.
    SetLocal(bool),
}

/// Remembers the last state of a flag (stopped, or paused) seen locally and
/// in the shared one. A local change wins over a shared one seen at the same time.
#[derive(Default, Debug)]
pub struct FlagSync {
    last_local: bool,
    last_shared: bool,
}

pub type StopSync = FlagSync;

impl FlagSync {
    pub fn new() -> FlagSync {
        FlagSync::default()
    }

    pub fn step(&mut self, local: bool, shared: bool) -> SyncAction {
        let action = if local != self.last_local {
            SyncAction::SetShared(local)
        } else if shared != self.last_shared {
            SyncAction::SetLocal(shared)
        } else {
            return SyncAction::None;
        };
        let state = match action {
            SyncAction::SetShared(v) | SyncAction::SetLocal(v) => v,
            SyncAction::None => unreachable!(),
        };
        self.last_local = state;
        self.last_shared = state;
        action
    }
}
