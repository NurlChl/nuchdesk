//! How quickly each app reacts, learned as the AI works, so Nuchdesk waits no
//! longer than that app needs. Only exe names and milliseconds are stored.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::Duration;

/// Wait for a first reaction in an app not yet known, and never longer.
pub const UNKNOWN: Duration = Duration::from_millis(160);
/// Never shorter: a few screen refreshes.
const FLOOR_MS: u64 = 60;
/// Reactions seen before the wait gets shorter.
const ENOUGH: usize = 5;
const KEEP: usize = 20;
const APPS: usize = 100;

#[derive(Default)]
pub struct Pace {
    path: Option<PathBuf>,
    seen: BTreeMap<String, Vec<u64>>,
}

impl Pace {
    pub fn at(path: Option<PathBuf>) -> Pace {
        let seen = path.as_ref().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
        Pace { path, seen }
    }

    /// Next to the skills.
    pub fn open() -> Pace {
        Pace::at(super::skills::Store::open().map(|s| s.dir().join("pace.dat")))
    }

    /// How long to wait for `exe` to show anything at all: twice its slowest
    /// recent reaction, once it has been seen often enough.
    pub fn no_reaction(&self, exe: &str) -> Duration {
        match self.seen.get(&exe.to_lowercase()) {
            Some(v) if v.len() >= ENOUGH => {
                let slowest = v.iter().copied().max().unwrap_or(0);
                Duration::from_millis(slowest * 2 + 30).clamp(Duration::from_millis(FLOOR_MS), UNKNOWN)
            }
            _ => UNKNOWN,
        }
    }

    /// Apps learned about: name, the wait now used (ms) and reactions seen.
    pub fn learned(&self) -> Vec<(String, u64, usize)> {
        self.seen.iter().map(|(exe, v)| (exe.clone(), self.no_reaction(exe).as_millis() as u64, v.len())).collect()
    }

    /// `exe` first changed the screen `after` an action.
    pub fn reacted(&mut self, exe: &str, after: Duration) {
        if exe.is_empty() {
            return;
        }
        let exe = exe.to_lowercase();
        if self.seen.len() >= APPS && !self.seen.contains_key(&exe) {
            self.seen.pop_first();
        }
        let before = self.no_reaction(&exe);
        let v = self.seen.entry(exe.clone()).or_default();
        v.push(after.as_millis() as u64);
        if v.len() > KEEP {
            v.remove(0);
        }
        // Writing after every action would be waste: only when the wait changes.
        let changed = self.no_reaction(&exe) != before || self.seen[&exe].len() <= ENOUGH;
        if let (Some(path), true) = (&self.path, changed) {
            if let Some(dir) = path.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            let _ = std::fs::write(path, serde_json::to_string(&self.seen).unwrap_or_default());
        }
    }
}
