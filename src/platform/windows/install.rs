//! Install like any desktop app: Start menu and desktop shortcuts and an entry
//! under "Installed apps", in a folder the user chooses.

use std::path::{Path, PathBuf};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree, IPersistFile};
use windows::Win32::System::Registry::*;
use windows::Win32::UI::Shell::{
    FOLDERID_Desktop, FOLDERID_Programs, FOS_FORCEFILESYSTEM, FOS_PICKFOLDERS, FileOpenDialog, IFileOpenDialog, IShellItem, IShellLinkW,
    KF_FLAG_DEFAULT, SHCreateItemFromParsingName, SHGetKnownFolderPath, SIGDN_FILESYSPATH, ShellLink,
};
use windows::core::{HSTRING, Interface};

const UNINSTALL_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Nuchdesk";
const LINK: &str = "Nuchdesk.lnk";

fn folder(id: &windows::core::GUID) -> anyhow::Result<PathBuf> {
    unsafe {
        let p = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None)?;
        let path = p.to_string().map(PathBuf::from);
        CoTaskMemFree(Some(p.0 as *const _));
        Ok(path?)
    }
}

/// Write a shortcut to `exe` that opens the app.
pub fn shortcut(link: &Path, exe: &Path) -> anyhow::Result<()> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let l: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        l.SetPath(&HSTRING::from(exe))?;
        l.SetArguments(windows::core::w!("--app"))?;
        l.SetDescription(windows::core::w!("Nuchdesk"))?;
        if let Some(dir) = exe.parent() {
            l.SetWorkingDirectory(&HSTRING::from(dir))?;
        }
        l.cast::<IPersistFile>()?.Save(&HSTRING::from(link), true)?;
    }
    Ok(())
}

pub fn installed() -> bool {
    folder(&FOLDERID_Programs).is_ok_and(|d| d.join(LINK).is_file())
}

fn set_text(name: &str, value: &str) -> anyhow::Result<()> {
    let data: Vec<u16> = value.encode_utf16().chain([0]).collect();
    let r = unsafe {
        RegSetKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(UNINSTALL_KEY), &HSTRING::from(name), REG_SZ.0, Some(data.as_ptr() as *const _), (data.len() * 2) as u32)
    };
    anyhow::ensure!(r.0 == 0, "could not write the uninstall entry ({})", r.0);
    Ok(())
}

/// Where a new install is suggested: the user's own programs folder.
fn suggested() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("Programs"))
}

/// The folder offered on the setup page: where it is installed now, or a new one.
pub fn default_folder() -> PathBuf {
    match installed_exe().and_then(|e| e.parent().map(Path::to_path_buf)) {
        Some(d) => d,
        None => suggested().unwrap_or_default().join("Nuchdesk"),
    }
}

/// The exe the last install pointed at.
pub fn installed_exe() -> Option<PathBuf> {
    let (k, n) = (HSTRING::from(UNINSTALL_KEY), HSTRING::from("DisplayIcon"));
    let mut buf = [0u16; 600];
    let mut len = (buf.len() * 2) as u32;
    let r = unsafe { RegGetValueW(HKEY_CURRENT_USER, &k, &n, RRF_RT_REG_SZ, None, Some(buf.as_mut_ptr() as *mut _), Some(&mut len)) };
    (r.0 == 0).then(|| PathBuf::from(String::from_utf16_lossy(&buf[..(len as usize / 2).saturating_sub(1)])))
}

/// Whether `exe` is the installed copy, and not another one that was opened.
pub fn is_installed_copy(exe: &Path, installed: Option<&Path>) -> bool {
    installed.is_some_and(|i| i.as_os_str().eq_ignore_ascii_case(exe.as_os_str()))
}

/// Keep "Installed apps" right after an update of the installed copy, `exe`.
pub fn note_version(exe: &Path, version: &str) {
    if is_installed_copy(exe, installed_exe().as_deref()) {
        let _ = set_text("DisplayVersion", version);
    }
}

