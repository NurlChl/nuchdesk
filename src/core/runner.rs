//! Runs the steps of one `act` call against a `Desktop`, with every safety check.

use super::control::Control;
use super::danger;
use super::diff::diff;
use super::find::{by_name, is_elem_id, is_win_id, name_of};
use super::format::{TreeOpts, prune, tree_text};
use super::log::ActionLog;
use super::model::{Point, WinInfo};
use super::pixels;
use super::policy::Policy;
use super::session::Session;
use super::steps::{ActArgs, Button, KeyCombo, KeyName, Report, Step, Target, describe, parse_keys};
use super::watch::{Change, Frame, STILL_CELLS, moved};
use crate::platform::Desktop;
use std::sync::Mutex;
use std::time::{Duration, Instant};

const DEFAULT_SETTLE_MS: u64 = 1500;
/// Pause between comparing frames; reading one already waits for the next refresh (~16 ms).
const POLL: Duration = Duration::from_millis(4);
/// Rested: nothing moved for this long after something did...
/// Three screen refreshes. When nothing moved at all, the wait depends on the app (`pace`).
const STILL: Duration = Duration::from_millis(48);
/// After a click: views slide and fade in, with gaps between their frames.
const STILL_AFTER_CLICK: Duration = Duration::from_millis(80);
const DEFAULT_WAITFOR_MS: u64 = 5000;
/// How long a target given by name may take to appear.
const FIND_FOR: Duration = Duration::from_millis(3000);
/// How long an app may take to show its window.
const OPEN_FOR: Duration = Duration::from_millis(10_000);
/// How long a step may keep the screen busy before the next one looks for its target.
const BETWEEN: Duration = Duration::from_millis(400);
const BETWEEN_STILL: Duration = Duration::from_millis(40);
const BETWEEN_NONE: Duration = Duration::from_millis(60);
/// Lines of a whole window shown after steps; `look` shows more.
const REPORT_LINES: usize = 120;

struct Run<'a> {
    desk: &'a dyn Desktop,
    sess: &'a Mutex<Session>,
    ctl: &'a Control,
    policy: &'a Policy,
    wins: Vec<WinInfo>,
    /// The window in front, as far as we know.
    fg: Option<u64>,
    /// The window the AI said it is working in, or the last one we acted on.
    focus: Option<u64>,
    /// The window the AI named for these steps.
    named: Option<u64>,
    /// The last step typed into a password field.
    secret: bool,
    /// Names of password fields this step filled.
    secret_fields: Vec<String>,
}

/// A step's failure, already phrased for the AI.
type StepResult = Result<(), String>;

pub fn run(desk: &dyn Desktop, sess: &Mutex<Session>, ctl: &Control, policy: &Policy, log: &ActionLog, args: ActArgs) -> String {
    if let Err(a) = ctl.begin() {
        return format!("{}; ask them to press Resume in the Nuchdesk popup", a.reason());
    }
    let out = run_inner(desk, sess, ctl, policy, log, args);
    ctl.end();
    out
}

