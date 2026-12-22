use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Deserialize, Serialize, Debug, Clone, PartialEq, Eq)]
#[serde(default)]
pub struct Config {
    /// Registers the `system` tool (PowerShell, files, registry, processes).
    pub enable_system: bool,
    /// Exe names Nuchdesk must never read or touch (case-insensitive).
    pub deny_apps: Vec<String>,
    /// When non-empty, only these exe names may be read or touched.
    pub allow_apps: Vec<String>,
    /// Write every action to the local action log.
    pub log: bool,
    /// Show the small status popup while the AI works.
    pub popup: bool,
    /// Ignore the user's mouse and keyboard while the AI works.
    pub lock_input: bool,
    /// Send a picture along with every `look` and `act` of a window.
    pub pictures: bool,
    /// Ask before risky actions; false is "auto" mode.
    pub ask_first: bool,
    /// Ask GitHub now and then whether a newer version is out.
    pub check_updates: bool,
    /// Remember what worked and make skills from it.
    pub learn: bool,
}

impl Default for Config {
    fn default() -> Self {
        Config { enable_system: false, deny_apps: vec![], allow_apps: vec![], log: true, popup: true, lock_input: true, pictures: false, ask_first: true, check_updates: true, learn: true }
    }
}

/// APPDATA, LOCALAPPDATA or ProgramData. Some AI apps start their servers without these
/// variables; asking Windows then keeps the user's blocked apps in force.
pub fn user_dir(var: &str) -> Option<PathBuf> {
    std::env::var_os(var).filter(|v| !v.is_empty()).map(PathBuf::from).or_else(|| known_dir(var))
}

#[cfg(windows)]
pub fn known_dir(var: &str) -> Option<PathBuf> {
    use windows::Win32::System::Com::CoTaskMemFree;
    use windows::Win32::UI::Shell::{FOLDERID_LocalAppData, FOLDERID_ProgramData, FOLDERID_RoamingAppData, KF_FLAG_DEFAULT, SHGetKnownFolderPath};
    let id = match var {
        "APPDATA" => FOLDERID_RoamingAppData,
        "LOCALAPPDATA" => FOLDERID_LocalAppData,
        "ProgramData" => FOLDERID_ProgramData,
        _ => return None,
    };
    unsafe {
        let p = SHGetKnownFolderPath(&id, KF_FLAG_DEFAULT, None).ok()?;
        let path = p.to_string().ok().map(PathBuf::from);
        CoTaskMemFree(Some(p.0 as *const _));
        path
    }
}

#[cfg(not(windows))]
pub fn known_dir(_var: &str) -> Option<PathBuf> {
    None
}

pub fn default_path() -> Option<PathBuf> {
    user_dir("APPDATA").map(|d| d.join("Nuchdesk").join("config.toml"))
}

/// A missing file means defaults; a malformed one is an error.
pub fn load(path: Option<&Path>) -> anyhow::Result<Config> {
    let path = match path.map(Path::to_path_buf).or_else(default_path) {
        Some(p) => p,
        None => return Ok(Config::default()),
    };
    match std::fs::read_to_string(&path) {
        Ok(text) => Ok(toml::from_str(&text)
            .map_err(|e| anyhow::anyhow!("config {}: {e}", path.display()))?),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Config::default()),
        Err(e) => Err(e.into()),
    }
}

/// Write the settings, keeping comments and any other keys in the file.
pub fn save(path: &Path, cfg: &Config) -> anyhow::Result<()> {
    let text = match std::fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(e.into()),
    };
    let mut doc: toml_edit::DocumentMut = text.parse().map_err(|e| anyhow::anyhow!("config {}: {e}", path.display()))?;
    let list = |v: &[String]| {
        let mut a = toml_edit::Array::new();
        v.iter().for_each(|s| a.push(s.as_str()));
        toml_edit::value(a)
    };
    let keep = |doc: &mut toml_edit::DocumentMut, k: &str, v: toml_edit::Item| {
        match doc.get_mut(k).and_then(|i| i.as_value_mut()) {
            // Keep the comment after the value.
            Some(old) => {
                let decor = old.decor().clone();
                if let Some(mut nv) = v.into_value().ok() {
                    *nv.decor_mut() = decor;
                    *old = nv;
                }
            }
            None => doc[k] = v,
        }
    };
    keep(&mut doc, "enable_system", toml_edit::value(cfg.enable_system));
    keep(&mut doc, "deny_apps", list(&cfg.deny_apps));
    keep(&mut doc, "allow_apps", list(&cfg.allow_apps));
    keep(&mut doc, "log", toml_edit::value(cfg.log));
    keep(&mut doc, "popup", toml_edit::value(cfg.popup));
    keep(&mut doc, "lock_input", toml_edit::value(cfg.lock_input));
    keep(&mut doc, "pictures", toml_edit::value(cfg.pictures));
    keep(&mut doc, "ask_first", toml_edit::value(cfg.ask_first));
    keep(&mut doc, "check_updates", toml_edit::value(cfg.check_updates));
    keep(&mut doc, "learn", toml_edit::value(cfg.learn));
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(path, doc.to_string())?;
    Ok(())
}
