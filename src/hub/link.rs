//! The MCP server's side of the hub: report state and actions to the app,
//! take Pause/Resume/Stop from it, and say whether the app can be trusted to
//! show the popup and border for us.

use super::pipe::{LineReader, connect, pipe_server_exe, same_exe};
use super::proto::{ToApp, ToServer, decode, encode};
use crate::core::control::{Control, Mode, Status};
use crate::core::model::Rect;
use std::io::Write;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, TrySendError, sync_channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const RETRY: Duration = Duration::from_millis(2000);
const PING_EVERY: Duration = Duration::from_millis(1000);
const PONG_WITHIN: Duration = Duration::from_millis(2000);
const TICK: Duration = Duration::from_millis(50);

pub struct HubLink {
    tx: SyncSender<ToApp>,
    verified: AtomicBool,
    last_pong: Mutex<Option<Instant>>,
    popup: Mutex<Option<Rect>>,
}

pub fn mode_name(m: Mode) -> &'static str {
    match m {
        Mode::Idle => "idle",
        Mode::Working => "working",
        Mode::Paused => "paused",
        Mode::Stopped => "stopped",
    }
}

impl HubLink {
    pub fn spawn(name: String, ctl: Arc<Control>, client: Arc<Mutex<String>>) -> Arc<HubLink> {
        let (tx, rx) = sync_channel(64);
        let link = Arc::new(HubLink { tx, verified: AtomicBool::new(false), last_pong: Mutex::new(None), popup: Mutex::new(None) });
        let l2 = link.clone();
        let _ = std::thread::Builder::new().name("hub-link".into()).spawn(move || l2.run(&name, &ctl, &client, &rx));
        link
    }

    /// The app is ours (same exe) and answered a ping recently.
    pub fn trusted(&self) -> bool {
        self.verified.load(Ordering::SeqCst) && self.last_pong.lock().unwrap().is_some_and(|t| t.elapsed() < PONG_WITHIN)
    }

    /// Never blocks; dropped when the queue is full or the app is not there.
    pub fn send(&self, m: ToApp) {
        if let Err(TrySendError::Full(_)) | Err(TrySendError::Disconnected(_)) = self.tx.try_send(m) {}
    }

    pub fn app_popup(&self) -> Option<Rect> {
        if self.trusted() { *self.popup.lock().unwrap() } else { None }
    }

    fn reset(&self) {
        self.verified.store(false, Ordering::SeqCst);
        *self.last_pong.lock().unwrap() = None;
        *self.popup.lock().unwrap() = None;
    }

    fn run(&self, name: &str, ctl: &Control, client: &Mutex<String>, rx: &Receiver<ToApp>) {
        let me = std::env::current_exe().ok();
        loop {
            while rx.try_recv().is_ok() {} // nobody to tell
            if let Ok(f) = connect(name) {
                let ours = matches!((pipe_server_exe(&f), &me), (Some(a), Some(b)) if same_exe(&a, b));
                if ours {
                    self.verified.store(true, Ordering::SeqCst);
                    let _ = self.session(&f, ctl, client, rx);
                }
                self.reset();
            }
            std::thread::sleep(RETRY);
        }
    }

    fn session(&self, f: &std::fs::File, ctl: &Control, client: &Mutex<String>, rx: &Receiver<ToApp>) -> std::io::Result<()> {
        let send = |m: &ToApp| { let mut w = f; w.write_all(encode(m).as_bytes()) };
        let mut sent_client: Option<String> = None;
        let mut sent_state: Option<Status> = None;
        let mut last_ping: Option<Instant> = None;
        let mut rd = LineReader::new();
        loop {
            let c = client.lock().unwrap().clone();
            if sent_client.as_ref() != Some(&c) {
                send(&ToApp::Hello { pid: std::process::id(), client: c.clone(), version: env!("CARGO_PKG_VERSION").into() })?;
                sent_client = Some(c);
            }
            let st = ctl.status();
            if sent_state.as_ref() != Some(&st) {
                send(&ToApp::State { mode: mode_name(st.mode).into(), step: st.step.clone(), i: st.i, n: st.n })?;
                sent_state = Some(st);
            }
            while let Ok(m) = rx.try_recv() {
                send(&m)?;
            }
            if last_ping.is_none_or(|t| t.elapsed() >= PING_EVERY) {
                send(&ToApp::Ping)?;
                last_ping = Some(Instant::now());
            }
            for line in rd.poll(f)? {
                match decode::<ToServer>(&line) {
                    Some(ToServer::Pong) => *self.last_pong.lock().unwrap() = Some(Instant::now()),
                    Some(ToServer::Pause) => ctl.pause(),
                    Some(ToServer::Resume) => ctl.resume(),
                    Some(ToServer::Stop) => ctl.stop(),
                    Some(ToServer::Popup { visible, x, y, w, h }) => {
                        *self.popup.lock().unwrap() = visible.then_some(Rect { x, y, w, h });
                    }
                    None => {}
                }
            }
            std::thread::sleep(TICK);
        }
    }
}
