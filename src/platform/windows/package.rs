//! The Microsoft Store copy of Nuchdesk (an MSIX package). Windows installs,
//! updates and removes it, and its folder changes with every version.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use windows::ApplicationModel::Activation::ActivationKind;
use windows::ApplicationModel::{AppInstance, StartupTask, StartupTaskState};
use windows::Win32::Foundation::{ERROR_SUCCESS, WIN32_ERROR};
use windows::Win32::Storage::Packaging::Appx::{GetCurrentApplicationUserModelId, GetCurrentPackagePath};
use windows::core::{HSTRING, PWSTR};

/// `TaskId` in packaging/AppxManifest.xml.
pub const STARTUP_TASK: &str = "NuchdeskStartup";
/// `Alias` in packaging/AppxManifest.xml.
pub const ALIAS: &str = "nuchdesk.exe";

fn text(call: unsafe fn(*mut u32, Option<PWSTR>) -> WIN32_ERROR) -> Option<String> {
    let mut buf = [0u16; 1024];
    let mut len = buf.len() as u32;
    let r = unsafe { call(&mut len, Some(PWSTR(buf.as_mut_ptr()))) };
    (r == ERROR_SUCCESS).then(|| String::from_utf16_lossy(&buf[..(len as usize).saturating_sub(1)]))
}

/// Whether `exe` belongs to the package in `folder`. An AI app from the Store
/// hands its own package on to the programs it starts, so having one is not
/// enough.
pub fn owns(folder: &Path, exe: &Path) -> bool {
    let low = |p: &Path| PathBuf::from(p.to_string_lossy().to_lowercase());
    !folder.as_os_str().is_empty() && low(exe).starts_with(low(folder))
}

/// Whether this is the Store copy.
pub fn is_store() -> bool {
    static STORE: OnceLock<bool> = OnceLock::new();
    *STORE.get_or_init(|| match (text(GetCurrentPackagePath), std::env::current_exe()) {
        (Some(folder), Ok(exe)) => owns(Path::new(&folder), &exe),
        _ => false,
    })
}

/// Where Windows puts the command of the Store copy; the same for every version.
pub fn alias_in(localappdata: &Path) -> PathBuf {
    localappdata.join("Microsoft").join("WindowsApps").join(ALIAS)
}

/// The path AI apps should start.
pub fn command_path() -> std::io::Result<PathBuf> {
    match crate::config::user_dir("LOCALAPPDATA") {
        Some(d) if is_store() => Ok(alias_in(&d)),
        _ => std::env::current_exe(),
    }
}

/// The name Windows shows notifications under, for the Store copy.
pub fn app_id() -> Option<String> {
    is_store().then(|| text(GetCurrentApplicationUserModelId)).flatten()
}

/// Whether "Start with Windows" started the Store copy, which gets no arguments.
pub fn started_at_sign_in() -> bool {
    is_store()
        && AppInstance::GetActivatedEventArgs().and_then(|a| a.Kind()).is_ok_and(|k| k == ActivationKind::StartupTask)
}

/// Run `f` on the startup task, off the window thread, which must not wait.
fn with_task<T: Send + 'static>(f: impl FnOnce(StartupTask) -> anyhow::Result<T> + Send + 'static) -> anyhow::Result<T> {
    std::thread::spawn(move || f(StartupTask::GetAsync(&HSTRING::from(STARTUP_TASK))?.join()?))
        .join()
        .map_err(|_| anyhow::anyhow!("could not read start-with-Windows"))?
}

fn is_on(s: StartupTaskState) -> bool {
    s == StartupTaskState::Enabled || s == StartupTaskState::EnabledByPolicy
}

pub fn autostart_enabled() -> bool {
    with_task(|t| Ok(is_on(t.State()?))).unwrap_or(false)
}

pub fn set_autostart(on: bool) -> anyhow::Result<()> {
    with_task(move |t| {
        if !on {
            t.Disable()?;
            return Ok(());
        }
        // Windows keeps a "no" the user gave in its own settings.
        let now = t.RequestEnableAsync()?.join()?;
        anyhow::ensure!(is_on(now), "Windows has this turned off: allow Nuchdesk in Settings > Apps > Startup");
        Ok(())
    })
}
