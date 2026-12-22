//! UI Automation, run on one dedicated MTA thread. COM objects never leave it.

use crate::core::model::{Flags, Node, Rect};
use std::collections::HashMap;
use std::sync::mpsc::{Sender, channel};
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
};
use windows::Win32::System::Variant::{
    VARIANT, VT_BSTR, VT_R8, VariantClear, VariantGetElementCount, VariantToBoolean, VariantToInt32,
    VariantToInt32Array,
};
use windows::Win32::UI::Accessibility::*;

type Job = Box<dyn FnOnce(&mut Uia) + Send>;

/// Handle to the UI Automation thread. Cheap to share.
pub struct UiaThread {
    tx: Sender<Job>,
}

impl UiaThread {
    pub fn start() -> anyhow::Result<UiaThread> {
        let (tx, rx) = channel::<Job>();
        let (ready_tx, ready_rx) = channel::<Result<(), String>>();
        std::thread::Builder::new().name("uia".into()).spawn(move || {
            let mut uia = match Uia::new() {
                Ok(u) => {
                    let _ = ready_tx.send(Ok(()));
                    u
                }
                Err(e) => {
                    let _ = ready_tx.send(Err(e.to_string()));
                    return;
                }
            };
            while let Ok(job) = rx.recv() {
                job(&mut uia);
            }
        })?;
        ready_rx.recv()?.map_err(|e| anyhow::anyhow!("UI Automation unavailable: {e}"))?;
        Ok(UiaThread { tx })
    }

    /// Run `f` on the UI Automation thread and wait for its result.
    pub fn call<R: Send + 'static>(&self, f: impl FnOnce(&mut Uia) -> R + Send + 'static) -> anyhow::Result<R> {
        let (tx, rx) = channel();
        self.tx
            .send(Box::new(move |u| {
                let _ = tx.send(f(u));
            }))
            .map_err(|_| anyhow::anyhow!("UI Automation thread stopped"))?;
        Ok(rx.recv()?)
    }
}

pub struct Uia {
    auto: IUIAutomation2,
    cache: IUIAutomationCacheRequest,
    /// Live elements from the last read of each window, for acting on them.
    elems: HashMap<u64, HashMap<Vec<i32>, IUIAutomationElement>>,
}

const PROPS: &[UIA_PROPERTY_ID] = &[
    UIA_RuntimeIdPropertyId,
    UIA_NamePropertyId,
    UIA_ControlTypePropertyId,
    UIA_BoundingRectanglePropertyId,
    UIA_IsEnabledPropertyId,
    UIA_HasKeyboardFocusPropertyId,
    UIA_IsOffscreenPropertyId,
    UIA_IsPasswordPropertyId,
    UIA_ValueValuePropertyId, UIA_RangeValueValuePropertyId,
    UIA_ToggleToggleStatePropertyId,
    UIA_ExpandCollapseExpandCollapseStatePropertyId,
    UIA_SelectionItemIsSelectedPropertyId,
];

const DOC_TEXT_MAX: i32 = 2000;

fn rect(r: RECT) -> Rect {
    Rect { x: r.left, y: r.top, w: r.right - r.left, h: r.bottom - r.top }
}

/// Short role names shown to the AI.
pub fn role(ct: i32) -> &'static str {
    match ct {
        50000 => "button",
        50001 => "calendar",
        50002 => "check",
        50003 => "combo",
        50004 => "edit",
        50005 => "link",
        50006 => "image",
        50007 => "item",
        50008 => "list",
        50009 | 50010 => "menu",
        50011 => "menuitem",
        50012 => "progress",
        50013 => "radio",
        50014 => "scrollbar",
        50015 => "slider",
        50016 => "spinner",
        50017 => "statusbar",
        50018 => "tab",
        50019 => "tabitem",
        50020 => "text",
        50021 | 50040 => "toolbar",
        50022 => "tooltip",
        50023 => "tree",
        50024 => "treeitem",
        50026 | 50039 => "group",
        50027 => "thumb",
        50028 | 50036 => "table",
        50029 => "cell",
        50030 => "doc",
        50031 => "split",
        50032 => "window",
        50033 => "pane",
        50034 => "header",
        50035 => "headeritem",
        50037 => "titlebar",
        50038 => "separator",
        _ => "custom",
    }
}

/// Reads a cached property and always frees the VARIANT.
struct Var(VARIANT);

