//! What the app knows about the connected servers.

use super::proto::ToApp;
use std::collections::{BTreeMap, VecDeque};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub pid: u32,
    pub client: String,
    pub mode: String,
    pub step: String,
    pub i: usize,
    pub n: usize,
}

const MAX_ROWS: usize = 3;
const MAX_RECENT: usize = 20;

#[derive(Default)]
pub struct Board {
    servers: BTreeMap<u32, (Row, u64)>,
    clock: u64,
    recent: VecDeque<(String, String)>,
}

impl Board {
    pub fn new() -> Board {
        Board::default()
    }

    fn entry(&mut self, pid: u32) -> &mut (Row, u64) {
        self.servers.entry(pid).or_insert_with(|| {
            (Row { pid, client: String::new(), mode: "idle".into(), step: String::new(), i: 0, n: 0 }, 0)
        })
    }

    pub fn apply(&mut self, pid: u32, m: ToApp) {
        self.clock += 1;
        let now = self.clock;
        match m {
            ToApp::Hello { client, .. } => self.entry(pid).0.client = client,
            ToApp::State { mode, step, i, n } => {
                let e = self.entry(pid);
                if (e.0.mode != mode || e.0.step != step || e.0.i != i) && mode != "idle" {
                    e.1 = now;
                }
                e.0.mode = mode;
                e.0.step = step;
                e.0.i = i;
                e.0.n = n;
            }
            ToApp::Action { ts, tool, summary } => {
                self.recent.push_front((ts, crate::core::log::action_text(&tool, &summary)));
                self.recent.truncate(MAX_RECENT);
            }
            ToApp::Ping => {}
            ToApp::Bye => self.remove(pid),
        }
    }

    pub fn remove(&mut self, pid: u32) {
        self.servers.remove(&pid);
    }

    /// Servers that are not idle, most recently changed first: at most 3, plus how many more.
    pub fn working(&self) -> (Vec<Row>, usize) {
        let mut v: Vec<&(Row, u64)> = self.servers.values().filter(|(r, _)| r.mode != "idle").collect();
        v.sort_by(|a, b| b.1.cmp(&a.1));
        let more = v.len().saturating_sub(MAX_ROWS);
        (v.into_iter().take(MAX_ROWS).map(|(r, _)| r.clone()).collect(), more)
    }

    /// Client names of the connected servers.
    pub fn clients(&self) -> Vec<String> {
        self.servers.values().map(|(r, _)| r.client.clone()).filter(|c| !c.is_empty()).collect()
    }

    /// Last actions as (timestamp, "tool summary"), newest first.
    pub fn recent(&self) -> Vec<(String, String)> {
        self.recent.iter().cloned().collect()
    }
}

/// The name people know an AI app by, from the MCP client name it sends.
pub fn client_label(name: &str) -> String {
    let n = name.to_ascii_lowercase();
    if n == "claude-ai" || n.contains("claude desktop") {
        "Claude Desktop".into()
    } else if n == "claude-code" || n.contains("claude code") {
        "Claude Code".into()
    } else if n == "nuchdesk-skill" {
        "Skill".into()
    } else if n.starts_with("codex") {
        "Codex".into()
    } else if n.starts_with("cursor") {
        "Cursor".into()
    } else if n.contains("visual studio code") || n.starts_with("github-copilot") {
        "VS Code (Copilot)".into()
    } else if n.starts_with("gemini") {
        "Gemini CLI".into()
    } else if n.starts_with("antigravity") {
        "Antigravity".into()
    } else if n.starts_with("windsurf") {
        "Windsurf".into()
    } else if n.starts_with("hermes") {
        "Hermes Agent".into()
    } else if n.starts_with("openclaw") {
        "OpenClaw".into()
    } else {
        name.into()
    }
}
