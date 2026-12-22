//! "Connect": register Nuchdesk in Claude Desktop, Claude Code and Codex.
//! Every edit backs the file up first, keeps every other entry, and leaves a
//! file it cannot parse untouched.

use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    ClaudeDesktop,
    ClaudeCode,
    Codex,
}

impl Target {
    pub const ALL: [Target; 3] = [Target::ClaudeDesktop, Target::ClaudeCode, Target::Codex];

    pub fn label(self) -> &'static str {
        match self {
            Target::ClaudeDesktop => "Claude Desktop",
            Target::ClaudeCode => "Claude Code",
            Target::Codex => "Codex",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Status {
    NotInstalled,
    NotRegistered,
    Registered,
    /// Registered, but to another nuchdesk.exe (this path).
    RegisteredOther(String),
}

/// Where to look. Tests point these at temp folders.
#[derive(Clone, Debug)]
pub struct Env {
    pub appdata: PathBuf,
    pub localappdata: PathBuf,
    pub home: PathBuf,
    /// The `claude` command, when Claude Code's CLI is installed.
    pub claude_cmd: Option<PathBuf>,
}

impl Env {
    pub fn from_system() -> Env {
        let var = |k: &str| std::env::var_os(k).map(PathBuf::from).unwrap_or_default();
        Env { appdata: var("APPDATA"), localappdata: var("LOCALAPPDATA"), home: var("USERPROFILE"), claude_cmd: find_on_path("claude") }
    }
}

fn find_on_path(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path) {
        for ext in ["exe", "cmd", "bat"] {
            let p = dir.join(format!("{name}.{ext}"));
            if p.is_file() {
                return Some(p);
            }
        }
    }
    None
}

/// Config files for a target; for Claude Desktop and Codex only where the app's folder exists.
pub fn config_files(t: Target, env: &Env) -> Vec<PathBuf> {
    match t {
        Target::ClaudeDesktop => {
            let mut v = Vec::new();
            if let Ok(rd) = std::fs::read_dir(env.localappdata.join("Claude-Data")) {
                let mut dirs: Vec<PathBuf> = rd.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
                dirs.sort();
                v.extend(dirs.into_iter().map(|d| d.join("claude_desktop_config.json")));
            }
            let classic = env.appdata.join("Claude");
            if classic.is_dir() {
                v.push(classic.join("claude_desktop_config.json"));
            }
            v
        }
        Target::ClaudeCode => vec![env.home.join(".claude.json")],
        Target::Codex => {
            let dir = env.home.join(".codex");
            if dir.is_dir() { vec![dir.join("config.toml")] } else { vec![] }
        }
    }
}

fn is_toml(p: &Path) -> bool {
    p.extension().is_some_and(|e| e.eq_ignore_ascii_case("toml"))
}

/// The command registered for nuchdesk in one file, if any.
fn registered_command(p: &Path) -> Option<String> {
    let text = std::fs::read_to_string(p).ok()?;
    if is_toml(p) {
        let t: toml::Table = toml::from_str(&text).ok()?;
        t.get("mcp_servers")?.get("nuchdesk")?.get("command")?.as_str().map(String::from)
    } else {
        let v: serde_json::Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()?;
        v.get("mcpServers")?.get("nuchdesk")?.get("command")?.as_str().map(String::from)
    }
}

fn same_path(a: &str, b: &Path) -> bool {
    a.eq_ignore_ascii_case(&b.to_string_lossy())
}

pub fn status(t: Target, env: &Env, exe: &Path) -> Status {
    let files = config_files(t, env);
    let installed = match t {
        Target::ClaudeCode => env.claude_cmd.is_some() || env.home.join(".claude.json").is_file() || env.home.join(".claude").is_dir(),
        _ => !files.is_empty(),
    };
    if !installed {
        return Status::NotInstalled;
    }
    let cmds: Vec<String> = files.iter().filter_map(|f| registered_command(f)).collect();
    if cmds.iter().any(|c| same_path(c, exe)) {
        Status::Registered
    } else if let Some(other) = cmds.into_iter().next() {
        Status::RegisteredOther(other)
    } else {
        Status::NotRegistered
    }
}

/// Add or update `mcpServers.nuchdesk` in a JSON config. Keeps key order and
/// every other entry; drops a UTF-8 BOM.
pub fn merge_json(text: &str, exe: &Path) -> anyhow::Result<String> {
    let text = text.trim_start_matches('\u{feff}');
    let mut v: serde_json::Value = if text.trim().is_empty() {
        serde_json::json!({})
    } else {
        serde_json::from_str(text).map_err(|e| anyhow::anyhow!("not valid JSON ({e}); left unchanged"))?
    };
    let root = v.as_object_mut().ok_or_else(|| anyhow::anyhow!("not a JSON object; left unchanged"))?;
    let servers = root.entry("mcpServers").or_insert_with(|| serde_json::json!({}));
    let servers = servers.as_object_mut().ok_or_else(|| anyhow::anyhow!("mcpServers is not an object; left unchanged"))?;
    servers.insert("nuchdesk".into(), serde_json::json!({"command": exe.to_string_lossy(), "args": []}));
    Ok(serde_json::to_string_pretty(&v)? + "\n")
}

/// Add or update `[mcp_servers.nuchdesk]` in a TOML config, keeping comments.
pub fn merge_toml(text: &str, exe: &Path) -> anyhow::Result<String> {
    let mut doc: toml_edit::DocumentMut = text.parse().map_err(|e| anyhow::anyhow!("not valid TOML ({e}); left unchanged"))?;
    let servers = doc.entry("mcp_servers").or_insert_with(|| {
        let mut t = toml_edit::Table::new();
        t.set_implicit(true);
        toml_edit::Item::Table(t)
    });
    let servers = servers.as_table_mut().ok_or_else(|| anyhow::anyhow!("mcp_servers is not a table; left unchanged"))?;
    let mut entry = toml_edit::Table::new();
    entry["command"] = toml_edit::value(exe.to_string_lossy().as_ref());
    servers.insert("nuchdesk", toml_edit::Item::Table(entry));
    Ok(doc.to_string())
}

/// The file's bytes and text; `None` if it does not exist. A file that is not
/// UTF-8 is refused: rewriting it would change the characters we can't read.
fn read_config(p: &Path) -> anyhow::Result<Option<(Vec<u8>, String)>> {
    match std::fs::read(p) {
        Ok(b) => {
            let text = String::from_utf8(b.clone()).map_err(|_| anyhow::anyhow!("not UTF-8 text; left unchanged"))?;
            Ok(Some((b, text)))
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}

fn edit_file(p: &Path, exe: &Path) -> anyhow::Result<()> {
    let (old, text) = match read_config(p)? {
        Some((b, t)) => (Some(b), t),
        None => (None, String::new()),
    };
    let new = if is_toml(p) { merge_toml(&text, exe)? } else { merge_json(&text, exe)? };
    // Check what we are about to write before touching anything.
    if is_toml(p) {
        toml::from_str::<toml::Table>(&new)?;
    } else {
        serde_json::from_str::<serde_json::Value>(&new)?;
    }
    if let Some(b) = &old {
        std::fs::write(format!("{}.bak-nuchdesk", p.display()), b)?;
    }
    if let Some(dir) = p.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(p, new)?;
    if registered_command(p).is_none_or(|c| !same_path(&c, exe)) {
        anyhow::bail!("{} did not read back as expected", p.display());
    }
    Ok(())
}

/// Register Nuchdesk in a target. Returns the files written (empty when the
/// `claude` command did it).
pub fn connect(t: Target, env: &Env, exe: &Path) -> anyhow::Result<Vec<PathBuf>> {
    if status(t, env, exe) == Status::NotInstalled {
        anyhow::bail!("{} is not installed", t.label());
    }
    if let (Target::ClaudeCode, Some(cmd)) = (t, &env.claude_cmd) {
        let run = |args: &[&str]| std::process::Command::new(cmd).args(args).output();
        let _ = run(&["mcp", "remove", "--scope", "user", "nuchdesk"]);
        let out = run(&["mcp", "add", "--scope", "user", "nuchdesk", "--", &exe.to_string_lossy()])?;
        if !out.status.success() {
            anyhow::bail!("claude mcp add failed: {}", String::from_utf8_lossy(&out.stderr).trim());
        }
        return Ok(vec![]);
    }
    let files = config_files(t, env);
    // Parse everything first so one bad file stops before any is changed.
    for f in &files {
        let checked = read_config(f).and_then(|t| match t {
            Some((_, text)) if is_toml(f) => merge_toml(&text, exe).map(|_| ()),
            Some((_, text)) => merge_json(&text, exe).map(|_| ()),
            None => Ok(()),
        });
        checked.map_err(|e| anyhow::anyhow!("{}: {e}", f.display()))?;
    }
    for f in &files {
        edit_file(f, exe).map_err(|e| anyhow::anyhow!("{}: {e}", f.display()))?;
    }
    Ok(files)
}

/// After `connect` wrote `files` itself: must the user close the app before
/// reopening it? A running Claude Code rewrites ~/.claude.json from memory
/// and would drop the new entry.
pub fn close_app_first(t: Target, files: &[PathBuf]) -> bool {
    t == Target::ClaudeCode && !files.is_empty()
}

/// An exe in Downloads or a temp folder may be deleted later, breaking the registration.
pub fn risky_location(exe: &Path, env: &Env) -> bool {
    let p = exe.to_string_lossy().to_lowercase();
    let under = |d: &Path| !d.as_os_str().is_empty() && p.starts_with(&d.to_string_lossy().to_lowercase());
    under(&env.home.join("Downloads")) || under(&std::env::temp_dir()) || p.contains(r"\temp\")
}
