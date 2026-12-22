//! A local, append-only record of every action Nuchdesk took.

use std::io::Write;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

/// Sees every action as (tool, summary), even when the file log is off.
pub type Tap = Box<dyn Fn(&str, &str) + Send + Sync>;

const ROTATE_BYTES: u64 = 10 * 1024 * 1024;

pub struct ActionLog {
    path: Option<PathBuf>,
    lock: Mutex<()>,
    tap: OnceLock<Tap>,
}

impl ActionLog {
    /// `%LOCALAPPDATA%\Nuchdesk\actions.jsonl` (tests: in NUCHDESK_LOGS), or no log when disabled.
    pub fn open(enabled: bool) -> ActionLog {
        let path = enabled
            .then(|| {
                let own = std::env::var_os("NUCHDESK_LOGS").map(PathBuf::from);
                own.or_else(|| Some(PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("Nuchdesk")))
            })
            .flatten()
            .map(|d| d.join("actions.jsonl"));
        ActionLog { path, lock: Mutex::new(()), tap: OnceLock::new() }
    }

    pub fn at(path: PathBuf) -> ActionLog {
        ActionLog { path: Some(path), lock: Mutex::new(()), tap: OnceLock::new() }
    }

    /// Also hand each action to `tap` (the app's "Recent" list).
    pub fn set_tap(&self, tap: Tap) {
        let _ = self.tap.set(tap);
    }

    pub fn path(&self) -> Option<PathBuf> {
        self.path.clone()
    }

    /// Never pass typed text here; pass its length as `text_len`.
    pub fn write(&self, tool: &str, step: &str, target: &str, result: &str, text_len: Option<usize>) {
        if let Some(tap) = self.tap.get() {
            tap(tool, format!("{step} {target}").trim());
        }
        let Some(path) = &self.path else { return };
        let _g = self.lock.lock().unwrap();
        let mut v = serde_json::json!({
            "ts": chrono::Local::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, false),
            "tool": tool,
            "step": step,
            "target": target,
            "result": result,
        });
        if let Some(n) = text_len {
            v["text_len"] = n.into();
        }
        let _ = (|| -> std::io::Result<()> {
            if let Some(dir) = path.parent() {
                std::fs::create_dir_all(dir)?;
            }
            if std::fs::metadata(path).map(|m| m.len() > ROTATE_BYTES).unwrap_or(false) {
                std::fs::rename(path, path.with_extension("1.jsonl"))?;
            }
            let mut f = std::fs::OpenOptions::new().create(true).append(true).open(path)?;
            writeln!(f, "{v}")
        })();
    }
}

/// "<tool> <step>", without repeating the tool when the step already starts
/// with it ("look" rather than "look look").
pub fn action_text(tool: &str, step: &str) -> String {
    let step = step.trim();
    let text = if step == tool || step.starts_with(&format!("{tool} ")) { step.to_string() } else { format!("{tool} {step}") };
    text.trim().to_string()
}

/// One line of the app's "Recent" list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Recent {
    /// HH:MM, local time of the action.
    pub time: String,
    /// "<tool> <step>", at most 80 characters.
    pub text: String,
}

/// The last `n` actions from the log (and its rotated file), newest first.
pub fn recent(path: &std::path::Path, n: usize) -> Vec<Recent> {
    let mut out = Vec::new();
    for p in [path.to_path_buf(), path.with_extension("1.jsonl")] {
        let Ok(text) = std::fs::read_to_string(&p) else { continue };
        for line in text.lines().rev() {
            if out.len() >= n {
                return out;
            }
            let Ok(v) = serde_json::from_str::<serde_json::Value>(line) else { continue };
            let (Some(ts), Some(tool)) = (v["ts"].as_str(), v["tool"].as_str()) else { continue };
            let time = ts.get(11..16).unwrap_or("").to_string();
            let text: String = action_text(tool, v["step"].as_str().unwrap_or("")).chars().take(80).collect();
            out.push(Recent { time, text });
        }
    }
    out
}
