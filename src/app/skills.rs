//! The Skills page: recording a task by hand, running a skill, and the daily
//! runs, which need no AI at all.

use super::{AppWindow, SkillRow, raise};
use crate::core::policy::Policy;
use crate::core::skills::{self, Skill, Store};
use crate::core::steps::{Step, describe};
use crate::platform::windows::record::Recording;
use serde::{Deserialize, Serialize};
use slint::{ComponentHandle, ModelRc, VecModel};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// A daily run waits until the user has left the mouse and keyboard this long.
const IDLE: Duration = Duration::from_secs(30);

/// How a skill's last run without an AI went.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
struct Last {
    /// "2026-12-22": the day of the last daily run, or of setting its time.
    day: String,
    /// "2026-12-22 08:00" and why it stopped (empty: it worked).
    at: String,
    error: String,
}

pub struct Runs {
    exe: PathBuf,
    config: Option<PathBuf>,
    last: Mutex<BTreeMap<String, Last>>,
    /// The skill running now; one at a time.
    busy: Mutex<Option<String>>,
}

fn now() -> (String, String) {
    let t = chrono::Local::now();
    (t.format("%Y-%m-%d").to_string(), t.format("%H:%M").to_string())
}

fn state_path() -> Option<PathBuf> {
    Some(Store::open()?.dir().join("daily.dat"))
}