fn run_inner(desk: &dyn Desktop, sess: &Mutex<Session>, ctl: &Control, policy: &Policy, log: &ActionLog, args: ActArgs) -> String {
    let wins = match desk.windows() {
        Ok(w) => w,
        Err(e) => return format!("error: {e}"),
    };
    let fg = wins.iter().find(|w| w.focused).map(|w| w.handle);
    let mut r = Run { desk, sess, ctl, policy, wins, fg, focus: None, named: None, secret: false, secret_fields: vec![] };
    if let Some(id) = &args.win {
        match r.use_window(id, FIND_FOR) {
            Ok(()) => {}
            Err(e) => return format!("stopped at 0/{}: {e}", args.steps.len()),
        }
    }

    let before = r.frame();
    let total = args.steps.len();
    let mut stopped: Option<(usize, String)> = None;
    for (i, step) in args.steps.iter().enumerate() {
        if let Err(a) = ctl.checkpoint() {
            stopped = Some((i + 1, a.reason().into()));
            break;
        }
        let desc = describe(step);
        ctl.set_step(desc.clone());
        ctl.set_progress(i + 1, total);
        let portable = r.portable(step);
        r.secret = false;
        r.secret_fields.clear();
        let result = r.permit(step).and_then(|()| r.exec(step));
        if result.is_ok() {
            r.remember(portable);
            if let Some(next) = args.steps.get(i + 1) {
                r.between(step, next);
            }
        }
        let target = r.focus.and_then(|h| r.win(h)).map(|w| w.exe.clone()).unwrap_or_default();
        let text_len = match step {
            Step::Type { text, .. } => Some(text.chars().count()),
            Step::Set { values } => Some(values.values().map(|v| v.chars().count()).sum()),
            _ => None,
        };
        log.write("act", &desc, &target, result.as_ref().err().map_or("ok", |e| e.as_str()), text_len);
        if let Err(e) = result {
            stopped = Some((i + 1, e));
            break;
        }
    }

    let exe = r.focus.or(r.fg).and_then(|h| r.win(h)).map(|w| w.exe.clone()).unwrap_or_default();
    let none = sess.lock().unwrap().pace.no_reaction(&exe);
    let max = Duration::from_millis(args.settle_ms.unwrap_or(DEFAULT_SETTLE_MS));
    let may_animate = args.steps.last().is_some_and(|s| {
        matches!(
            s,
            Step::Click { .. } | Step::Drag { .. } | Step::Scroll { .. } | Step::Open { .. } | Step::Use { .. } | Step::Type { enter: Some(true), .. }
        ) || matches!(s, Step::Key { keys, .. } if keys.to_lowercase().contains("enter"))
    });
    let quiet = if may_animate { STILL_AFTER_CLICK } else { STILL };
    let (after, reaction) = r.settle(&before, max, quiet, none);
    if let Some(delay) = reaction.filter(|_| !max.is_zero()) {
        sess.lock().unwrap().pace.reacted(&exe, delay);
    }
    let change = match (&before, &after) {
        (Some(b), Some(a)) => b.changed(a),
        (None, Some(a)) => Some(Change { cells: usize::MAX, area: a.region }),
        _ => None,
    };
    sess.lock().unwrap().changed = change.map(|c| c.area);
    let head = match &stopped {
        None => format!("ok {total}/{total}"),
        Some((n, why)) => format!("stopped at {n}/{total}: {why}"),
    };
    let kind = match (args.report.unwrap_or_default(), &stopped) {
        (Report::OnStop, None) => Report::None,
        (Report::OnStop, Some(_)) => Report::Full,
        (k, _) => k,
    };
    match r.report(kind, change) {
        Some(body) if !body.is_empty() => format!("{head}\n{body}"),
        _ => head,
    }
}