impl Drop for Var {
    fn drop(&mut self) {
        unsafe {
            let _ = VariantClear(&mut self.0);
        }
    }
}

impl Var {
    fn get(e: &IUIAutomationElement, id: UIA_PROPERTY_ID) -> Option<Var> {
        unsafe { e.GetCachedPropertyValue(id).ok().map(Var) }
    }
    fn string(&self) -> Option<String> {
        unsafe {
            let inner = &self.0.Anonymous.Anonymous;
            (inner.vt == VT_BSTR).then(|| String::from_utf16_lossy(&inner.Anonymous.bstrVal))
        }
    }
    fn number(&self) -> Option<f64> {
        unsafe {
            let inner = &self.0.Anonymous.Anonymous;
            (inner.vt == VT_R8).then(|| inner.Anonymous.dblVal)
        }
    }
    fn i32(&self) -> Option<i32> {
        unsafe { VariantToInt32(&self.0).ok() }
    }
    fn bool(&self) -> Option<bool> {
        unsafe { VariantToBoolean(&self.0).ok().map(|b| b.as_bool()) }
    }
    fn i32s(&self) -> Vec<i32> {
        unsafe {
            let n = VariantGetElementCount(&self.0) as usize;
            let mut buf = vec![0i32; n];
            let mut got = 0u32;
            if n == 0 || VariantToInt32Array(&self.0, &mut buf, &mut got).is_err() {
                return vec![];
            }
            buf.truncate(got as usize);
            buf
        }
    }
}

impl Uia {
    fn new() -> windows::core::Result<Uia> {
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
            let auto: IUIAutomation2 = CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER)?;
            auto.SetConnectionTimeout(2000)?;
            auto.SetTransactionTimeout(2000)?;
            let cache = auto.CreateCacheRequest()?;
            for p in PROPS {
                cache.AddProperty(*p)?;
            }
            cache.SetTreeScope(TreeScope_Subtree)?;
            cache.SetTreeFilter(&auto.ControlViewCondition()?)?;
            Ok(Uia { auto, cache, elems: HashMap::new() })
        }
    }

    /// Read a whole window in one cross-process call.
    pub fn tree(&mut self, handle: u64) -> anyhow::Result<Node> {
        self.wake_web_content(handle);
        let root = unsafe { self.auto.ElementFromHandleBuildCache(HWND(handle as *mut _), &self.cache)? };
        let mut elems = HashMap::new();
        let node = self.read(&root, &mut elems);
        self.elems.insert(handle, elems);
        Ok(node)
    }

    fn read(&self, e: &IUIAutomationElement, elems: &mut HashMap<Vec<i32>, IUIAutomationElement>) -> Node {
        let key = Var::get(e, UIA_RuntimeIdPropertyId).map(|v| v.i32s()).unwrap_or_default();
        let ct = Var::get(e, UIA_ControlTypePropertyId).and_then(|v| v.i32()).unwrap_or(0);
        let role = role(ct);
        let name = unsafe { e.CachedName().map(|b| String::from_utf16_lossy(&b)).unwrap_or_default() };
        let password = Var::get(e, UIA_IsPasswordPropertyId).and_then(|v| v.bool()).unwrap_or(false);
        let mut value = if password {
            None
        } else {
            Var::get(e, UIA_ValueValuePropertyId).and_then(|v| v.string())
        };
        // Sliders and bars often give only a number.
        if value.as_deref().unwrap_or("").is_empty() && matches!(role, "slider" | "spinner" | "progress") {
            value = Var::get(e, UIA_RangeValueValuePropertyId).and_then(|v| v.number()).map(|n| format!("{}", (n * 100.0).round() / 100.0));
        }
        if !password && value.as_deref().unwrap_or("").is_empty() && (role == "doc" || role == "edit") {
            value = doc_text(e);
        }
        let bool_prop = |id| Var::get(e, id).and_then(|v| v.bool());
        let flags = Flags {
            focused: bool_prop(UIA_HasKeyboardFocusPropertyId).unwrap_or(false),
            disabled: !bool_prop(UIA_IsEnabledPropertyId).unwrap_or(true),
            offscreen: bool_prop(UIA_IsOffscreenPropertyId).unwrap_or(false),
            password,
            selected: bool_prop(UIA_SelectionItemIsSelectedPropertyId).unwrap_or(false),
            checked: Var::get(e, UIA_ToggleToggleStatePropertyId)
                .and_then(|v| v.i32())
                .and_then(|s| match s {
                    0 => Some(false),
                    1 => Some(true),
                    _ => None,
                }),
            expanded: Var::get(e, UIA_ExpandCollapseExpandCollapseStatePropertyId)
                .and_then(|v| v.i32())
                .and_then(|s| match s {
                    0 => Some(false),
                    1 | 2 => Some(true),
                    _ => None,
                }),
        };
        let r = unsafe { e.CachedBoundingRectangle().map(rect).unwrap_or_default() };
        let mut children = Vec::new();
        if let Ok(arr) = unsafe { e.GetCachedChildren() } {
            let n = unsafe { arr.Length().unwrap_or(0) };
            for i in 0..n {
                if let Ok(c) = unsafe { arr.GetElement(i) } {
                    children.push(self.read(&c, elems));
                }
            }
        }
        if !key.is_empty() {
            elems.insert(key.clone(), e.clone());
        }
        Node { key, role: role.to_string(), name, value, rect: r, flags, children }
    }

    /// The live element for a key from the last read of a window.
    pub fn elem(&self, handle: u64, key: &[i32]) -> Option<IUIAutomationElement> {
        self.elems.get(&handle)?.get(key).cloned()
    }

    /// Current rectangle, or None when the element no longer exists.
    pub fn elem_rect(&self, handle: u64, key: &[i32]) -> Option<Rect> {
        let e = self.elem(handle, key)?;
        let r = unsafe { e.CurrentBoundingRectangle().ok()? };
        let r = rect(r);
        (r.w > 0 && r.h > 0).then_some(r)
    }
}

