use crate::core::model::{Rect, ScreenInfo, WinInfo};
use windows::core::BOOL;
use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND, LPARAM, RECT, TRUE};
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute};
use windows::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO,
    MONITOR_DEFAULTTONEAREST, MonitorFromWindow,
};
use windows::Win32::Security::{GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation};
use windows::Win32::System::Threading::{
    GetCurrentProcess, GetCurrentProcessId, OpenProcess, OpenProcessToken,
    PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GWL_EXSTYLE, MONITORINFOF_PRIMARY, GetForegroundWindow, GetWindowLongW, GetWindowRect,
    GetWindowTextLengthW, GetWindowTextW, GetWindowThreadProcessId, IsIconic, IsWindowVisible,
    WS_EX_TOOLWINDOW,
};
use windows::core::PWSTR;

fn rect(r: RECT) -> Rect {
    Rect { x: r.left, y: r.top, w: r.right - r.left, h: r.bottom - r.top }
}

fn monitors() -> Vec<HMONITOR> {
    unsafe extern "system" fn cb(m: HMONITOR, _: HDC, _: *mut RECT, data: LPARAM) -> BOOL {
        unsafe { (*(data.0 as *mut Vec<HMONITOR>)).push(m) };
        TRUE
    }
    let mut list: Vec<HMONITOR> = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(cb), LPARAM(&mut list as *mut _ as isize));
    }
    list
}

pub fn screens() -> anyhow::Result<Vec<ScreenInfo>> {
    let mut out = Vec::new();
    let mut list = monitors();
    // Primary first, so "screen 1" is always the main display.
    list.sort_by_key(|m| !is_primary(*m));
    for (i, m) in list.into_iter().enumerate() {
        let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        unsafe { GetMonitorInfoW(m, &mut info).ok()? };
        let (mut dx, mut dy) = (96u32, 96u32);
        unsafe {
            let _ = GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
        }
        out.push(ScreenInfo {
            index: i + 1,
            rect: rect(info.rcMonitor),
            work: rect(info.rcWork),
            scale_pct: dx * 100 / 96,
            primary: info.dwFlags & MONITORINFOF_PRIMARY != 0,
        });
    }
    Ok(out)
}

fn is_primary(m: HMONITOR) -> bool {
    let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    unsafe { GetMonitorInfoW(m, &mut info).as_bool() && info.dwFlags & MONITORINFOF_PRIMARY != 0 }
}

/// 1-based index of the screen a window is mostly on, matching `screens()`.
pub fn screen_of(hwnd: HWND) -> usize {
    let m = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) };
    let mut list = monitors();
    list.sort_by_key(|m| !is_primary(*m));
    list.iter().position(|x| *x == m).map_or(1, |i| i + 1)
}

fn title(hwnd: HWND) -> String {
    unsafe {
        let len = GetWindowTextLengthW(hwnd);
        if len <= 0 {
            return String::new();
        }
        let mut buf = vec![0u16; len as usize + 1];
        let n = GetWindowTextW(hwnd, &mut buf);
        String::from_utf16_lossy(&buf[..n as usize])
    }
}

fn cloaked(hwnd: HWND) -> bool {
    let mut v: u32 = 0;
    unsafe {
        DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED, &mut v as *mut _ as *mut _, 4).is_ok() && v != 0
    }
}

fn token_elevated(process: HANDLE) -> Option<bool> {
    unsafe {
        let mut token = HANDLE::default();
        OpenProcessToken(process, TOKEN_QUERY, &mut token).ok()?;
        let mut e = TOKEN_ELEVATION::default();
        let mut len = 0u32;
        let r = GetTokenInformation(
            token,
            TokenElevation,
            Some(&mut e as *mut _ as *mut _),
            std::mem::size_of::<TOKEN_ELEVATION>() as u32,
            &mut len,
        );
        let _ = CloseHandle(token);
        r.ok()?;
        Some(e.TokenIsElevated != 0)
    }
}

/// Exe name, and whether the process is elevated while Nuchdesk is not.
fn process_info(pid: u32, self_elevated: bool) -> (String, bool) {
    unsafe {
        let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            // We cannot even query it: treat as out of reach.
            return (String::from("?"), !self_elevated);
        };
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let exe = if QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len).is_ok() {
            let full = String::from_utf16_lossy(&buf[..len as usize]);
            full.rsplit('\\').next().unwrap_or(&full).to_string()
        } else {
            String::from("?")
        };
        let elevated = !self_elevated && token_elevated(h).unwrap_or(true);
        let _ = CloseHandle(h);
        (exe, elevated)
    }
}

pub fn self_elevated() -> bool {
    token_elevated(unsafe { GetCurrentProcess() }).unwrap_or(false)
}

pub fn win_info(hwnd: HWND, self_elev: bool, fg: HWND) -> WinInfo {
    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    let (exe, elevated) = process_info(pid, self_elev);
    let mut r = RECT::default();
    unsafe {
        let _ = GetWindowRect(hwnd, &mut r);
    }
    WinInfo {
        handle: hwnd.0 as u64,
        title: title(hwnd),
        exe,
        pid,
        rect: rect(r),
        screen: screen_of(hwnd),
        minimized: unsafe { IsIconic(hwnd).as_bool() },
        focused: hwnd == fg,
        elevated,
    }
}