impl Run<'_> {
    fn win(&self, handle: u64) -> Option<&WinInfo> {
        self.wins.iter().find(|w| w.handle == handle)
    }

    fn window_by_id(&self, id: &str) -> Result<WinInfo, String> {
        let handle = self.sess.lock().unwrap().ids.win_handle(id).ok_or_else(|| format!("{id} is unknown; call look again"))?;
        let w = self.win(handle).cloned().ok_or_else(|| format!("{id} is closed or hidden; call look again"))?;
        self.policy.check(&w)?;
        Ok(w)
    }

    /// Work in this window from here on: an id, or part of its title or exe.
    fn use_window(&mut self, win: &str, wait: Duration) -> StepResult {
        let handle = if is_win_id(win) {
            self.window_by_id(win)?.handle
        } else {
            let want = win.trim().to_lowercase();
            let start = Instant::now();
            loop {
                let fits = |w: &&WinInfo| {
                    let exe = w.exe.to_lowercase();
                    exe == want || exe.strip_suffix(".exe") == Some(&want)
                };
                // Front to back, so the one used last wins; the exe is surer than a title.
                let found = self.wins.iter().find(fits).or_else(|| self.wins.iter().find(|w| w.title.to_lowercase().contains(&want)));
                if let Some(w) = found.filter(|_| !want.is_empty()) {
                    self.policy.check(w)?;
                    break w.handle;
                }
                if start.elapsed() >= wait {
                    return Err(format!("no window matches {win:?}"));
                }
                self.ctl.sleep(50).map_err(|a| a.reason().to_string())?;
                self.refresh()?;
            }
        };
        (self.focus, self.named) = (Some(handle), Some(handle));
        Ok(())
    }

    fn refresh(&mut self) -> StepResult {
        self.wins = self.desk.windows().map_err(|e| e.to_string())?;
        self.fg = self.wins.iter().find(|w| w.focused).map(|w| w.handle);
        Ok(())
    }

    /// Open an app and work in its window.
    fn open(&mut self, name: &str) -> StepResult {
        self.refresh()?;
        let before: Vec<u64> = self.wins.iter().map(|w| w.handle).collect();
        let fg = self.fg;
        self.desk.launch(name).map_err(|e| e.to_string())?;
        let stem = name.rsplit(['\\', '/']).next().unwrap_or(name).to_lowercase();
        let stem = stem.strip_suffix(".exe").unwrap_or(&stem).to_string();
        let start = Instant::now();
        loop {
            self.ctl.sleep(30).map_err(|a| a.reason().to_string())?;
            self.refresh()?;
            let waited = start.elapsed();
            let new = |w: &&WinInfo| !before.contains(&w.handle);
            let ready = self.wins.iter().find(|w| new(w) && w.focused);
            // Not everything takes the front, and some apps reuse a window they have.
            let late = || self.wins.iter().find(new).filter(|_| waited.as_millis() > 500);
            let same = || {
                self.wins.iter().find(|w| {
                    waited.as_millis() > 1500
                        && ((w.focused && Some(w.handle) != fg) || w.exe.to_lowercase().contains(&stem) || w.title.to_lowercase().contains(&stem))
                })
            };
            if let Some(w) = ready.or_else(late).or_else(same).cloned() {
                self.policy.check(&w)?;
                self.front(w.handle)?;
                self.named = Some(w.handle);
                return Ok(());
            }
            if waited >= OPEN_FOR {
                return Err(format!("{name:?} was started but showed no window"));
            }
        }
    }

    /// Where a target given by name may be: the window in front when it belongs
    /// to the app we work in (its dialogs and menus), then that app's window.
    fn search(&self) -> Vec<WinInfo> {
        let main = self.focus.or(self.named).and_then(|h| self.win(h));
        let front = self.fg.and_then(|h| self.win(h)).filter(|f| main.is_none_or(|m| m.pid == f.pid));
        let mut out: Vec<WinInfo> = front.into_iter().chain(main).cloned().collect();
        out.dedup_by_key(|w| w.handle);
        out
    }

    /// Find what `name` means, waiting for it to appear. The key is None for
    /// text drawn as pixels.
    fn find(&mut self, name: &str, field: bool) -> Result<(u64, Option<Vec<i32>>, Point), String> {
        let start = Instant::now();
        loop {
            self.refresh()?;
            let mut why = format!("{name:?} is not on screen");
            let mains = self.search();
            // An open menu comes first: it is what the last step brought up.
            let menus = if field { vec![] } else { mains.first().map(|m| self.desk.popups(m.pid)).unwrap_or_default() };
            let host = mains.first().map(|m| m.handle);
            let n = menus.len();
            for (i, w) in menus.into_iter().chain(mains).enumerate() {
                // Bringing a menu to the front would close it.
                let owner = if i < n { host.unwrap_or(w.handle) } else { w.handle };
                self.policy.check(&w)?;
                let Ok(tree) = self.desk.tree(w.handle) else { continue };
                let (mut lines, _) = prune(&tree, &TreeOpts { max: 5000, ..TreeOpts::default() });
                let off = by_name(&lines, name, field).iter().all(|l| l.flags.disabled);
                if !off {
                    lines.retain(|l| !l.flags.disabled);
                }
                match by_name(&lines, name, field)[..] {
                    [] => {}
                    [_] if off => why = format!("{name:?} is disabled"),
                    [l] => {
                        if l.flags.password {
                            self.secret_fields.push(name.to_string());
                        }
                        return Ok((owner, Some(l.key.clone()), l.rect.center()));
                    }
                    ref many => {
                        let mut sess = self.sess.lock().unwrap();
                        let list: Vec<String> = many
                            .iter()
                            .take(6)
                            .enumerate()
                            .map(|(i, l)| format!("{name}#{} = {}", i + 1, super::format::line_text(l, w.handle, &mut sess.ids)))
                            .collect();
                        return Err(format!("{} things match {name:?}; pick one:\n{}", many.len(), list.join("\n")));
                    }
                }
                if field || i < n || off && why.ends_with("disabled") {
                    continue;
                }
                let drawn = pixels::read(self.desk, self.policy, &w, &self.wins, &tree, false, &mut self.sess.lock().unwrap().ocr);
                if let Some(Ok(d)) = drawn {
                    let want = name.trim().to_lowercase();
                    let exact: Vec<_> = d.lines.iter().filter(|l| l.text.trim().to_lowercase() == want).collect();
                    let part: Vec<_> = d.lines.iter().filter(|l| want.len() > 1 && l.text.to_lowercase().contains(&want)).collect();
                    match if exact.is_empty() { &part } else { &exact }[..] {
                        [] => {}
                        [l] => return Ok((owner, None, l.rect.center())),
                        ref many => return Err(format!("{name:?} is drawn {} times; click one by point:\n{}", many.len(), pixels::text(&many.iter().map(|l| (*l).clone()).collect::<Vec<_>>()))),
                    }
                }
            }
            if start.elapsed() >= FIND_FOR {
                return Err(why);
            }
            self.ctl.sleep(50).map_err(|a| a.reason().to_string())?;
        }
    }

    /// A field to type into: its window and element key.
    fn field(&mut self, t: &str) -> Result<(u64, Vec<i32>), String> {
        if is_elem_id(t) {
            let (h, key, _) = self.element(t)?;
            return Ok((h, key));
        }
        let (h, key, _) = self.find(t, true)?;
        Ok((h, key.ok_or("not a field")?))
    }

    /// After a step: let its effect show before the next one relies on it.
    fn between(&self, done: &Step, next: &Step) {
        if !matches!(done, Step::Click { .. } | Step::Key { .. } | Step::Select { .. } | Step::Drag { .. } | Step::Type { enter: Some(true), .. }) {
            return;
        }
        match next {
            // These wait by themselves.
            Step::Wait { .. } | Step::Waitfor { .. } | Step::Open { .. } | Step::Use { .. } => {}
            Step::Key { .. } if matches!(done, Step::Key { .. }) => std::thread::sleep(Duration::from_millis(30)),
            // The old screen may still show a button of the same name, or hold
            // the focus the text is meant for.
            _ => {
                let now = self.frame();
                self.settle(&now, BETWEEN, BETWEEN_STILL, BETWEEN_NONE);
            }
        }
    }

    /// Wait up to `ms`. Ends early once the screen has changed and then come to
    /// rest: what was being waited for has happened.
    fn pause(&self, ms: u64) -> StepResult {
        const LOOK_EVERY: u64 = 100;
        const RESTED: Duration = Duration::from_millis(800);
        let start = Instant::now();
        let total = Duration::from_millis(ms);
        let mut last = self.frame();
        let mut moved_at = None;
        while start.elapsed() < total {
            let left = total.saturating_sub(start.elapsed()).as_millis() as u64;
            self.ctl.sleep(left.min(LOOK_EVERY)).map_err(|a| a.reason().to_string())?;
            let now = self.frame();
            if moved(&last, &now) {
                moved_at = Some(Instant::now());
            }
            last = now;
            if moved_at.is_some_and(|t: Instant| t.elapsed() >= RESTED) {
                break;
            }
        }
        Ok(())
    }

    /// The step as it can be replayed later: names instead of ids, a place in
    /// the window instead of on the screen. None: not worth keeping.
    fn portable(&self, step: &Step) -> Option<Step> {
        let sess = self.sess.lock().unwrap();
        let elem = |id: &str, field: bool| -> Option<String> {
            if !is_elem_id(id) {
                return Some(id.to_string());
            }
            let (h, key) = sess.ids.elem_key(id)?;
            name_of(sess.last.get(&h)?, &key, field)
        };
        let inside = |p: Point, h: Option<u64>| -> Target {
            let w = h.and_then(|h| self.win(h)).cloned().or_else(|| self.desk.window_of_point(p).ok().flatten());
            let Some(w) = w else { return Target::Point(p) };
            let drawn = sess.pixels.get(&w.handle).and_then(|d| d.iter().find(|l| l.rect.contains(p)));
            match drawn {
                Some(l) => Target::Id(l.text.clone()),
                None => Target::InWindow { wx: p.x - w.rect.x, wy: p.y - w.rect.y },
            }
        };
        let target = |t: &Target| -> Target {
            match t {
                Target::Id(id) => elem(id, false).map(Target::Id).unwrap_or_else(|| {
                    let at = sess.ids.elem_key(id).and_then(|(h, k)| {
                        let r = sess.last.get(&h)?.iter().find(|l| l.key == k)?.rect;
                        Some((r.center(), h))
                    });
                    at.map_or_else(|| t.clone(), |(p, h)| inside(p, Some(h)))
                }),
                Target::Point(p) => inside(*p, None),
                Target::InWindow { .. } => t.clone(),
            }
        };
        let field = |id: &str| elem(id, true).unwrap_or_else(|| id.to_string());
        Some(match step {
            Step::Click { target: t, button, count } => Step::Click { target: target(t), button: *button, count: *count },
            Step::Move { target: t } => Step::Move { target: target(t) },
            Step::Drag { from, to } => Step::Drag { from: target(from), to: target(to) },
            Step::Scroll { target: t, dx, dy } => Step::Scroll { target: t.as_ref().map(target), dx: *dx, dy: *dy },
            Step::Type { text, into, clear, enter } => {
                Step::Type { text: text.clone(), into: into.as_deref().map(field), clear: *clear, enter: *enter }
            }
            Step::Set { values } => {
                let password = |id: &String| {
                    sess.ids.elem_key(id).is_some_and(|(h, k)| sess.last.get(&h).is_some_and(|v| v.iter().any(|l| l.key == k && l.flags.password)))
                };
                Step::Set {
                    values: values.iter().map(|(k, v)| (field(k), if password(k) { "{{password}}".into() } else { v.clone() })).collect(),
                }
            }
            Step::Select { ids } => Step::Select { ids: ids.iter().map(|i| elem(i, false).unwrap_or_else(|| i.clone())).collect() },
            Step::Use { win, .. } if is_win_id(win) => return None, // the app's name is noted by `remember`
            other => other.clone(),
        })
    }

    /// Note a step that worked, for `skill save`.
    fn remember(&self, step: Option<Step>) {
        let Some(mut step) = step else { return };
        match &mut step {
            Step::Type { text, .. } if self.secret => *text = "{{password}}".into(),
            Step::Set { values } => {
                values.iter_mut().filter(|(k, _)| self.secret_fields.contains(k)).for_each(|(_, v)| *v = "{{password}}".into())
            }
            _ => {}
        }
        let exe = self.focus.and_then(|h| self.win(h)).map(|w| w.exe.clone());
        let mut sess = self.sess.lock().unwrap();
        if exe.is_some() && sess.history_win != exe {
            if !matches!(step, Step::Open { .. } | Step::Use { .. }) {
                sess.history.push(Step::Use { win: exe.clone().unwrap_or_default(), open: self.focus.and_then(|h| self.desk.app_of(h)) });
            }
            sess.history_win = exe;
        }
        sess.history.push(step);
    }

    /// What the window in front looks like now, as hashes; None if it is off limits.
    fn frame(&self) -> Option<Frame> {
        let w = self.desk.foreground().ok()?.filter(|w| !w.minimized)?;
        self.policy.check(&w).ok()?;
        self.desk.frame(w.rect).ok()
    }

    /// Wait until the window in front stops changing, at most `max`. Also says
    /// how long it took to change at all, if it did.
    fn settle(&self, before: &Option<Frame>, max: Duration, quiet: Duration, none: Duration) -> (Option<Frame>, Option<Duration>) {
        let start = Instant::now();
        let mut last = self.frame();
        // Even a few cells (a label, a pressed button) show that the app reacted.
        let differs = |a: &Option<Frame>, b: &Option<Frame>| a != b;
        let mut reacted = differs(before, &last);
        let mut first = reacted.then_some(Duration::ZERO);
        let mut still = Instant::now();
        while start.elapsed() < max && still.elapsed() < if reacted { quiet } else { none } {
            std::thread::sleep(POLL.min(max.saturating_sub(start.elapsed())));
            let now = self.frame();
            reacted |= differs(&last, &now);
            if reacted && first.is_none() {
                first = Some(start.elapsed());
            }
            if moved(&last, &now) {
                still = Instant::now();
            }
            last = now;
        }
        (last, first)
    }

    /// Bring a window forward before input goes to it.
    fn front(&mut self, handle: u64) -> StepResult {
        if self.fg != Some(handle) {
            self.desk.focus_window(handle).map_err(|e| e.to_string())?;
            self.fg = Some(handle);
        }
        self.focus = Some(handle);
        Ok(())
    }

    /// An element id from `look`: its window handle and runtime key, checked.
    fn element(&mut self, id: &str) -> Result<(u64, Vec<i32>, Point), String> {
        let (handle, key) = self
            .sess
            .lock()
            .unwrap()
            .ids
            .elem_key(id)
            .ok_or_else(|| format!("{id} is unknown; call look again"))?;
        let w = self.win(handle).cloned().ok_or_else(|| format!("{id}'s window is closed; call look again"))?;
        self.policy.check(&w)?;
        let rect = self
            .desk
            .elem_rect(handle, &key)
            .map_err(|e| e.to_string())?
            .ok_or_else(|| format!("{id} no longer exists; call look again"))?;
        Ok((handle, key, rect.center()))
    }

    /// A screen point for any target, plus the window it belongs to.
    fn point(&mut self, t: &Target) -> Result<(Point, Option<u64>), String> {
        match t {
            Target::Id(id) if is_elem_id(id) => {
                let (h, _, p) = self.element(id)?;
                Ok((p, Some(h)))
            }
            Target::Id(name) => {
                let (h, _, p) = self.find(name, false)?;
                Ok((p, Some(h)))
            }
            Target::InWindow { wx, wy } => {
                let h = self.focus.or(self.fg).ok_or("no window to click in")?;
                let w = self.win(h).cloned().ok_or("that window is closed")?;
                if *wx < 0 || *wy < 0 || *wx >= w.rect.w || *wy >= w.rect.h {
                    return Err(format!("{wx},{wy} is outside the window, which is now {}x{}", w.rect.w, w.rect.h));
                }
                self.named = Some(h);
                self.point(&Target::Point(Point { x: w.rect.x + wx, y: w.rect.y + wy }))
            }
            Target::Point(p) => match self.desk.window_of_point(*p).map_err(|e| e.to_string())? {
                Some(mut w) => {
                    // Meant for one app: never let another app that lies in front take the click.
                    if let Some(named) = self.named.and_then(|h| self.win(h)).cloned() {
                        if w.pid != named.pid && named.rect.contains(*p) {
                            self.front(named.handle)?;
                            w = self.desk.window_of_point(*p).map_err(|e| e.to_string())?.unwrap_or(w);
                        }
                        if w.pid != named.pid {
                            return Err(format!("{},{} belongs to {}, not to {}; call look again", p.x, p.y, w.exe, named.exe));
                        }
                    }
                    self.policy.check(&w)?;
                    Ok((*p, Some(w.handle)))
                }
                None => Ok((*p, None)),
            },
        }
    }

    /// For keyboard steps without a target: the window keys will go to.
    fn keyboard_window(&mut self) -> StepResult {
        let target = self.focus.or(self.fg);
        if let Some(h) = target {
            if let Some(w) = self.win(h).cloned() {
                self.policy.check(&w)?;
            }
            self.front(h)?;
        }
        Ok(())
    }

    fn key(&self, k: KeyCombo, repeat: u8) -> StepResult {
        self.desk.key(&k, repeat).map_err(|e| e.to_string())
    }

    /// Ask the user before a step that loses or sends something.
    fn permit(&mut self, step: &Step) -> StepResult {
        let exe = self.focus.or(self.fg).and_then(|h| self.win(h)).map(|w| w.exe.clone()).unwrap_or_default();
        let risky = match step {
            Step::Click { target: Target::Id(t), .. } => Some(self.label(t)).filter(|n| danger::name(n)).map(|n| format!("click \"{n}\"")),
            Step::Select { .. } | Step::Drag { .. } => None,
            Step::Key { keys, .. } => parse_keys(keys).ok().filter(|k| danger::key(k, &exe)).map(|_| format!("press {keys}")),
            _ => None,
        };
        let Some(what) = risky.filter(|_| self.policy.asks()) else { return Ok(()) };
        let what = if exe.is_empty() { what } else { format!("{what} in {exe}") };
        let yes = self.desk.confirm(&what);
        self.ctl.forgive_input();
        if yes { Ok(()) } else { Err(format!("the user did not allow it: {what}. Do not try another way; ask them.")) }
    }

    /// The text of a click target: as written, or of the element an id stands for.
    fn label(&self, target: &str) -> String {
        if !is_elem_id(target) {
            return target.to_string();
        }
        let sess = self.sess.lock().unwrap();
        let Some((handle, key)) = sess.ids.elem_key(target) else { return String::new() };
        sess.last.get(&handle).and_then(|lines| lines.iter().find(|l| l.key == key)).map(|l| l.name.clone()).unwrap_or_default()
    }

    fn exec(&mut self, step: &Step) -> StepResult {
        let err = |e: anyhow::Error| e.to_string();
        match step {
            Step::Click { target, button, count } => {
                let (p, h) = self.point(target)?;
                if let Some(h) = h {
                    self.front(h)?;
                }
                self.desk.click(p, button.unwrap_or(Button::Left), count.unwrap_or(1)).map_err(err)
            }
            Step::Move { target } => {
                let (p, _) = self.point(target)?;
                self.desk.move_to(p).map_err(err)
            }
            Step::Drag { from, to } => {
                let (a, h) = self.point(from)?;
                let (b, _) = self.point(to)?;
                if let Some(h) = h {
                    self.front(h)?;
                }
                self.desk.drag(a, b).map_err(err)
            }
            Step::Scroll { target, dx, dy } => {
                let at = match target {
                    Some(t) => Some(self.point(t)?.0),
                    None => None,
                };
                self.desk.scroll(at, dx.unwrap_or(0), *dy).map_err(err)
            }
            Step::Type { text, into, clear, enter } => {
                match into {
                    Some(id) => {
                        let (h, key) = self.field(id)?;
                        self.front(h)?;
                        self.desk.focus_elem(h, &key).map_err(err)?;
                    }
                    None => self.keyboard_window()?,
                }
                self.secret = self.desk.focus_is_password();
                if clear.unwrap_or(false) {
                    self.clear_field()?;
                }
                self.desk.type_text(text).map_err(err)?;
                if enter.unwrap_or(false) {
                    self.key(plain(KeyName::Enter), 1)?;
                }
                Ok(())
            }
            Step::Key { keys, repeat } => {
                let k = parse_keys(keys)?;
                self.keyboard_window()?;
                self.key(k, repeat.unwrap_or(1))
            }
            Step::Set { values } => {
                for (id, v) in values {
                    self.ctl.checkpoint().map_err(|a| a.reason().to_string())?;
                    let (h, key) = self.field(id)?;
                    self.front(h)?;
                    if !self.desk.set_value(h, &key, v).map_err(err)? {
                        self.desk.focus_elem(h, &key).map_err(err)?;
                        self.clear_field()?;
                        self.desk.type_text(v).map_err(err)?;
                    }
                }
                Ok(())
            }
            Step::Select { ids } => {
                for (i, id) in ids.iter().enumerate() {
                    self.ctl.checkpoint().map_err(|a| a.reason().to_string())?;
                    let (p, h) = self.point(&Target::Id(id.clone()))?;
                    if let Some(h) = h {
                        self.front(h)?;
                    }
                    if i == 0 {
                        self.desk.click(p, Button::Left, 1).map_err(err)?;
                    } else {
                        self.desk.ctrl_click(p).map_err(err)?;
                    }
                }
                Ok(())
            }
            Step::Open { name } => self.open(name),
            Step::Use { win, open } => {
                self.refresh()?;
                match (self.use_window(win, if open.is_some() { Duration::ZERO } else { FIND_FOR }), open) {
                    (Err(e), Some(app)) if e.starts_with("no window") => self.open(app)?,
                    (r, _) => r?,
                }
                match self.focus {
                    Some(h) => self.front(h),
                    None => Ok(()),
                }
            }
            Step::Wait { ms } => self.pause(*ms),
            Step::Waitfor { text, gone, timeout_ms } => self.wait_for(text, gone.unwrap_or(false), timeout_ms.unwrap_or(DEFAULT_WAITFOR_MS)),
        }
    }

    fn clear_field(&self) -> StepResult {
        self.key(KeyCombo { ctrl: true, ..plain(KeyName::Char('a')) }, 1)?;
        self.key(plain(KeyName::Delete), 1)
    }

    fn wait_for(&mut self, text: &str, gone: bool, timeout_ms: u64) -> StepResult {
        let h = self.focus.or(self.fg).ok_or("waitfor needs win")?;
        let needle = text.to_lowercase();
        let start = Instant::now();
        loop {
            let tree = self.desk.tree(h).map_err(|e| e.to_string())?;
            let (lines, _) = prune(&tree, &TreeOpts { max: 5000, ..TreeOpts::default() });
            let mut found = lines.iter().any(|l| {
                l.name.to_lowercase().contains(&needle)
                    || l.value.as_deref().is_some_and(|v| v.to_lowercase().contains(&needle))
            });
            if !found {
                let wins = self.desk.windows().map_err(|e| e.to_string())?;
                if let Some(w) = wins.iter().find(|w| w.handle == h) {
                    self.policy.check(w)?;
                    if let Some(Ok(drawn)) = pixels::read(self.desk, self.policy, w, &wins, &tree, false, &mut self.sess.lock().unwrap().ocr) {
                        found = drawn.lines.iter().any(|l| l.text.to_lowercase().contains(&needle));
                    }
                }
            }
            if found != gone {
                return Ok(());
            }
            if start.elapsed() >= Duration::from_millis(timeout_ms) {
                return Err(format!("waitfor timed out after {timeout_ms} ms"));
            }
            self.ctl.sleep(50.min(timeout_ms)).map_err(|a| a.reason().to_string())?;
        }
    }

    /// What the AI sees after the steps: what changed, or a new window in full.
    fn report(&mut self, kind: Report, change: Option<Change>) -> Option<String> {
        if kind == Report::None {
            return None;
        }
        let wins = self.desk.windows().ok()?;
        let now_fg = wins.iter().find(|w| w.focused).cloned();
        let target = self.focus.or(self.fg);
        let (win, new_window) = match (&now_fg, target) {
            (Some(f), Some(t)) if f.handle != t => (f.clone(), true),
            (_, Some(t)) => (wins.iter().find(|w| w.handle == t)?.clone(), false),
            (Some(f), None) => (f.clone(), true),
            (None, None) => return None,
        };
        let mut sess = self.sess.lock().unwrap();
        let sess = &mut *sess;
        if let Err(e) = self.policy.check(&win) {
            return Some(format!("{}\n({e})", super::format::win_line(&win, &mut sess.ids)));
        }
        let tree = match self.desk.tree(win.handle) {
            Ok(t) => t,
            Err(e) => return Some(format!("(could not read the window: {e})")),
        };
        let (lines, hidden) = prune(&tree, &TreeOpts::default());
        sess.reported = Some((win.handle, win.exe.clone()));
        let drawn = pixels::read(self.desk, self.policy, &win, &wins, &tree, false, &mut sess.ocr);
        let text = match (kind, new_window, sess.last.get(&win.handle)) {
            (Report::Diff, false, Some(before)) => {
                let mut parts = Vec::new();
                let d = diff(before, &lines, win.handle, &mut sess.ids);
                if d != "no changes" {
                    parts.push(d);
                }
                if let Some(Ok(now)) = &drawn {
                    parts.push(pixels::diff(sess.pixels.get(&win.handle).map_or(&[], |v| v), &now.lines));
                }
                parts.retain(|p| !p.is_empty());
                match (parts.is_empty(), change) {
                    (false, _) => {
                        let all = parts.join("\n");
                        match all.lines().count().saturating_sub(REPORT_LINES) {
                            0 => all,
                            more => format!("{}\n… {more} more changes (look shows them)", all.lines().take(REPORT_LINES).collect::<Vec<_>>().join("\n")),
                        }
                    }
                    (true, Some(c)) if c.cells > STILL_CELLS => {
                        let r = c.area;
                        format!("no text changes, but the picture changed at {},{} {}x{} (act shot=true shows the window)", r.x, r.y, r.w, r.h)
                    }
                    (true, _) => "no changes".into(),
                }
            }
            _ => {
                let shown = &lines[..lines.len().min(REPORT_LINES)];
                pixels::append(tree_text(&win, shown, hidden + lines.len() - shown.len(), &mut sess.ids), &drawn)
            }
        };
        if let Some(Ok(now)) = drawn {
            sess.pixels.insert(win.handle, now.lines);
        }
        sess.last.insert(win.handle, lines);
        Some(text)
    }
}

fn plain(key: KeyName) -> KeyCombo {
    KeyCombo { ctrl: false, alt: false, shift: false, win: false, key }
}