impl Uia {
    fn live(&self, handle: u64, key: &[i32]) -> anyhow::Result<IUIAutomationElement> {
        self.elem(handle, key).ok_or_else(|| anyhow::anyhow!("element no longer exists; call look again"))
    }

    pub fn set_value(&self, handle: u64, key: &[i32], v: &str) -> anyhow::Result<bool> {
        let e = self.live(handle, key)?;
        unsafe {
            let Ok(vp) = e.GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId) else {
                return Ok(false);
            };
            if vp.CurrentIsReadOnly().map(|b| b.as_bool()).unwrap_or(true) {
                return Ok(false);
            }
            vp.SetValue(&windows::core::BSTR::from(v))?;
        }
        Ok(true)
    }

    /// An unreadable focus counts as "no": ordinary typing must keep working.
    pub fn focus_is_password(&self) -> bool {
        unsafe { self.auto.GetFocusedElement().and_then(|e| e.CurrentIsPassword()).is_ok_and(|b| b.as_bool()) }
    }

    pub fn focus(&self, handle: u64, key: &[i32]) -> anyhow::Result<()> {
        let e = self.live(handle, key)?;
        unsafe { e.SetFocus()? };
        Ok(())
    }
}

impl Uia {
    /// Chromium browsers (Edge, Chrome) and Electron apps build the page's
    /// accessibility tree only after their render window is asked for it.
    /// Returns whether such a window was found.
    fn wake_web_content(&self, handle: u64) -> bool {
        let renders = web_content_windows(HWND(handle as *mut _));
        for h in &renders {
            unsafe {
                use windows::Win32::Foundation::{LPARAM, WPARAM};
                use windows::Win32::UI::WindowsAndMessaging::{OBJID_CLIENT, SMTO_ABORTIFHUNG, SendMessageTimeoutW, WM_GETOBJECT};
                // Both the MSAA and the UIA request count as "a screen reader is here".
                let _ = SendMessageTimeoutW(*h, WM_GETOBJECT, WPARAM(0), LPARAM(OBJID_CLIENT.0 as isize), SMTO_ABORTIFHUNG, 500, None);
                let _ = self.auto.ElementFromHandle(*h);
            }
        }
        !renders.is_empty()
    }