/// The "choose a folder" window. `None` when the user cancels.
pub fn pick_folder(title: &str) -> Option<PathBuf> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let d: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        d.SetOptions(d.GetOptions().ok()? | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM).ok()?;
        d.SetTitle(&HSTRING::from(title)).ok()?;
        if let Some(start) = suggested().filter(|p| p.is_dir() || std::fs::create_dir_all(p).is_ok()) {
            if let Ok(item) = SHCreateItemFromParsingName::<_, _, IShellItem>(&HSTRING::from(start.as_path()), None) {
                let _ = d.SetFolder(&item);
            }
        }
        d.Show(None).ok()?;
        let name = d.GetResult().ok()?.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let path = name.to_string().ok().map(PathBuf::from);
        CoTaskMemFree(Some(name.0 as *const _));
        path
    }
}

/// The folder Nuchdesk goes into when the user picked `chosen`.
pub fn target_in(chosen: &Path) -> PathBuf {
    let named = chosen.file_name().is_some_and(|n| n.eq_ignore_ascii_case("nuchdesk"));
    if named { chosen.to_path_buf() } else { chosen.join("Nuchdesk") }
}

/// Copy the exe and the saved skills into `dir`, leaving the originals.
pub fn place(exe: &Path, dir: &Path) -> anyhow::Result<PathBuf> {
    let to = dir.join("nuchdesk.exe");
    if exe.parent().is_some_and(|p| p == dir) {
        return Ok(exe.to_path_buf());
    }
    let why = |e| anyhow::anyhow!("cannot write to {} ({e}); choose a folder of your own", dir.display());
    std::fs::create_dir_all(dir).map_err(why)?;
    // Moving the old one aside works even while it runs.
    let bytes = std::fs::read(exe)?;
    crate::update::swap(&to, &bytes).map_err(|e| anyhow::anyhow!("cannot write to {} ({e}); choose a folder of your own", dir.display()))?;
    let old = exe.with_file_name("skills");
    if let Ok(files) = std::fs::read_dir(old) {
        let new = dir.join("skills");
        std::fs::create_dir_all(&new).map_err(why)?;
        for f in files.flatten().filter(|f| f.path().is_file()) {
            let dest = new.join(f.file_name());
            // Never over a skill that is already there.
            if !dest.exists() {
                std::fs::copy(f.path(), dest).map_err(why)?;
            }
        }
    }
    Ok(to)
}

/// Install into `dir`; without one, where the exe is (or the suggested folder
/// if that one gets cleaned up). Returns the exe the shortcuts point at.
pub fn install(dir: Option<&Path>) -> anyhow::Result<PathBuf> {
    let mut exe = std::env::current_exe()?;
    match dir {
        Some(d) => exe = place(&exe, d)?,
        None if crate::connect::risky_location(&exe, &crate::connect::Env::from_system()) => {
            let d = suggested().ok_or_else(|| anyhow::anyhow!("no LOCALAPPDATA"))?.join("Nuchdesk");
            exe = place(&exe, &d)?;
        }
        None => {}
    }
    shortcut(&folder(&FOLDERID_Programs)?.join(LINK), &exe)?;
    shortcut(&folder(&FOLDERID_Desktop)?.join(LINK), &exe)?;
    let quoted = format!("\"{}\"", exe.display());
    set_text("DisplayName", "Nuchdesk")?;
    set_text("DisplayVersion", env!("CARGO_PKG_VERSION"))?;
    set_text("DisplayIcon", &exe.display().to_string())?;
    set_text("Publisher", "NurlChl")?;
    set_text("UninstallString", &format!("{quoted} --uninstall"))?;
    Ok(exe)
}

/// Removes what `install` added. The exe and the user's skills stay.
pub fn uninstall() -> anyhow::Result<()> {
    for id in [&FOLDERID_Programs, &FOLDERID_Desktop] {
        let link = folder(id)?.join(LINK);
        if link.is_file() {
            std::fs::remove_file(link)?;
        }
    }
    unsafe {
        let _ = RegDeleteKeyW(HKEY_CURRENT_USER, &HSTRING::from(UNINSTALL_KEY));
    }
    let _ = super::autostart::set(false);
    Ok(())
}
