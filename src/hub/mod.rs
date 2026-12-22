//! The app is the hub: every MCP server reports to it over a named pipe, and
//! it shows one popup and one border for all of them.

pub mod board;
pub mod link;
pub mod pipe;
pub mod proto;

/// A per-session name (pipe, mutex, event), separated by NUCHDESK_INSTANCE so
/// tests never meet the user's own Nuchdesk.
pub fn scoped(base: &str) -> String {
    match std::env::var("NUCHDESK_INSTANCE") {
        Ok(i) if !i.is_empty() => format!("{base}.{i}"),
        _ => base.to_string(),
    }
}
