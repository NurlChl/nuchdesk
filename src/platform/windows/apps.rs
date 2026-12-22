//! Starting apps and moving their windows.

use crate::core::model::{AppOp, Rect};
use std::path::{Path, PathBuf};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::Shell::{SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SHELLEXECUTEINFOW, ShellExecuteExW};
use windows::Win32::UI::WindowsAndMessaging::{
    PostMessageW, SW_MAXIMIZE, SW_MINIMIZE, SW_RESTORE, SW_SHOWNORMAL, SWP_NOZORDER, SetWindowPos, ShowWindow,
    WM_CLOSE,
};
use windows::core::{HSTRING, PCWSTR, w};

/// The Start Menu shortcut that best matches `query`: exact name, then
/// starts-with, then contains (case-insensitive); ties go to the shortest path.
pub fn best_shortcut(query: &str, candidates: &[PathBuf]) -> Option<PathBuf> {
    let q = query.to_lowercase();
    candidates
        .iter()
        .filter_map(|p| {
            let stem = p.file_stem()?.to_string_lossy().to_lowercase();
            let rank = if stem == q {
                0
            } else if stem.starts_with(&q) {
                1
            } else if stem.contains(&q) {
                2
            } else {
                return None;
            };
            Some((rank, p.as_os_str().len(), p))
        })
        .min_by_key(|(rank, len, _)| (*rank, *len))
        .map(|(_, _, p)| p.clone())
}

fn shortcuts(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for e in entries.flatten() {
        let p = e.path();
        if p.is_dir() {
            shortcuts(&p, out);
        } else if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("lnk")) {
            out.push(p);
        }
    }
}

fn start_menu_shortcuts() -> Vec<PathBuf> {
    let mut out = Vec::new();
    for var in ["APPDATA", "ProgramData"] {
        if let Some(base) = std::env::var_os(var) {
            shortcuts(&PathBuf::from(base).join(r"Microsoft\Windows\Start Menu\Programs"), &mut out);
        }
    }
    out
}

/// Open without Windows showing its own error dialog when the target is unknown.
fn shell_open(target: &str) -> bool {
    let file = HSTRING::from(target);
    let mut info = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_FLAG_NO_UI | SEE_MASK_NOASYNC,
        lpVerb: w!("open"),
        lpFile: PCWSTR(file.as_ptr()),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    unsafe { ShellExecuteExW(&mut info).is_ok() }
}

/// Open an app by name (notepad, calc, a path, a URL) or by Start Menu name.
pub fn launch(name: &str) -> anyhow::Result<()> {
    if shell_open(name) {
        return Ok(());
    }
    // A saved path may be gone after an update: fall back to the app's name.
    let name = Path::new(name).file_stem().and_then(|s| s.to_str()).unwrap_or(name);
    let lnk = best_shortcut(name, &start_menu_shortcuts())
        .ok_or_else(|| anyhow::anyhow!("no app named '{name}' (not a command, path, or Start Menu item)"))?;
    anyhow::ensure!(shell_open(&lnk.to_string_lossy()), "Windows could not open {}", lnk.display());
    Ok(())
}

/// What `launch` needs to start this window's app again: the Store app id, or the exe path.
pub fn app_of(handle: u64) -> Option<String> {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::Storage::Packaging::Appx::GetApplicationUserModelId;
    use windows::Win32::System::Threading::{OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW};
    use windows::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId;
    use windows::core::PWSTR;
    unsafe {
        let mut pid = 0u32;
        GetWindowThreadProcessId(HWND(handle as *mut _), Some(&mut pid));
        let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let id = GetApplicationUserModelId(p, &mut len, Some(PWSTR(buf.as_mut_ptr())));
        let out = if id.0 == 0 && len > 1 {
            Some(format!(r"shell:AppsFolder\{}", String::from_utf16_lossy(&buf[..len as usize - 1])))
        } else {
            len = buf.len() as u32;
            QueryFullProcessImageNameW(p, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len)
                .is_ok()
                .then(|| String::from_utf16_lossy(&buf[..len as usize]))
        };
        let _ = CloseHandle(p);
        // Every Store window belongs to this host; starting it opens nothing.
        out.filter(|o| !o.to_lowercase().ends_with("applicationframehost.exe"))
    }
}

pub fn window_op(handle: u64, op: AppOp, rect: Option<Rect>) -> anyhow::Result<()> {
    let h = HWND(handle as *mut _);
    unsafe {
        match op {
            AppOp::Launch => anyhow::bail!("launch takes a name, not a window"),
            AppOp::Focus => return super::windows_list::focus(handle),
            AppOp::Min => {
                let _ = ShowWindow(h, SW_MINIMIZE);
            }
            AppOp::Max => {
                let _ = ShowWindow(h, SW_MAXIMIZE);
            }
            AppOp::Restore => {
                let _ = ShowWindow(h, SW_RESTORE);
            }
            AppOp::Move => {
                let r = rect.ok_or_else(|| anyhow::anyhow!("move needs rect {{x,y,w,h}}"))?;
                let _ = ShowWindow(h, SW_RESTORE);
                SetWindowPos(h, None, r.x, r.y, r.w, r.h, SWP_NOZORDER)?;
            }
            AppOp::Close => PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0))?,
        }
    }
    Ok(())
}
