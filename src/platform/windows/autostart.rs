//! "Start with Windows": a value under HKCU\...\Run that opens the app. The
//! Store copy has a startup task instead.

use std::path::Path;
use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::System::Registry::*;
use windows::core::HSTRING;

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const NAME: &str = "Nuchdesk";

pub fn enabled_at(key: &str, name: &str) -> bool {
    let (k, n) = (HSTRING::from(key), HSTRING::from(name));
    unsafe { RegGetValueW(HKEY_CURRENT_USER, &k, &n, RRF_RT_REG_SZ, None, None, None) == ERROR_SUCCESS }
}

/// `Some(exe)` sets the value to `"<exe>" --app --tray`; `None` removes it.
pub fn set_at(key: &str, name: &str, exe: Option<&Path>) -> anyhow::Result<()> {
    let (k, n) = (HSTRING::from(key), HSTRING::from(name));
    let r = unsafe {
        match exe {
            Some(exe) => {
                let data: Vec<u16> = format!("\"{}\" --app --tray", exe.display()).encode_utf16().chain([0]).collect();
                RegSetKeyValueW(HKEY_CURRENT_USER, &k, &n, REG_SZ.0, Some(data.as_ptr() as *const _), (data.len() * 2) as u32)
            }
            None => match RegDeleteKeyValueW(HKEY_CURRENT_USER, &k, &n) {
                r if r == windows::Win32::Foundation::ERROR_FILE_NOT_FOUND => ERROR_SUCCESS,
                r => r,
            },
        }
    };
    anyhow::ensure!(r == ERROR_SUCCESS, "could not change start-with-Windows ({})", r.0);
    Ok(())
}

pub fn enabled() -> bool {
    if super::package::is_store() {
        return super::package::autostart_enabled();
    }
    enabled_at(RUN_KEY, NAME)
}

pub fn set(on: bool) -> anyhow::Result<()> {
    if super::package::is_store() {
        return super::package::set_autostart(on);
    }
    let exe = std::env::current_exe()?;
    set_at(RUN_KEY, NAME, on.then_some(exe.as_path()))
}

/// Point an existing start-with-Windows entry at another copy.
pub fn set_exe(exe: &Path) -> anyhow::Result<()> {
    set_at(RUN_KEY, NAME, Some(exe))
}

/// For tests only: remove a scratch key under HKCU\Software\NuchdeskTest*.
pub fn delete_key(key: &str) {
    if key.starts_with(r"Software\NuchdeskTest") {
        let k = HSTRING::from(key);
        unsafe {
            let _ = RegDeleteTreeW(HKEY_CURRENT_USER, &k);
            let _ = RegDeleteKeyW(HKEY_CURRENT_USER, &k);
        }
    }
}