/// Visible top-level windows of `pid` that `windows` leaves out: menus, drop-down lists.
pub fn popups(pid: u32) -> Vec<WinInfo> {
    unsafe extern "system" fn cb(h: HWND, data: LPARAM) -> BOOL {
        unsafe { (*(data.0 as *mut Vec<HWND>)).push(h) };
        TRUE
    }
    let mut all: Vec<HWND> = Vec::new();
    unsafe {
        let _ = EnumWindows(Some(cb), LPARAM(&mut all as *mut _ as isize));
    }
    let fg = unsafe { GetForegroundWindow() };
    all.into_iter()
        .filter(|h| unsafe {
            let mut owner = 0u32;
            GetWindowThreadProcessId(*h, Some(&mut owner));
            owner == pid
                && IsWindowVisible(*h).as_bool()
                && !cloaked(*h)
                && (GetWindowTextLengthW(*h) == 0 || GetWindowLongW(*h, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW.0 != 0)
        })
        .map(|h| win_info(h, self_elevated(), fg))
        .filter(|w| w.rect.w > 8 && w.rect.h > 8)
        .collect()
}

pub fn windows() -> anyhow::Result<Vec<WinInfo>> {
    unsafe extern "system" fn cb(h: HWND, data: LPARAM) -> BOOL {
        unsafe { (*(data.0 as *mut Vec<HWND>)).push(h) };
        TRUE
    }
    let mut all: Vec<HWND> = Vec::new();
    unsafe { EnumWindows(Some(cb), LPARAM(&mut all as *mut _ as isize))? };
    let me = unsafe { GetCurrentProcessId() };
    let self_elev = self_elevated();
    let fg = unsafe { GetForegroundWindow() };
    let mut out = Vec::new();
    for h in all {
        unsafe {
            if !IsWindowVisible(h).as_bool() || cloaked(h) {
                continue;
            }
            if GetWindowLongW(h, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW.0 != 0 {
                continue;
            }
            if GetWindowTextLengthW(h) == 0 {
                continue;
            }
            let mut pid = 0u32;
            GetWindowThreadProcessId(h, Some(&mut pid));
            if pid == me {
                continue;
            }
        }
        out.push(win_info(h, self_elev, fg));
    }
    Ok(out)
}

pub fn foreground() -> Option<WinInfo> {
    let h = unsafe { GetForegroundWindow() };
    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(h, Some(&mut pid)) };
    (!h.0.is_null() && pid != unsafe { GetCurrentProcessId() }).then(|| {
        let w = win_info(h, self_elevated(), h);
        WinInfo { rect: visible_rect(h).unwrap_or(w.rect), ..w }
    })
}

/// The window without its invisible resize border, through which whatever is
/// behind it would show (and seem to change).
fn visible_rect(h: HWND) -> Option<Rect> {
    let mut r = RECT::default();
    unsafe { DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS, &mut r as *mut _ as *mut _, std::mem::size_of::<RECT>() as u32) }.ok()?;
    (r.right > r.left && r.bottom > r.top).then(|| Rect { x: r.left, y: r.top, w: r.right - r.left, h: r.bottom - r.top })
}

/// Bring a window to the front, restoring it if minimized.
pub fn focus(handle: u64) -> anyhow::Result<()> {
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, KEYBD_EVENT_FLAGS, SendInput, VK_MENU,
    };
    use windows::Win32::UI::WindowsAndMessaging::{BringWindowToTop, SW_RESTORE, SetForegroundWindow, ShowWindow};
    let h = HWND(handle as *mut _);
    unsafe {
        if IsIconic(h).as_bool() {
            let _ = ShowWindow(h, SW_RESTORE);
        }
        if GetForegroundWindow() == h {
            return Ok(());
        }
        // Windows only lets the process that last had input change the
        // foreground; a harmless Alt tap gives us that right.
        let alt = |f| INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VK_MENU, wScan: 0, dwFlags: f, time: 0, dwExtraInfo: 0 } },
        };
        SendInput(&[alt(KEYBD_EVENT_FLAGS(0)), alt(KEYEVENTF_KEYUP)], std::mem::size_of::<INPUT>() as i32);
        let _ = SetForegroundWindow(h);
        let _ = BringWindowToTop(h);
        let start = std::time::Instant::now();
        while GetForegroundWindow() != h {
            if start.elapsed().as_millis() > 300 {
                anyhow::bail!("Windows refused to bring the window to the front");
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        // Let the window take the keyboard before keys are sent.
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    Ok(())
}

/// The top-level window under a screen point (None for the desktop itself or our own windows).
pub fn window_at(p: crate::core::model::Point) -> Option<WinInfo> {
    use windows::Win32::Foundation::POINT;
    use windows::Win32::UI::WindowsAndMessaging::{GA_ROOT, GetAncestor, WindowFromPoint};
    unsafe {
        let h = WindowFromPoint(POINT { x: p.x, y: p.y });
        if h.0.is_null() {
            return None;
        }
        let root = GetAncestor(h, GA_ROOT);
        let mut pid = 0u32;
        GetWindowThreadProcessId(root, Some(&mut pid));
        if pid == GetCurrentProcessId() {
            return None;
        }
        Some(win_info(root, self_elevated(), GetForegroundWindow()))
    }
}