    /// The web page in a browser window as lines of text.
    pub fn page_text(&self, handle: u64) -> anyhow::Result<String> {
        unsafe {
            let is_web = self.wake_web_content(handle);
            let root = self.auto.ElementFromHandle(HWND(handle as *mut _))?;
            let cond = self
                .auto
                .CreatePropertyCondition(UIA_ControlTypePropertyId, &VARIANT::from(UIA_DocumentControlTypeId.0))?;
            // A freshly woken browser needs a moment to build the page tree.
            let tries = if is_web { 15 } else { 1 };
            let mut doc = None;
            for i in 0..tries {
                if let Ok(d) = root.FindFirst(TreeScope_Subtree, &cond) {
                    doc = Some(d);
                    break;
                }
                if i + 1 < tries {
                    std::thread::sleep(std::time::Duration::from_millis(200));
                }
            }
            let doc = doc.ok_or_else(|| anyhow::anyhow!("no web page found in this window"))?;
            let req = self.auto.CreateCacheRequest()?;
            for p in [UIA_NamePropertyId, UIA_ControlTypePropertyId, UIA_ValueValuePropertyId, UIA_HeadingLevelPropertyId] {
                req.AddProperty(p)?;
            }
            req.SetTreeScope(TreeScope_Subtree)?;
            req.SetTreeFilter(&self.auto.ControlViewCondition()?)?;
            let doc = doc.BuildUpdatedCache(&req)?;
            let mut lines = Vec::new();
            page_walk(&doc, &mut lines, 0);
            Ok(lines.join("\n"))
        }
    }
}

const PAGE_MAX_LINES: usize = 20_000;

/// Child windows that host Chromium web content.
fn web_content_windows(top: HWND) -> Vec<HWND> {
    use windows::Win32::Foundation::{LPARAM, TRUE};
    use windows::Win32::UI::WindowsAndMessaging::{EnumChildWindows, GetClassNameW};
    use windows::core::BOOL;
    unsafe extern "system" fn cb(h: HWND, lp: LPARAM) -> BOOL {
        let out = unsafe { &mut *(lp.0 as *mut Vec<HWND>) };
        let mut buf = [0u16; 64];
        let n = unsafe { GetClassNameW(h, &mut buf) } as usize;
        if String::from_utf16_lossy(&buf[..n]) == "Chrome_RenderWidgetHostHWND" {
            out.push(h);
        }
        TRUE
    }
    let mut out: Vec<HWND> = Vec::new();
    unsafe {
        let _ = EnumChildWindows(Some(top), Some(cb), LPARAM(&mut out as *mut _ as isize));
    }
    out
}

fn page_walk(e: &IUIAutomationElement, out: &mut Vec<String>, depth: usize) {
    if out.len() >= PAGE_MAX_LINES || depth > 200 {
        return;
    }
    let ct = Var::get(e, UIA_ControlTypePropertyId).and_then(|v| v.i32()).unwrap_or(0);
    let name = unsafe { e.CachedName().map(|b| String::from_utf16_lossy(&b)).unwrap_or_default() };
    let name = name.trim();
    // HeadingLevel1..9 are 80051..80059; 80050 means not a heading.
    let level = Var::get(e, UIA_HeadingLevelPropertyId).and_then(|v| v.i32()).unwrap_or(80050) - 80050;
    if (1..=9).contains(&level) && !name.is_empty() {
        out.push(format!("{} {name}", "#".repeat(level as usize)));
        return;
    }
    match ct {
        50005 => {
            let url = Var::get(e, UIA_ValueValuePropertyId).and_then(|v| v.string()).unwrap_or_default();
            if !name.is_empty() {
                out.push(if url.is_empty() { name.to_string() } else { format!("[{name}]({url})") });
                return;
            }
        }
        50020 if !name.is_empty() => {
            out.push(name.to_string());
            return;
        }
        50004 | 50003 => {
            out.push(format!("[{} {name}]", role(ct)));
            return;
        }
        50000 if !name.is_empty() => {
            out.push(format!("[button {name}]"));
            return;
        }
        _ => {}
    }
    if let Ok(arr) = unsafe { e.GetCachedChildren() } {
        let n = unsafe { arr.Length().unwrap_or(0) };
        for i in 0..n {
            if let Ok(c) = unsafe { arr.GetElement(i) } {
                page_walk(&c, out, depth + 1);
            }
        }
    }
}

/// Text of a document or rich edit that exposes no Value.
fn doc_text(e: &IUIAutomationElement) -> Option<String> {
    unsafe {
        let tp: IUIAutomationTextPattern = e.GetCurrentPatternAs(UIA_TextPatternId).ok()?;
        let t = tp.DocumentRange().ok()?.GetText(DOC_TEXT_MAX).ok()?;
        let t = String::from_utf16_lossy(&t);
        (!t.is_empty()).then_some(t)
    }
}
