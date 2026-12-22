//! What Nuchdesk remembers besides skills: which AI apps have connected, how
//! fast each app reacts and what worked in it.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

const CLIENTS: &str = "clients.dat";
const KEEP: usize = 40;

/// Every AI app that has connected, with when it last did.
pub fn clients(dir: &Path) -> BTreeMap<String, String> {
    std::fs::read_to_string(dir.join(CLIENTS)).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

/// Note that these are connected `now`. Writes only when something changed.
pub fn saw_clients(dir: &Path, names: &[String], now: &str) {
    let mut all = clients(dir);
    let mut changed = false;
    for n in names {
        if all.get(n).map(String::as_str) != Some(now) && (all.len() < KEEP || all.contains_key(n)) {
            all.insert(n.clone(), now.to_string());
            changed = true;
        }
    }
    if changed {
        let _ = std::fs::create_dir_all(dir);
        let _ = std::fs::write(dir.join(CLIENTS), serde_json::to_string(&all).unwrap_or_default());
    }
}

pub fn dir() -> Option<PathBuf> {
    super::skills::Store::open().map(|s| s.dir().to_path_buf())
}

/// Forget the learned timings and tasks, and the skills made from them. Skills
/// someone saved and the app list stay.
pub fn forget(dir: &Path) {
    let store = super::skills::Store::at(dir.to_path_buf());
    for (name, _) in store.list().into_iter().filter(|(_, s)| s.auto) {
        let _ = store.delete(&name);
    }
    for f in ["pace.dat", "habits.dat", "memory.dat"] {
        let _ = std::fs::remove_file(dir.join(f));
    }
}
