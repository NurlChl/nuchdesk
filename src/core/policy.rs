//! Which windows Nuchdesk may read and touch.

use super::model::WinInfo;
use crate::config::Config;

#[derive(Clone, Debug, Default)]
pub struct Policy {
    deny: Vec<String>,
    allow: Vec<String>,
    auto: bool,
    /// The settings file, read again when something risky comes up, so the mode
    /// chosen in the app counts at once.
    pub live: Option<std::path::PathBuf>,
}

impl Policy {
    pub fn from_config(cfg: &Config) -> Policy {
        let low = |v: &Vec<String>| v.iter().map(|s| s.to_lowercase()).collect();
        Policy { deny: low(&cfg.deny_apps), allow: low(&cfg.allow_apps), auto: !cfg.ask_first, live: None }
    }

    /// Whether risky actions need the user's yes.
    pub fn asks(&self) -> bool {
        match self.live.as_deref().and_then(|p| crate::config::load(Some(p)).ok()) {
            Some(c) => c.ask_first,
            None => !self.auto,
        }
    }

    /// Whether the config says this app must not even be seen (used to black out screenshots).
    pub fn hidden(&self, w: &WinInfo) -> bool {
        let exe = w.exe.to_lowercase();
        self.deny.contains(&exe) || (!self.allow.is_empty() && !self.allow.contains(&exe))
    }

    pub fn check(&self, w: &WinInfo) -> Result<(), String> {
        let exe = w.exe.to_lowercase();
        // The AI must never press its own "Yes" or switch itself to auto.
        // (Debug builds let the app's own tests in; releases never do.)
        let testing = cfg!(debug_assertions) && std::env::var_os("NUCHDESK_TEST_OWN_WINDOWS").is_some();
        if exe == "nuchdesk.exe" && !testing {
            return Err("Nuchdesk's own windows are only for the user".into());
        }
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
