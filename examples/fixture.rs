//! A small window that live tests drive instead of the user's own apps.
//! Title: "Nuchdesk Fixture <pid>". Holds an edit box, a button that counts
//! presses into a label, a checkbox, and a canvas that draws its own text the
//! way games do. Clicking the canvas plays a 0.6 s animation, then shows the next level.

#![windows_subsystem = "windows"]

#[cfg(windows)]
fn main() {
    use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::WindowsAndMessaging::*;
    use windows::core::{PCWSTR, w};

    use std::sync::atomic::{AtomicPtr, AtomicU32, Ordering};
    static LABEL: AtomicPtr<core::ffi::c_void> = AtomicPtr::new(std::ptr::null_mut());
    static PRESSES: AtomicU32 = AtomicU32::new(0);
    const ID_BUTTON: usize = 1;

    extern "system" fn proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        unsafe {
            match msg {
                WM_COMMAND if (wp.0 & 0xffff) == ID_BUTTON => {
                    let n = PRESSES.fetch_add(1, Ordering::SeqCst) + 1;
                    let text: Vec<u16> = format!("pressed {n}\0").encode_utf16().collect();
                    let _ = SetWindowTextW(HWND(LABEL.load(Ordering::SeqCst)), PCWSTR(text.as_ptr()));
                    LRESULT(0)
                }
                WM_DESTROY => {
                    PostQuitMessage(0);
                    LRESULT(0)
                }
                _ => DefWindowProcW(h, msg, wp, lp),
            }
        }
    }

    static LEVEL: AtomicU32 = AtomicU32::new(1);
    static TICKS: AtomicU32 = AtomicU32::new(0);

    extern "system" fn canvas(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        use windows::Win32::Foundation::{COLORREF, RECT};
        use windows::Win32::Graphics::Gdi::*;
        unsafe {
            match msg {
                WM_LBUTTONDOWN => {
                    TICKS.store(12, Ordering::SeqCst);
                    SetTimer(Some(h), 1, 50, None);
                    LRESULT(0)
                }
                WM_TIMER => {
                    if TICKS.fetch_sub(1, Ordering::SeqCst) == 1 {
                        let _ = KillTimer(Some(h), 1);
                        LEVEL.fetch_add(1, Ordering::SeqCst);
                    }
                    let _ = InvalidateRect(Some(h), None, true);
                    LRESULT(0)
                }
                WM_PAINT => {
                    let mut ps = PAINTSTRUCT::default();
                    let dc = BeginPaint(h, &mut ps);
                    let mut r = RECT::default();
                    let _ = GetClientRect(h, &mut r);
                    let bg = CreateSolidBrush(COLORREF(0x0040_2020));
                    FillRect(dc, &r, bg);
                    let _ = DeleteObject(bg.into());
                    SetBkMode(dc, TRANSPARENT);
                    SetTextColor(dc, COLORREF(0x00FF_FFFF));
                    let font = CreateFontW(20, 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, CLEARTYPE_QUALITY, 0, w!("Segoe UI"));
                    let old = SelectObject(dc, font.into());
                    let ticks = TICKS.load(Ordering::SeqCst) as i32;
                    let put = |x: i32, y: i32, t: String| {
                        let t: Vec<u16> = t.encode_utf16().collect();
                        let _ = TextOutW(dc, x, y, &t);
                    };
                    if ticks > 0 {
                        let bar = RECT { left: 20, top: 60, right: 20 + (12 - ticks) * 35, bottom: 120 };
                        FillRect(dc, &bar, HBRUSH(GetStockObject(WHITE_BRUSH).0));
                    } else {
                        put(20, 20, format!("Welcome to level {}", LEVEL.load(Ordering::SeqCst)));
                        put(20, 140, "Start game".into());
                        put(300, 140, "Settings".into());
                    }
                    SelectObject(dc, old);
                    let _ = DeleteObject(font.into());
                    let _ = EndPaint(h, &ps);
                    LRESULT(0)
                }
                _ => DefWindowProcW(h, msg, wp, lp),
            }
        }
    }

    unsafe {
        let inst = GetModuleHandleW(None).unwrap().into();
        let class = w!("NuchdeskFixture");
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(proc),
            hInstance: inst,
            lpszClassName: class,
            hbrBackground: windows::Win32::Graphics::Gdi::HBRUSH((5 + 1) as *mut _),
            ..Default::default()
        });
        let title: Vec<u16> = format!("Nuchdesk Fixture {}\0", std::process::id()).encode_utf16().collect();
        let main = CreateWindowExW(
            Default::default(),
            class,
            PCWSTR(title.as_ptr()),
            WS_OVERLAPPEDWINDOW | WS_VISIBLE,
            100,
            40,
            520,
            560,
            None,
            None,
            Some(inst),
            None,
        )
        .unwrap();
        let child = |cls: PCWSTR, text: PCWSTR, style: u32, x, y, w, h, id: usize| {
            CreateWindowExW(
                Default::default(),
                cls,
                text,
                WINDOW_STYLE(WS_CHILD.0 | WS_VISIBLE.0 | style),
                x,
                y,
                w,
                h,
                Some(main),
                Some(HMENU(id as *mut _)),
                Some(inst),
                None,
            )
            .unwrap()
        };
        child(w!("STATIC"), w!("Notes:"), 0, 10, 10, 200, 20, 10);
        child(
            w!("EDIT"),
            w!(""),
            (WS_BORDER.0 | WS_VSCROLL.0) | (ES_MULTILINE | ES_WANTRETURN | ES_AUTOVSCROLL) as u32,
            10,
            32,
            480,
            150,
            11,
        );
        child(w!("BUTTON"), w!("Press me"), BS_PUSHBUTTON as u32, 10, 195, 120, 32, ID_BUTTON);
        let label = child(w!("STATIC"), w!("pressed 0"), 0, 150, 202, 200, 20, 12);
        LABEL.store(label.0, Ordering::SeqCst);
        child(w!("BUTTON"), w!("Remember"), BS_AUTOCHECKBOX as u32, 10, 240, 200, 24, 13);
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(canvas),
            hInstance: inst,
            lpszClassName: w!("NuchdeskCanvas"),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            ..Default::default()
        });
        child(w!("NuchdeskCanvas"), w!(""), 0, 10, 280, 480, 220, 14);
        let _ = SetForegroundWindow(main);

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

#[cfg(not(windows))]
fn main() {}
