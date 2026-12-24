//! The desktop app: one window that shows what every AI-driven Nuchdesk is
//! doing, pauses or stops them all, connects AI apps, and edits settings.
//! It is also the hub the MCP servers report to.

use crate::config::{self, Config};
use crate::core::recall::Recall;
use crate::core::memory;
use crate::core::pace::Pace;
use crate::platform::windows::{install, package};
use crate::update;
use crate::connect::{self, Env, Status, Target};
use crate::hub::board::{Board, client_label};
use crate::hub::pipe::{HubServer, hub_pipe_name};
use crate::hub::proto::ToServer;
use crate::hub::scoped;
use crate::platform::windows::guard::{SHARED_PAUSE_EVENT, SHARED_STOP_EVENT, shared_event};
use crate::platform::windows::autostart;
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use windows::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError, HANDLE, WAIT_OBJECT_0};
use windows::Win32::System::Threading::{CreateEventW, CreateMutexW, INFINITE, ResetEvent, SetEvent, WaitForSingleObject};
use windows::core::HSTRING;

mod popup;
mod skills;

slint::include_modules!();

const REFRESH: Duration = Duration::from_millis(200);
const SLOW_REFRESH: Duration = Duration::from_secs(2);
const RECENT_ROWS: usize = 6;
const UPDATE_EVERY: Duration = Duration::from_secs(6 * 3600);

fn split_list(s: &str) -> Vec<String> {
    s.split([',', ';', '\n']).map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect()
}

/// Windows display language → bundled translation ("id" or English).
/// NUCHDESK_LANG ("en", "id") overrides it.
fn indonesian() -> bool {
    // Primary language id 0x21 = Indonesian.
    let system = || unsafe { windows::Win32::Globalization::GetUserDefaultUILanguage() } & 0x3ff == 0x21;
    std::env::var("NUCHDESK_LANG").map_or_else(|_| system(), |l| l == "id")
}

fn pick_language() {
    if indonesian() {
        let _ = slint::select_bundled_translation("id");
    }
}

fn hwnd_of(w: &slint::Window) -> Option<windows::Win32::Foundation::HWND> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let h = w.window_handle();
    match h.window_handle().ok()?.as_raw() {
        RawWindowHandle::Win32(w) => Some(windows::Win32::Foundation::HWND(w.hwnd.get() as _)),
        _ => None,
    }
}

/// Show the window and bring it to the front.
pub(crate) fn raise(ui: &AppWindow) {
    let _ = ui.show();
    if let Some(h) = hwnd_of(ui.window()) {
        use windows::Win32::UI::WindowsAndMessaging::{SW_RESTORE, SetForegroundWindow, ShowWindow};
        unsafe {
            let _ = ShowWindow(h, SW_RESTORE);
            let _ = SetForegroundWindow(h);
        }
    }
}

struct Shared {
    board: Mutex<Board>,
    hub: Mutex<Option<HubServer>>,
    stop_ev: Option<HANDLE>,
    pause_ev: Option<HANDLE>,
}

unsafe impl Send for Shared {}
unsafe impl Sync for Shared {}

impl Shared {
    fn is_set(ev: Option<HANDLE>) -> bool {
        ev.is_some_and(|e| unsafe { WaitForSingleObject(e, 0) } == WAIT_OBJECT_0)
    }

    fn send(&self, m: ToServer) {
        if let Some(h) = self.hub.lock().unwrap().as_ref() {
            h.send_all(&m);
        }
    }

    fn pause(&self) {
        if let Some(e) = self.pause_ev {
            unsafe {
                let _ = SetEvent(e);
            }
        }
        self.send(ToServer::Pause);
    }

    fn resume(&self) {
        for e in [self.stop_ev, self.pause_ev].into_iter().flatten() {
            unsafe {
                let _ = ResetEvent(e);
            }
        }
        self.send(ToServer::Resume);
    }

    fn stop(&self) {
        if let Some(e) = self.stop_ev {
            unsafe {
                let _ = SetEvent(e);
            }
        }
        self.send(ToServer::Stop);
    }
}

fn app_rows(env: &Env, exe: &Path, clients: &[String]) -> Vec<AiApp> {
    Target::ALL
        .iter()
        .map(|t| {
            let active = clients.iter().any(|c| client_label(c) == t.label());
            let status = if active {
                3
            } else {
                match connect::status(*t, env, exe) {
                    Status::NotInstalled => 0,
                    Status::NotRegistered => 1,
                    Status::Registered => 2,
                    Status::RegisteredOther(_) => 4,
                }
            };
            AiApp { name: t.label().into(), status }
        })
        .collect()
}

