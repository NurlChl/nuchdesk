//! Which mode to start in. The same exe is the MCP server (an AI app starts it
//! with pipes on stdin/stdout) and the desktop app (the user double-clicks it).

use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Launch {
    Mcp,
    App,
    Help,
    PrintConfig,
    /// Run a saved skill without an AI, then exit.
    Run,
    Install,
    Uninstall,
}

#[derive(Debug)]
pub struct Choice {
    pub launch: Launch,
    pub config: Option<PathBuf>,
    /// Start the app in the tray, without showing the window.
    pub tray: bool,
    /// With `Run`: the skill, and its name=value arguments.
    pub skill: String,
    pub args: std::collections::BTreeMap<String, String>,
    /// With `Install`: the folder to install into.
    pub dir: Option<PathBuf>,
}

pub fn choose(args: &[String], stdin_is_pipe: bool) -> anyhow::Result<Choice> {
    let mut forced: Option<Launch> = None;
    let mut config = None;
    let mut tray = false;
    let mut skill = String::new();
    let mut dir = None;
    let mut values = std::collections::BTreeMap::new();
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--help" | "-h" => forced = Some(Launch::Help),
            "--print-config" => forced = Some(Launch::PrintConfig),
            "--install" => forced = Some(Launch::Install),
            "--uninstall" => forced = Some(Launch::Uninstall),
            other if forced == Some(Launch::Install) && !other.starts_with("--") => dir = Some(PathBuf::from(other)),
            "--app" => forced = forced.or(Some(Launch::App)),
            "--mcp" => forced = forced.or(Some(Launch::Mcp)),
            "--tray" => {
                tray = true;
                forced = forced.or(Some(Launch::App));
            }
            "--run" => match it.next() {
                Some(n) => {
                    skill = n.clone();
                    forced = Some(Launch::Run);
                }
                None => anyhow::bail!("--run needs a skill name; try --help"),
            },
            "--config" => match it.next() {
                Some(p) => config = Some(PathBuf::from(p)),
                None => anyhow::bail!("--config needs a file; try --help"),
            },
            other if forced == Some(Launch::Run) && other.contains('=') => {
                let (k, v) = other.split_once('=').unwrap_or_default();
                values.insert(k.to_string(), v.to_string());
            }
            other => anyhow::bail!("unknown argument {other}; try --help"),
        }
    }
    let launch = forced.unwrap_or(if stdin_is_pipe { Launch::Mcp } else { Launch::App });
    Ok(Choice { launch, config, tray, skill, args: values, dir })
}

/// True when something (an AI app) is feeding us through a pipe.
pub fn stdin_is_pipe() -> bool {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::Storage::FileSystem::{FILE_TYPE_PIPE, GetFileType};
        use windows::Win32::System::Console::{GetStdHandle, STD_INPUT_HANDLE};
        match GetStdHandle(STD_INPUT_HANDLE) {
            Ok(h) if !h.is_invalid() && !h.0.is_null() => GetFileType(h) == FILE_TYPE_PIPE,
            _ => false,
        }
    }
    #[cfg(not(windows))]
    {
        false
    }
}

/// With the GUI subsystem there is no console; borrow the caller's, if any.
pub fn attach_parent_console() {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole};
        let _ = AttachConsole(ATTACH_PARENT_PROCESS);
    }
}
