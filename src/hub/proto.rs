//! Messages between an MCP server and the app, one JSON object per line.

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

/// From an MCP server to the app.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "t", rename_all = "snake_case")]
pub enum ToApp {
    Hello { pid: u32, client: String, version: String },
    /// `mode` is idle | working | paused | stopped, as in the status tool.
    State { mode: String, step: String, i: usize, n: usize },
    /// One logged action. `summary` never contains typed text.
    Action { ts: String, tool: String, summary: String },
    Ping,
    Bye,
}

/// From the app to an MCP server.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "t", rename_all = "snake_case")]
pub enum ToServer {
    Pong,
    Pause,
    Resume,
    Stop,
    /// Where the app's popup is, so clicks on it are not the user taking over.
    Popup { visible: bool, x: i32, y: i32, w: i32, h: i32 },
}

pub fn encode<T: Serialize>(m: &T) -> String {
    let mut s = serde_json::to_string(m).unwrap_or_default();
    s.push('\n');
    s
}

/// None for anything that is not a known message.
pub fn decode<T: DeserializeOwned>(line: &str) -> Option<T> {
    serde_json::from_str(line.trim()).ok()
}