/// Whether nobody is using the computer and it is unlocked.
fn free() -> bool {
    use windows::Win32::System::StationsAndDesktops::{CloseDesktop, DESKTOP_CONTROL_FLAGS, DESKTOP_SWITCHDESKTOP, OpenInputDesktop, SwitchDesktop};
    use windows::Win32::System::SystemInformation::GetTickCount;
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
    unsafe {
        let mut i = LASTINPUTINFO { cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
        if !GetLastInputInfo(&mut i).as_bool() || GetTickCount().wrapping_sub(i.dwTime) < IDLE.as_millis() as u32 {
            return false;
        }
        // The lock screen is another desktop, which this process may not switch to.
        let Ok(d) = OpenInputDesktop(DESKTOP_CONTROL_FLAGS(0), false, DESKTOP_SWITCHDESKTOP) else { return false };
        let ok = SwitchDesktop(d).is_ok();
        let _ = CloseDesktop(d);
        ok
    }
}

impl Runs {
    pub fn new(exe: PathBuf, config: Option<PathBuf>) -> Arc<Runs> {
        let last = state_path().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
        Arc::new(Runs { exe, config, last: Mutex::new(last), busy: Mutex::new(None) })
    }

    fn note(&self, name: &str, f: impl FnOnce(&mut Last)) {
        let mut all = self.last.lock().unwrap();
        f(all.entry(name.to_string()).or_default());
        if let Some(p) = state_path() {
            let _ = std::fs::write(p, serde_json::to_string(&*all).unwrap_or_default());
        }
    }

    /// Replay in a process of its own, the way an AI session would: the popup,
    /// Stop and the user's own mouse end it as usual.
    pub fn start(self: &Arc<Self>, name: &str) {
        {
            let mut busy = self.busy.lock().unwrap();
            if busy.is_some() {
                return;
            }
            *busy = Some(name.to_string());
        }
        let (me, name) = (self.clone(), name.to_string());
        std::thread::spawn(move || {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            let mut cmd = std::process::Command::new(&me.exe);
            if let Some(c) = &me.config {
                cmd.arg("--config").arg(c);
            }
            let out = cmd.args(["--run", &name]).stdin(std::process::Stdio::null()).creation_flags(CREATE_NO_WINDOW).output();
            let error = match out {
                Ok(o) if o.status.success() => String::new(),
                Ok(o) => {
                    let e = String::from_utf8_lossy(&o.stderr).trim().to_string();
                    // "stopped at 2/5: why" → "why"; the page says the rest.
                    let e = e.strip_prefix("stopped at ").and_then(|r| r.split_once(": ")).map_or(e.clone(), |(_, why)| why.to_string());
                    if e.is_empty() { format!("exit {}", o.status) } else { e }
                }
                Err(e) => e.to_string(),
            };
            let (day, time) = now();
            me.note(&name, |l| (l.at, l.error) = (format!("{day} {time}"), error));
            *me.busy.lock().unwrap() = None;
        });
    }

    /// Start the daily skill whose time has come, if the computer is free.
    pub fn tick(self: &Arc<Self>, held: bool) {
        if held || self.busy.lock().unwrap().is_some() {
            return;
        }
        let Some(store) = Store::open() else { return };
        let (day, time) = now();
        let due = store.list().into_iter().find(|(name, s)| {
            let last = self.last.lock().unwrap().get(name).map(|l| l.day.clone());
            s.daily.as_deref().is_some_and(|d| skills::due(d, last.as_deref(), &day, &time))
        });
        if let Some((name, _)) = due {
            if free() {
                self.note(&name, |l| l.day = day);
                self.start(&name);
            }
        }
    }

    pub fn rows(&self) -> Vec<SkillRow> {
        let busy = self.busy.lock().unwrap().clone();
        let last = self.last.lock().unwrap().clone();
        let all = Store::open().map(|s| s.list()).unwrap_or_default();
        all.into_iter()
            .map(|(name, s)| {
                let frames = Store::open().map_or(0, |st| st.frame_count(&name)) as i32;
                let l = last.get(&name).cloned().unwrap_or_default();
                SkillRow {
                    note: s.note.into(),
                    steps: s.steps.len() as i32,
                    asks: skills::params(&s.steps).join(", ").into(),
                    daily: s.daily.unwrap_or_default().into(),
                    last: l.at.into(),
                    error: l.error.into(),
                    busy: busy.as_ref() == Some(&name),
                    frames,
                    name: name.into(),
                }
            })
            .collect()
    }

    /// Set or clear the daily time.
    fn set_daily(&self, name: &str, time: &str) -> anyhow::Result<()> {
        let store = Store::open().ok_or_else(|| anyhow::anyhow!("no folder for skills"))?;
        let mut s = store.load(name)?;
        s.daily = skills::parse_time(time);
        let (day, clock) = now();
        // A time that has already passed today starts tomorrow.
        let passed = s.daily.as_ref().is_some_and(|t| *t <= clock);
        self.note(name, |l| l.day = if passed { day } else { String::new() });
        store.save(name, &s)
    }
}

/// A recording in progress, or its steps waiting for a name.
#[derive(Default)]
pub struct Tape {
    live: RefCell<Option<Recording>>,
    steps: RefCell<Vec<Step>>,
    frames: RefCell<Vec<(usize, Vec<u8>)>>,
}

impl Tape {
    /// Steps so far, while recording.
    pub fn count(&self) -> Option<usize> {
        self.live.borrow().as_ref().map(|r| r.count())
    }
}

fn show(ui: &AppWindow, rows: Vec<SkillRow>) {
    ui.set_skills(ModelRc::new(VecModel::from(rows)));
}

/// Connect the page's and the popup's buttons.
pub fn wire(ui: &AppWindow, popup: &super::StatusPopup, runs: &Arc<Runs>) -> Rc<Tape> {
    let tape = Rc::new(Tape::default());
    let weak = ui.as_weak();
    {
        let (weak, tape) = (weak.clone(), tape.clone());
        let config = runs.config.clone();
        ui.on_record_skill(move || {
            let Some(ui) = weak.upgrade() else { return };
            let start = || match ui.get_record_screen() {
                true => Recording::with_pictures(false, Policy::from_config(&crate::config::load(config.as_deref())?)),
                false => Recording::start(false),
            };
            match start() {
                Ok(r) => {
                    *tape.live.borrow_mut() = Some(r);
                    ui.set_skill_error("".into());
                    let _ = ui.hide();
                }
                Err(e) => ui.set_skill_error(e.to_string().into()),
            }
        });
    }
    {
        let (weak, tape) = (weak.clone(), tape.clone());
        popup.on_finish_recording(move |keep| {
            let Some(r) = tape.live.borrow_mut().take() else { return };
            let Some(ui) = weak.upgrade() else { return };
            let (steps, frames) = if keep { r.finish_taped() } else { Default::default() };
            let steps = skills::tidy(steps);
            *tape.frames.borrow_mut() = frames;
            let list: Vec<slint::SharedString> = steps.iter().map(|s| describe(s).into()).collect();
            ui.set_taped(ModelRc::new(VecModel::from(list)));
            *tape.steps.borrow_mut() = steps;
            ui.set_page(2);
            raise(&ui);
        });
    }
    {
        let (weak, tape, runs) = (weak.clone(), tape.clone(), runs.clone());
        ui.on_save_recording(move |name, note| {
            let Some(ui) = weak.upgrade() else { return };
            let save = || -> anyhow::Result<()> {
                let store = Store::open().ok_or_else(|| anyhow::anyhow!("no folder for skills"))?;
                let steps = tape.steps.borrow().clone();
                store.replace(&name, Skill { note: note.to_string(), daily: None, auto: false, steps })?;
                store.save_frames(&name, &tape.frames.borrow())?;
                Ok(())
            };
            match save() {
                Ok(()) => {
                    tape.steps.borrow_mut().clear();
                    tape.frames.borrow_mut().clear();
                    ui.set_taped(ModelRc::default());
                    ui.set_skill_error("".into());
                    show(&ui, runs.rows());
                }
                Err(e) => ui.set_skill_error(e.to_string().into()),
            }
        });
    }
    {
        let (weak, tape) = (weak.clone(), tape.clone());
        ui.on_discard_recording(move || {
            tape.steps.borrow_mut().clear();
            if let Some(ui) = weak.upgrade() {
                ui.set_taped(ModelRc::default());
                ui.set_skill_error("".into());
            }
        });
    }
    {
        let (weak, runs) = (weak.clone(), runs.clone());
        ui.on_run_skill(move |name| {
            runs.start(&name);
            if let Some(ui) = weak.upgrade() {
                show(&ui, runs.rows());
            }
        });
    }
    {
        let (weak, runs) = (weak.clone(), runs.clone());
        ui.on_set_daily(move |name, time| {
            let Some(ui) = weak.upgrade() else { return };
            let r = runs.set_daily(&name, &time);
            ui.set_skill_error(r.err().map(|e| e.to_string()).unwrap_or_default().into());
            show(&ui, runs.rows());
        });
    }
    {
        let runs = runs.clone();
        ui.on_delete_skill(move |name| {
            let Some(ui) = weak.upgrade() else { return };
            let r = Store::open().map(|s| s.delete(&name)).unwrap_or(Ok(()));
            ui.set_skill_error(r.err().map(|e| e.to_string()).unwrap_or_default().into());
            show(&ui, runs.rows());
        });
    }
    ui.on_view_recording(|name| {
        if let Some(dir) = Store::open().and_then(|s| s.frames_dir(&name).ok()) {
            let _ = std::process::Command::new("explorer.exe").arg(dir).spawn();
        }
    });
    ui.on_valid_time(|t| skills::parse_time(&t).is_some());
    tape
}