pub fn run(config_path: Option<PathBuf>, start_in_tray: bool) -> anyhow::Result<()> {
    crate::platform::windows::set_dpi_awareness();
    // One app per user session: a second launch asks the first to show itself.
    // A downloaded copy offers to install itself, even while another runs.
    // Debug builds (the tests) only when asked.
    // Windows takes care of the Store copy: nothing to install or update here.
    let store = package::is_store();
    let start_in_tray = start_in_tray || package::started_at_sign_in();
    let setup = std::env::var_os("NUCHDESK_SETUP").is_some()
        || (!cfg!(debug_assertions)
            && !start_in_tray
            && !store
            && std::env::current_exe().is_ok_and(|now| install::installed_exe().is_none_or(|i| !i.as_os_str().eq_ignore_ascii_case(now.as_os_str()))));
    let (show, app) = if setup { (r"Local\Nuchdesk.ShowSetup", r"Local\Nuchdesk.Setup") } else { (r"Local\Nuchdesk.Show", r"Local\Nuchdesk.App") };
    let show_name = HSTRING::from(scoped(show));
    let mutex_name = HSTRING::from(scoped(app));
    let _mutex = unsafe { CreateMutexW(None, true, &mutex_name)? };
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        // We were just started by the user (so we may take the foreground);
        // pass that right on, or Windows only flashes the first app's button.
        unsafe {
            let _ = windows::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow(windows::Win32::UI::WindowsAndMessaging::ASFW_ANY);
        }
        if let Ok(ev) = unsafe { CreateEventW(None, false, false, &show_name) } {
            unsafe {
                let _ = SetEvent(ev);
            }
        }
        return Ok(());
    }
    let show_ev = unsafe { CreateEventW(None, false, false, &show_name)? };

    pick_language();
    let ui = AppWindow::new()?;
    ui.set_version(env!("CARGO_PKG_VERSION").into());

    // Beaten by the window thread's timer: if that thread hangs, servers stop
    // getting pongs and show their own popup and border again.
    let live = Arc::new(crate::hub::pipe::Liveness::new());
    let shared = Arc::new(Shared {
        board: Mutex::new(Board::new()),
        hub: Mutex::new(None),
        stop_ev: shared_event(SHARED_STOP_EVENT),
        pause_ev: shared_event(SHARED_PAUSE_EVENT),
    });
    {
        let s2 = shared.clone();
        match HubServer::start_watched(&hub_pipe_name(), live.clone(), move |pid, m| {
            let mut b = s2.board.lock().unwrap();
            match m {
                Some(m) => b.apply(pid, m),
                None => b.remove(pid),
            }
        }) {
            Ok(h) => *shared.hub.lock().unwrap() = Some(h),
            Err(e) => eprintln!("nuchdesk app: hub unavailable: {e}"),
        }
    }

    // Settings.
    let run_config = config_path.clone();
    let cfg_path = config_path.or_else(config::default_path);
    // If the file can't be read, show why and never save over it.
    let (cfg, load_error) = match config::load(cfg_path.as_deref()) {
        Ok(c) => (c, None),
        Err(e) => (Config::default(), Some(format!("{e:#}"))),
    };
    let settings_locked = load_error.is_some();
    ui.set_settings_load_error(load_error.unwrap_or_default().into());
    ui.set_deny_apps(cfg.deny_apps.join(", ").into());
    ui.set_allow_apps(cfg.allow_apps.join(", ").into());
    ui.set_system_on(cfg.enable_system);
    ui.set_log_on(cfg.log);
    ui.set_popup_on(cfg.popup);
    ui.set_autostart_on(autostart::enabled());
    ui.set_lock_on(cfg.lock_input);
    ui.set_pictures_on(cfg.pictures);
    ui.set_ask_first(cfg.ask_first);
    {
        let weak = ui.as_weak();
        ui.on_save_settings(move || {
            let Some(ui) = weak.upgrade() else { return };
            let autostart_only = settings_locked;
            let cfg = Config {
                enable_system: ui.get_system_on(),
                deny_apps: split_list(&ui.get_deny_apps()),
                allow_apps: split_list(&ui.get_allow_apps()),
                log: ui.get_log_on(),
                popup: ui.get_popup_on(),
                lock_input: ui.get_lock_on(),
                pictures: ui.get_pictures_on(),
                ask_first: ui.get_ask_first(),
                check_updates: ui.get_updates_on(),
                learn: ui.get_learn(),
            };
            let mut err = String::new();
            if let (Some(p), false) = (&cfg_path, autostart_only) {
                if let Err(e) = config::save(p, &cfg) {
                    err = e.to_string();
                }
            }
            if ui.get_autostart_on() != autostart::enabled() {
                if let Err(e) = autostart::set(ui.get_autostart_on()) {
                    err = e.to_string();
                }
            }
            ui.set_settings_error(err.into());
        });
    }

    // A newer version: looked for now and every few hours, installed on a click.
    ui.set_updates_on(cfg.check_updates);
    ui.set_learn(cfg.learn);
    {
        let (weak, on) = (ui.as_weak(), cfg.check_updates && !store);
        std::thread::spawn(move || {
            while on {
                if let Ok(Some(tag)) = update::check(env!("CARGO_PKG_VERSION")) {
                    let _ = weak.upgrade_in_event_loop(move |ui| ui.set_update_tag(tag.into()));
                }
                std::thread::sleep(UPDATE_EVERY);
            }
        });
    }

    // Buttons.
    {
        let s = shared.clone();
        ui.on_pause_all(move || s.pause());
        let s = shared.clone();
        ui.on_resume_all(move || s.resume());
        let s = shared.clone();
        ui.on_stop_all(move || s.stop());
    }
    let env = Env::from_system();
    let exe = std::env::current_exe()?;
    let this_exe = exe.clone();
    if !store {
        update::clean_up(&exe);
        install::note_version(&exe, env!("CARGO_PKG_VERSION"));
    }
    ui.set_store(store);
    ui.set_installed(store || install::installed());
    ui.set_setup(setup);
    ui.set_setup_folder(install::default_folder().display().to_string().into());
    let relaunch: std::rc::Rc<std::cell::RefCell<Option<PathBuf>>> = Default::default();
    {
        let weak = ui.as_weak();
        ui.on_install(move || {
            let Some(ui) = weak.upgrade() else { return };
            ui.set_install_error("".into());
            ui.set_setup(true);
        });
        let weak = ui.as_weak();
        ui.on_choose_folder(move || {
            let Some(ui) = weak.upgrade() else { return };
            let title = if indonesian() { "Pilih folder untuk memasang Nuchdesk" } else { "Choose where to install Nuchdesk" };
            if let Some(chosen) = install::pick_folder(title) {
                ui.set_setup_folder(install::target_in(&chosen).display().to_string().into());
            }
        });
        let weak = ui.as_weak();
        ui.on_skip_setup(move || {
            if let Some(ui) = weak.upgrade() {
                ui.set_setup(false);
            }
        });
        let weak = ui.as_weak();
        let moved = relaunch.clone();
        ui.on_setup_install(move || {
            let Some(ui) = weak.upgrade() else { return };
            let autostarts = autostart::enabled();
            match install::install(Some(Path::new(ui.get_setup_folder().as_str()))) {
                Ok(exe) => {
                    ui.set_install_error("".into());
                    ui.set_installed(true);
                    ui.set_setup(false);
                    // Carry on from the installed copy, so Connect uses its path.
                    if std::env::current_exe().is_ok_and(|now| now != exe) {
                        if autostarts {
                            let _ = autostart::set_exe(&exe);
                        }
                        *moved.borrow_mut() = Some(exe);
                        let _ = slint::quit_event_loop();
                    }
                }
                Err(e) => ui.set_install_error(e.to_string().into()),
            }
        });
        let weak = ui.as_weak();
        ui.on_uninstall(move || {
            let Some(ui) = weak.upgrade() else { return };
            let r = install::uninstall();
            ui.set_install_error(r.err().map(|e| e.to_string()).unwrap_or_default().into());
            ui.set_installed(install::installed());
            ui.set_autostart_on(autostart::enabled());
        });
    }
    {
        let weak = ui.as_weak();
        let exe = exe.clone();
        ui.on_update(move || {
            let Some(ui) = weak.upgrade() else { return };
            let tag = ui.get_update_tag().to_string();
            ui.set_updating(true);
            ui.set_install_error("".into());
            let (exe, weak) = (exe.clone(), weak.clone());
            std::thread::spawn(move || {
                let r = update::apply(&tag, &exe).map_err(|e| e.to_string());
                let _ = weak.upgrade_in_event_loop(move |ui| {
                    ui.set_updating(false);
                    match r {
                        // The window loop ends and the new program starts.
                        Ok(()) => {
                            ui.set_restart(true);
                            let _ = slint::quit_event_loop();
                        }
                        Err(e) => ui.set_install_error(e.into()),
                    }
                });
            });
        });
    }
    // What AI apps should start; `exe` is this very file.
    let exe = package::command_path()?;
    let setup = serde_json::json!({ "mcpServers": { "nuchdesk": { "command": exe } } });
    let setup = serde_json::to_string_pretty(&setup)?;
    ui.set_manual_setup(setup.as_str().into());
    ui.on_copy_setup(move || {
        let _ = crate::tools::util::set_clipboard(&setup);
    });
    ui.on_forget_memory(|| {
        if let Some(d) = memory::dir() {
            memory::forget(&d);
        }
    });
    {
        let weak = ui.as_weak();
        let (env, exe) = (env.clone(), exe.clone());
        let pending_risky: Arc<Mutex<Option<i32>>> = Arc::default();
        ui.on_connect(move |i| {
            let Some(ui) = weak.upgrade() else { return };
            let Some(t) = Target::ALL.get(i as usize).copied() else { return };
            ui.set_note_app(t.label().into());
            if connect::risky_location(&exe, &env) && *pending_risky.lock().unwrap() != Some(i) {
                *pending_risky.lock().unwrap() = Some(i);
                ui.set_note_kind(2);
                return;
            }
            *pending_risky.lock().unwrap() = None;
            // `claude mcp add` can take seconds: never on the window thread.
            let (env, exe, weak) = (env.clone(), exe.clone(), weak.clone());
            std::thread::spawn(move || {
                let r = connect::connect(t, &env, &exe);
                let _ = weak.upgrade_in_event_loop(move |ui| match r {
                    Ok(files) => ui.set_note_kind(if connect::close_app_first(t, &files) { 4 } else { 1 }),
                    Err(e) => {
                        ui.set_note_detail(e.to_string().into());
                        ui.set_note_kind(3);
                    }
                });
            });
        });
    }

    // The one popup and border for every session.
    let mut status = {
        let s = shared.clone();
        popup::AppPopup::new(move |p| {
            let (visible, (x, y, w, h)) = (p.is_some(), p.unwrap_or_default());
            s.send(ToServer::Popup { visible, x, y, w, h });
        })?
    };
    {
        let s = shared.clone();
        status.ui.on_pause_all(move || s.pause());
        let s = shared.clone();
        status.ui.on_resume_all(move || s.resume());
        let s = shared.clone();
        status.ui.on_stop_all(move || s.stop());
        let weak = ui.as_weak();
        status.ui.on_always_hide(move || {
            if let Some(ui) = weak.upgrade() {
                ui.set_popup_on(false);
                ui.invoke_save_settings();
            }
        });
    }

    let runs = skills::Runs::new(this_exe.clone(), run_config);
    let tape = skills::wire(&ui, &status.ui, &runs);

    // Refresh from the board.
    let timer = slint::Timer::default();
    {
        let weak = ui.as_weak();
        let s = shared.clone();
        let live = live.clone();
        timer.start(slint::TimerMode::Repeated, REFRESH, move || {
            live.beat();
            let Some(ui) = weak.upgrade() else { return };
            let (rows, more, clients, recent) = {
                let b = s.board.lock().unwrap();
                let (rows, more) = b.working();
                (rows, more, b.clients(), b.recent())
            };
            let paused = rows.iter().any(|r| r.mode == "paused") || Shared::is_set(s.pause_ev);
            let stopped = Shared::is_set(s.stop_ev) || rows.iter().any(|r| r.mode == "stopped");
            let rows: Vec<ServerRow> = rows
                .into_iter()
                .filter(|r| r.mode != "stopped")
                .map(|r| ServerRow {
                    client: client_label(&r.client).into(),
                    step: r.step.into(),
                    mode: r.mode.into(),
                    i: r.i as i32,
                    n: r.n as i32,
                })
                .collect();
            status.update(rows.clone(), more as i32, paused, stopped, tape.count(), !ui.get_popup_on());
            ui.set_rows(ModelRc::new(VecModel::from(rows)));
            ui.set_more(more as i32);
            ui.set_paused(paused);
            ui.set_stopped(stopped);
            ui.set_connected(clients.len() as i32);
            if !recent.is_empty() {
                let items: Vec<RecentItem> = recent
                    .into_iter()
                    .take(RECENT_ROWS)
                    .map(|(ts, text)| RecentItem { time: ts.get(11..16).unwrap_or("").into(), text: SharedString::from(text) })
                    .collect();
                ui.set_recent(ModelRc::new(VecModel::from(items)));
            }
        });
    }

    // Slow refreshes (reading AI apps' config files, the action log) on
    // their own thread.
    {
        let weak = ui.as_weak();
        let s = shared.clone();
        let runs = runs.clone();
        let mut shown: Option<Vec<SkillRow>> = None;
        let log_path = crate::core::log::ActionLog::open(true).path();
        std::thread::Builder::new().name("app-status".into()).spawn(move || loop {
            let (clients, board_recent) = {
                let b = s.board.lock().unwrap();
                (b.clients(), !b.recent().is_empty())
            };
            // Not while stopped, paused, or while an AI is at work.
            let working = !s.board.lock().unwrap().working().0.is_empty();
            runs.tick(working || Shared::is_set(s.stop_ev) || Shared::is_set(s.pause_ev));
            let skills = runs.rows();
            // Setting the same list again would drop what is being typed in it.
            let skills = (shown.as_ref() != Some(&skills)).then(|| shown.insert(skills).clone());
            let apps = app_rows(&env, &exe, &clients);
            let dir = memory::dir();
            let mut seen: Vec<SeenRow> = Vec::new();
            let mut learned: Vec<LearnedRow> = Vec::new();
            let mut repeated = 0;
            if let Some(d) = &dir {
                let now = chrono::Local::now().format("%Y-%m-%d %H:%M").to_string();
                let names: Vec<String> = clients.iter().filter(|c| client_label(c) != "Skill").map(|c| client_label(c)).collect();
                memory::saw_clients(d, &names, &now);
                seen = memory::clients(d).into_iter().map(|(name, at)| SeenRow { active: names.contains(&name), name: name.into(), at: at.into() }).collect();
                learned = Pace::at(Some(d.join("pace.dat")))
                    .learned()
                    .into_iter()
                    .map(|(app, ms, times)| LearnedRow { app: app.into(), ms: ms as i32, times: times as i32 })
                    .collect();
                repeated = Recall::at(d.clone()).counts().1 as i32;
            }
            let recent: Option<Vec<RecentItem>> = match (&log_path, board_recent) {
                (Some(p), false) => Some(
                    crate::core::log::recent(p, RECENT_ROWS).into_iter().map(|r| RecentItem { time: r.time.into(), text: r.text.into() }).collect(),
                ),
                _ => None,
            };
            if weak
                .upgrade_in_event_loop(move |ui| {
                    ui.set_apps(ModelRc::new(VecModel::from(apps)));
                    ui.set_seen(ModelRc::new(VecModel::from(seen)));
                    ui.set_learned(ModelRc::new(VecModel::from(learned)));
                    ui.set_repeated(repeated);
                    if let Some(s) = skills {
                        ui.set_skills(ModelRc::new(VecModel::from(s)));
                    }
                    if let Some(items) = recent {
                        ui.set_recent(ModelRc::new(VecModel::from(items)));
                    }
                })
                .is_err()
            {
                return;
            }
            std::thread::sleep(SLOW_REFRESH);
        })?;
    }

    // A second launch asked us to show the window.
    {
        let weak = ui.as_weak();
        let ev = show_ev.0 as usize;
        std::thread::spawn(move || loop {
            if unsafe { WaitForSingleObject(HANDLE(ev as _), INFINITE) } != WAIT_OBJECT_0 {
                return;
            }
            let w = weak.clone();
            let _ = slint::invoke_from_event_loop(move || {
                if let Some(ui) = w.upgrade() {
                    raise(&ui);
                }
            });
        });
    }

    // Closing the window only hides it; the tray keeps the app (and the hub) alive.
    ui.window().on_close_requested(|| slint::CloseRequestResponse::HideWindow);
    let tray = Tray::new()?;
    {
        let weak = ui.as_weak();
        tray.on_open(move || {
            if let Some(ui) = weak.upgrade() {
                raise(&ui);
            }
        });
        let s = shared.clone();
        tray.on_stop_all(move || s.stop());
        let s = shared.clone();
        tray.on_resume_all(move || s.resume());
        tray.on_quit(|| {
            let _ = slint::quit_event_loop();
        });
    }
    if !start_in_tray {
        ui.show()?;
    }
    slint::run_event_loop_until_quit()?;
    drop(tray);
    // The new copy may only start once this one no longer counts as running.
    let _ = unsafe { windows::Win32::Foundation::CloseHandle(_mutex) };
    let next = relaunch.borrow().clone().or_else(|| ui.get_restart().then(|| this_exe));
    if let Some(exe) = next.as_ref() {
        std::process::Command::new(exe).arg("--app").spawn()?;
    }
    Ok(())
}
