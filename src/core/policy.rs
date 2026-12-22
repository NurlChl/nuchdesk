//! Which windows Nuchdesk may read and touch.

use super::model::WinInfo;
use crate::config::Config;

#[derive(Clone, Debug, Default)]
pub struct Policy {
    deny: Vec<String>,
    allow: Vec<String>,
}

impl Policy {
    pub fn from_config(cfg: &Config) -> Policy {
        let low = |v: &Vec<String>| v.iter().map(|s| s.to_lowercase()).collect();
        Policy { deny: low(&cfg.deny_apps), allow: low(&cfg.allow_apps) }
    }

    /// Whether the config says this app must not even be seen (used to black out screenshots).
    pub fn hidden(&self, w: &WinInfo) -> bool {
        let exe = w.exe.to_lowercase();
        self.deny.contains(&exe) || (!self.allow.is_empty() && !self.allow.contains(&exe))
    }

    pub fn check(&self, w: &WinInfo) -> Result<(), String> {
        let exe = w.exe.to_lowercase();
        if w.elevated {
            return Err(format!("{} runs as administrator; Nuchdesk cannot read or control it", w.exe));
        }
        if self.deny.contains(&exe) {
            return Err(format!("{} is blocked by deny_apps in the Nuchdesk config", w.exe));
        }
        if !self.allow.is_empty() && !self.allow.contains(&exe) {
            return Err(format!("{} is not in allow_apps in the Nuchdesk config", w.exe));
        }
        Ok(())
    }
}
