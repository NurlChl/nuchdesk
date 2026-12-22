//! Remembering which step sequences come back, across sessions and AI apps, so
//! Nuchdesk can say when one is worth keeping as a skill. Only a hash and a
//! count are stored: no names, no text.

use super::steps::Step;
use std::collections::BTreeMap;
use std::path::PathBuf;

/// Shorter sequences are not worth a skill.
const MIN_STEPS: usize = 3;
const KEEP: usize = 500;

pub struct Habits {
    path: Option<PathBuf>,
}

/// The same task has the same signature whatever text was typed, and whether
/// or not its app was already in use.
fn signature(steps: &[Step]) -> Option<String> {
    let shape: Vec<Step> = steps
        .iter()
        .filter(|s| !matches!(s, Step::Wait { .. } | Step::Waitfor { .. } | Step::Use { .. }))
        .map(|s| match s {
            Step::Type { into, clear, enter, .. } => Step::Type { text: String::new(), into: into.clone(), clear: *clear, enter: *enter },
            Step::Set { values } => Step::Set { values: values.keys().map(|k| (k.clone(), String::new())).collect() },
            other => other.clone(),
        })
        .collect();
    if shape.len() < MIN_STEPS {
        return None;
    }
    let text = serde_json::to_string(&shape).ok()?;
    let h = text.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ b as u64).wrapping_mul(0x0000_0100_0000_01b3));
    Some(format!("{h:016x}"))
}

impl Habits {
    pub fn at(path: Option<PathBuf>) -> Habits {
        Habits { path }
    }

    /// Next to the skills.
    pub fn open() -> Habits {
        Habits { path: super::skills::Store::open().map(|s| s.dir().join("habits.dat")) }
    }

    /// Tasks done more than once.
    pub fn repeated(&self) -> usize {
        let all: BTreeMap<String, u32> = self.path.as_ref().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
        all.values().filter(|n| **n > 1).count()
    }

    /// Count this sequence. Returns how often it has now been done.
    pub fn note(&self, steps: &[Step]) -> u32 {
        let (Some(path), Some(sig)) = (&self.path, signature(steps)) else { return 0 };
        let mut all: BTreeMap<String, u32> =
            std::fs::read_to_string(path).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
        if all.len() >= KEEP && !all.contains_key(&sig) {
            // Make room: forget what was done only once.
            all.retain(|_, n| *n > 1);
            while all.len() >= KEEP {
                all.pop_first();
            }
        }
        let n = all.entry(sig).or_default();
        *n = n.saturating_add(1);
        let n = *n;
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(path, serde_json::to_string(&all).unwrap_or_default());
        n
    }
}
