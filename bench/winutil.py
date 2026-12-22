"""Small Win32 helpers for the benchmark harness (focus, find and close windows we opened)."""
import ctypes, ctypes.wintypes as wt, time

user32 = ctypes.windll.user32
EnumProc = ctypes.WINFUNCTYPE(wt.BOOL, wt.HWND, wt.LPARAM)

def windows():
    out = {}
    def cb(h, _):
        if user32.IsWindowVisible(h):
            n = user32.GetWindowTextLengthW(h)
            if n:
                buf = ctypes.create_unicode_buffer(n + 1)
                user32.GetWindowTextW(h, buf, n + 1)
                out[h] = buf.value
        return True
    user32.EnumWindows(EnumProc(cb), 0)
    return out

def wait_new(before, needle, timeout=10):
    end = time.time() + timeout
    while time.time() < end:
        for h, t in windows().items():
            if h not in before and needle.lower() in t.lower():
                return h, t
        time.sleep(0.25)
    raise RuntimeError(f"no new window containing {needle!r}")

def focus(h):
    user32.ShowWindow(h, 9)  # SW_RESTORE
    user32.keybd_event(0x12, 0, 0, 0)  # Alt down/up lets us take the foreground
    user32.keybd_event(0x12, 0, 2, 0)
    user32.SetForegroundWindow(h)
    time.sleep(0.3)

def close(h):
    user32.PostMessageW(h, 0x0010, 0, 0)  # WM_CLOSE
