//! MCP tools. Each tool turns its arguments into calls on `core` and `Desktop`.

use crate::config::Config;
use crate::core::control::Control;
use crate::core::format;
use crate::core::log::ActionLog;
use crate::core::model::{AppOp, Rect, WinInfo};
use crate::core::policy::Policy;
use crate::core::session::Session;
use crate::core::shot::ShotArgs;
use crate::core::skills::{self, Skill, Store};
use crate::core::steps::{ActArgs, Report, Step};
use crate::tools::system::SystemArgs;
use crate::tools::util::UtilArgs;
use crate::tools::web::{self, WebArgs};
use crate::platform::Desktop;
use rmcp::handler::server::{router::tool::ToolRouter, wrapper::Parameters};
use rmcp::model::{CallToolResult, ContentBlock, Implementation, ServerCapabilities, ServerConfig};
use rmcp::schemars::{self, JsonSchema};
use rmcp::{ServerHandler, tool, tool_handler, tool_router};
use serde::Deserialize;
use std::sync::{Arc, Mutex};

#[derive(Deserialize, JsonSchema, Default)]
pub struct LookArgs {
    /// Window id (w1). Omit for the list of screens and windows.
    pub win: Option<String>,
    /// Only elements whose name, value or role contains this text.
    pub find: Option<String>,
    /// Only what changed since the last look at this window.
    pub since: Option<bool>,
    /// Max element lines (default 400).
    pub max: Option<usize>,
    /// Include elements scrolled out of view.
    pub offscreen: Option<bool>,
    /// Also read text drawn as pixels in the whole window (done anyway where elements are missing).
    pub ocr: Option<bool>,
}

#[derive(Deserialize, JsonSchema)]
pub struct AppArgs {
    pub op: AppOp,
    /// For launch: app name, path, URL or Start Menu name.
    pub name: Option<String>,
    /// Window id (w1) for every op except launch.
    pub win: Option<String>,
    /// For move: new position and size.
    pub rect: Option<Rect>,
}

/// How the AI should work, to be fast. Sent once per conversation.
const HOW_TO: &str = "Be fast; each call costs seconds and tokens.
1. Do the whole task in one act, naming targets by their visible text. A named target is waited for: no wait before it.
2. Waiting for a result: waitfor its text, not wait.
3. act's answer shows what changed. Do not look or shot to confirm it.
4. To check by eye, put shot=true in that same act (never a separate shot call after act). Use it when text cannot tell: a video, a picture, a colour, a slider.
5. Prefer keys (ctrl+l, ctrl+t, media keys) over hunting for buttons.
6. A skill, or a 'worked here before' line, that fits: use it.";

/// Pictures sent to check a result: small enough to be read fast.
const CHECK_WIDTH: u32 = 800;
/// When the user keeps pictures off, the few that are needed are smaller still.
const SPARING_WIDTH: u32 = 640;
const WORKED: &str = "worked as before";
const CHECK_QUALITY: u8 = 50;

/// Steps kept for `skill save`.
const HISTORY: usize = 300;

#[derive(Deserialize, JsonSchema, Clone, Copy, PartialEq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum SkillOp {
    Run,
    Save,
    Show,
    List,
    Delete,
}

#[derive(Deserialize, JsonSchema)]
pub struct SkillArgs {
    pub op: SkillOp,
    pub name: Option<String>,
    /// run: the skill's blanks. save: values in the steps that change each time, to become blanks.
    pub args: Option<std::collections::BTreeMap<String, String>>,
    /// save: what it does, in a few words.
    pub note: Option<String>,
    /// save: only the last n steps that worked (default: all since the last save).
    pub last: Option<usize>,
    /// save: use these steps (same form as act's) instead.
    pub steps: Option<Vec<serde_json::Value>>,
    /// show: recorded picture of `step`, else of the end.
    pub shot: Option<bool>,
    pub step: Option<usize>,
}

#[derive(Clone)]
pub struct Nuchdesk {
    desk: Arc<dyn Desktop>,
    sess: Arc<Mutex<Session>>,
    cfg: Arc<Config>,
    ctl: Arc<Control>,
    policy: Arc<Policy>,
    log: Arc<ActionLog>,
    /// The AI app's MCP client name (claude-ai, claude-code, codex...).
    client: Arc<Mutex<String>>,
    tool_router: ToolRouter<Self>,
}

/// Drop schema noise the AI does not need ("format": "uint8", "minimum": 0, ...);
/// tools/list is sent with every conversation, so every character costs tokens.
fn slim_schema(v: &mut serde_json::Value) {
    match v {
        serde_json::Value::Object(o) => {
            let numeric = match o.get("type") {
                Some(serde_json::Value::String(t)) => t == "integer" || t == "number",
                Some(serde_json::Value::Array(ts)) => ts.iter().any(|t| t == "integer" || t == "number"),
                _ => false,
            };
            if numeric {
                for k in ["format", "minimum", "maximum"] {
                    o.remove(k);
                }
            }
            o.remove("$schema");
            // Optional already says it may be left out; no need to allow null too.
            if let Some(serde_json::Value::Array(ts)) = o.get_mut("type") {
                ts.retain(|t| t != "null");
                if let [one] = &ts[..] {
                    let one = one.clone();
                    o.insert("type".into(), one);
                }
            }
            if let Some(serde_json::Value::Array(any)) = o.get_mut("anyOf") {
                any.retain(|t| t["type"] != "null");
                if let [serde_json::Value::Object(one)] = &any[..] {
                    let one = one.clone();
                    o.remove("anyOf");
                    o.extend(one);
                }
            }
            if o.get("additionalProperties") == Some(&serde_json::Value::Bool(false)) {
                o.remove("additionalProperties");
            }
            for child in o.values_mut() {
                slim_schema(child);
            }
        }
        serde_json::Value::Array(a) => a.iter_mut().for_each(slim_schema),
        _ => {}
    }
}

/// `name(blank, blank): note`
fn skill_line((name, s): &(String, Skill)) -> String {
    let taped = if Store::open().is_some_and(|st| st.frame_count(name) > 0) { " [recorded: show shot=true]" } else { "" };
    let p = skills::params(&s.steps);
    let p = if p.is_empty() { String::new() } else { format!("({})", p.join(", ")) };
    let note = if s.note.is_empty() { String::new() } else { format!(": {}", format::cut(&s.note, 80)) };
    format!("{name}{p}{note}{taped}")
}

fn err(e: impl std::fmt::Display) -> String {
    format!("error: {e}")
}

#[tool_router(router = tool_router)]
impl Nuchdesk {
    /// Read the ask-or-auto mode from this file whenever it matters.
    pub fn watch_settings(&mut self, path: Option<std::path::PathBuf>) {
        if let Some(p) = Arc::get_mut(&mut self.policy) {
            p.live = path;
        }
    }

    pub fn new(desk: Arc<dyn Desktop>, cfg: Config, ctl: Arc<Control>, log: ActionLog) -> Self {
        let enable_system = cfg.enable_system;
        Nuchdesk {
            desk,
            sess: Arc::new(Mutex::new(Session { pace: crate::core::pace::Pace::open(), ..Session::default() })),
            policy: Arc::new(Policy::from_config(&cfg)),
            cfg: Arc::new(cfg),
            ctl,
            log: Arc::new(log),
            client: Arc::new(Mutex::new(String::new())),
            tool_router: {
                let mut r = Self::tool_router();
                if !enable_system {
                    r.remove_route("system");
                }
                for route in r.map.values_mut() {
                    let mut schema = serde_json::Value::Object((*route.attr.input_schema).clone());
                    slim_schema(&mut schema);
                    if let serde_json::Value::Object(o) = schema {
                        route.attr.input_schema = Arc::new(o);
                    }
                }
                r
            },
        }
    }

    /// See the desktop as text: screens and windows, or one window's elements (win=w1).
    #[tool(annotations(read_only_hint = true))]
    async fn look(&self, Parameters(args): Parameters<LookArgs>) -> CallToolResult {
        let me = self.clone();
        tokio::task::spawn_blocking(move || {
            let win = args.win.clone();
            let text = me.look_text(args).unwrap_or_else(err);
            me.answer(text, win.map(|w| serde_json::json!({ "win": w })))
        })
        .await
        .unwrap_or_else(|e| CallToolResult::success(vec![ContentBlock::text(err(e))]))
    }

    /// Run steps in order.
    /// Name targets by visible text ("Save"): it is waited for, so do a whole task in one call,
    /// no look first. Returns what changed.
    #[tool]
    async fn act(&self, Parameters(args): Parameters<ActArgs>) -> CallToolResult {
        let me = self.clone();
        tokio::task::spawn_blocking(move || {
            let asked = args.shot.unwrap_or(false);
            let text = me.act_text(args);
            // With pictures off, one is only sent when the text cannot vouch
            // for the result; memory saying it worked as before is enough.
            if asked && !me.cfg.pictures && text.contains(WORKED) {
                return me.answer(format!("{text}\n(no picture: the text confirms it)"), None);
            }
            if asked {
                // The window just worked in, in the same answer: no extra call.
                let win = {
                    let mut sess = me.sess.lock().unwrap();
                    let at = sess.reported.as_ref().map(|r| r.0);
                    at.map(|h| sess.ids.win_id(h))
                };
                let width = if me.cfg.pictures { CHECK_WIDTH } else { SPARING_WIDTH };
                return me.with_picture(text, serde_json::json!({ "win": win, "max_width": width, "quality": CHECK_QUALITY }));
            }
            me.answer(text, Some(serde_json::json!({ "changed": true, "max_width": CHECK_WIDTH, "quality": CHECK_QUALITY })))
        })
        .await
        .unwrap_or_else(|e| CallToolResult::success(vec![ContentBlock::text(err(e))]))
    }

    /// Open an app, or focus/move/min/max/restore/close a window.
    #[tool]
    async fn app(&self, Parameters(args): Parameters<AppArgs>) -> String {
        let me = self.clone();
        tokio::task::spawn_blocking(move || me.app_op(args).unwrap_or_else(err)).await.unwrap_or_else(err)
    }

    /// Read a web page as text: the one a browser window shows (win=w1), or fetch a public url.
    #[tool(annotations(read_only_hint = true))]
    async fn web(&self, Parameters(args): Parameters<WebArgs>) -> String {
        let me = self.clone();
        tokio::task::spawn_blocking(move || me.web_text(args).unwrap_or_else(err)).await.unwrap_or_else(err)
    }

    /// Saved tasks that replay in one call; use one that fits.
    /// If a run stops midway, finish with act and save under the same name.
    #[tool]
    async fn skill(&self, Parameters(args): Parameters<SkillArgs>) -> CallToolResult {
        let me = self.clone();
        tokio::task::spawn_blocking(move || {
            let (op, name, asked, step) = (args.op, args.name.clone(), args.shot.unwrap_or(false), args.step);
            let text = me.skill_op(args).unwrap_or_else(err);
            // A run that stopped is when a picture is really needed: how that step should look.
            let want = match op {
                SkillOp::Show if asked => Some(step),
                SkillOp::Run => text.strip_prefix("stopped at ").and_then(|r| r.split_once('/')?.0.parse().ok()).map(Some),
                _ => None,
            };
            let mut content = vec![ContentBlock::text(text)];
            if let (Some(step), Some(name), Some(store)) = (want, name, Store::open()) {
                if let Some(jpeg) = store.frame(&name, step) {
                    use base64::Engine;
                    content.push(ContentBlock::text(match step {
                        Some(n) => format!("recorded: the screen before step {n}"),
                        None => "recorded: how it ended".into(),
                    }));
                    content.push(ContentBlock::image(base64::engine::general_purpose::STANDARD.encode(jpeg), "image/jpeg"));
                }
            }
            CallToolResult::success(content)
        })
        .await
        .unwrap_or_else(|e| CallToolResult::success(vec![ContentBlock::text(err(e))]))
    }

    /// Clipboard text (getclip, setclip) or a Windows notification (notify).
    #[tool]
    async fn util(&self, Parameters(args): Parameters<UtilArgs>) -> String {
        let me = self.clone();
        tokio::task::spawn_blocking(move || {
            let op = format!("{:?}", args.op).to_lowercase();
            let len = args.text.as_ref().map(|t| t.chars().count());
            let r = crate::tools::util::run(args);
            me.log.write("util", &op, "", if r.is_ok() { "ok" } else { "error" }, len);
            r.unwrap_or_else(err)
        })
        .await
        .unwrap_or_else(err)
    }

    /// Nuchdesk's state: idle, working, paused or stopped (by the user), the last step, the log file.
    #[tool(annotations(read_only_hint = true))]
    async fn status(&self) -> String {
        let (mode, step) = self.ctl.view();
        let mode = format!("{mode:?}").to_lowercase();
        let log = self.log.path().map_or("off".to_string(), |p| p.display().to_string());
        let system = if self.cfg.enable_system { "on" } else { "off" };
        let mut out = format!("mode: {mode}\nlast step: {}\nlog: {log}\nsystem tool: {system}", if step.is_empty() { "-" } else { &step });
        if mode == "stopped" {
            out.push_str("\nthe user stopped Nuchdesk; ask them to press Resume in the popup");
        }
        out
    }

    /// PowerShell, text files, registry, processes. Only present when the user enabled it.
    #[tool]
    async fn system(&self, Parameters(args): Parameters<SystemArgs>) -> String {
        let me = self.clone();
        tokio::task::spawn_blocking(move || {
            if let Err(a) = me.ctl.begin_and_wait() {
                return format!("{}; ask them to press Resume in the Nuchdesk popup", a.reason());
            }
            let op = format!("{:?}", args.op).to_lowercase();
            use crate::tools::system::SysOp;
            if matches!(args.op, SysOp::Ps | SysOp::Write | SysOp::Regset | SysOp::Kill) && me.policy.asks() {
                let what = args.cmd.clone().or(args.path.clone()).or(args.key.clone()).or(args.pid.map(|p| p.to_string())).unwrap_or_default();
                let what: String = what.chars().take(300).collect();
                if !me.desk.confirm(&format!("system {op}: {what}")) {
                    me.ctl.end();
                    return "the user did not allow it; ask them".to_string();
                }
            }
            me.ctl.set_step(format!("system {op}"));
            let target = args.path.clone().or(args.key.clone()).or(args.pid.map(|p| p.to_string())).unwrap_or_default();
            let len = args.cmd.as_ref().or(args.text.as_ref()).map(|t| t.chars().count());
            let r = crate::tools::system::run(args);
            me.log.write("system", &op, &target, if r.is_ok() { "ok" } else { "error" }, len);
            me.ctl.end();
            r.unwrap_or_else(err)
        })
        .await
        .unwrap_or_else(err)
    }

    /// Last resort, for looks and colors (up to ~1,200 tokens). look reads text in
    /// games and images. Default: the window in front.
    #[tool(annotations(read_only_hint = true))]
    async fn shot(&self, Parameters(args): Parameters<ShotArgs>) -> CallToolResult {
        let me = self.clone();
        let r = tokio::task::spawn_blocking(move || me.shot_image(args)).await;
        match r.map_err(anyhow::Error::from).and_then(|r| r) {
            Ok((jpeg, line)) => {
                use base64::Engine;
                let b64 = base64::engine::general_purpose::STANDARD.encode(jpeg);
                CallToolResult::success(vec![ContentBlock::image(b64, "image/jpeg"), ContentBlock::text(line)])
            }
            Err(e) => CallToolResult::success(vec![ContentBlock::text(err(e))]),
        }
    }
}

impl Nuchdesk {
    fn skill_op(&self, args: SkillArgs) -> anyhow::Result<String> {
        let store = Store::open().ok_or_else(|| anyhow::anyhow!("no folder for skills"))?;
        if args.op == SkillOp::List {
            let all = store.list();
            return Ok(if all.is_empty() { "no skills yet".into() } else { all.iter().map(skill_line).collect::<Vec<_>>().join("\n") });
        }
        let name = args.name.ok_or_else(|| anyhow::anyhow!("{:?} needs name", args.op))?;
        match args.op {
            SkillOp::List => unreachable!(),
            SkillOp::Run => self.run_skill(&store, &name, args.args.unwrap_or_default()),
            SkillOp::Show => Ok(skills::compact(&store.load(&name)?.steps).to_string()),
            SkillOp::Delete => {
                store.delete(&name)?;
                Ok("deleted".into())
            }
            SkillOp::Save => {
                let mut sess = self.sess.lock().unwrap();
                let steps: Vec<Step> = match args.steps {
                    Some(v) => serde_json::from_value(serde_json::Value::Array(v)).map_err(|e| anyhow::anyhow!("steps: {e}"))?,
                    None => skills::recent(&sess.history, args.last.unwrap_or(usize::MAX), sess.history_win.as_deref()),
                };
                anyhow::ensure!(!steps.is_empty(), "nothing to save: no steps have worked since the last save");
                let old = store.load(&name).ok();
                let mut blanks = if old.is_some() { sess.skill_args.clone() } else { Default::default() };
                blanks.extend(args.args.unwrap_or_default());
                let steps = skills::tidy(skills::blank(&steps, &blanks));
                let note = args.note.or(old.map(|o| o.note)).unwrap_or_default();
                let was_daily = store.replace(&name, Skill { note, daily: None, auto: false, steps: steps.clone() })?;
                sess.history.clear();
                sess.history_win = None;
                let ask = skills::params(&steps);
                let ask = if ask.is_empty() { String::new() } else { format!(", asks for {}", ask.join(", ")) };
                let daily = if was_daily { "\nits daily run is now off; the user can turn it on again in the Nuchdesk app" } else { "" };
                let list = steps.iter().map(crate::core::steps::describe).collect::<Vec<_>>().join("; ");
                Ok(format!("saved {} steps{ask}: {list}{daily}", steps.len()))
            }
        }
    }

    fn run_skill(&self, store: &Store, name: &str, args: std::collections::BTreeMap<String, String>) -> anyhow::Result<String> {
        let skill = store.load(name)?;
        let steps = skills::fill(&skill.steps, &args).map_err(anyhow::Error::msg)?;
        {
            let mut sess = self.sess.lock().unwrap();
            sess.history.clear();
            sess.history_win = None;
            sess.skill_args = args;
        }
        self.log.write("skill", name, "", "", None);
        let act = ActArgs { steps, win: None, report: Some(Report::OnStop), settle_ms: None, shot: None };
        Ok(crate::core::runner::run(self.desk.as_ref(), &self.sess, &self.ctl, &self.policy, &self.log, act))
    }

    /// Run a skill without an AI (`nuchdesk --run`). Err holds why it stopped.
    pub fn run_saved(&self, name: &str, args: std::collections::BTreeMap<String, String>) -> anyhow::Result<()> {
        let store = Store::open().ok_or_else(|| anyhow::anyhow!("no folder for skills"))?;
        let out = self.run_skill(&store, name, args)?;
        let first = out.lines().next().unwrap_or_default();
        anyhow::ensure!(first.starts_with("ok "), "{first}");
        Ok(())
    }

    /// What the tool says, with a picture after it when the user asked for pictures.
    fn answer(&self, text: String, shot: Option<serde_json::Value>) -> CallToolResult {
        match shot {
            Some(shot) if self.cfg.pictures => self.with_picture(text, shot),
            _ => CallToolResult::success(vec![ContentBlock::text(text)]),
        }
    }

    fn with_picture(&self, text: String, shot: serde_json::Value) -> CallToolResult {
        let mut content = vec![ContentBlock::text(text)];
        if let Some(Ok((jpeg, line))) = serde_json::from_value(shot).ok().map(|a| self.shot_image(a)) {
            use base64::Engine;
            content.push(ContentBlock::image(base64::engine::general_purpose::STANDARD.encode(jpeg), "image/jpeg"));
            content.push(ContentBlock::text(line));
        }
        CallToolResult::success(content)
    }

    fn act_text(&self, args: ActArgs) -> String {
        let me = self;
        let (from, seen_before) = {
            let mut sess = me.sess.lock().unwrap();
            sess.reported = None;
            if sess.history.len() > HISTORY {
                let extra = sess.history.len() - HISTORY / 2;
                sess.history.drain(..extra);
                // Name the app again: the step that did may be gone.
                sess.history_win = None;
            }
            (sess.history.len(), sess.last.clone())
        };
        let out = crate::core::runner::run(me.desk.as_ref(), &me.sess, &me.ctl, &me.policy, &me.log, args);
        if !out.starts_with("ok ") {
            return out;
        }
        match me.learn(from, &seen_before) {
            Some(more) => format!("{out}\n{more}"),
            None => out,
        }
    }

    /// Remember the steps that just worked; what to tell the AI about them.
    fn learn(&self, from: usize, seen_before: &std::collections::HashMap<u64, Vec<format::Line>>) -> Option<String> {
        if !self.cfg.learn {
            return None;
        }
        let (app, done, appeared, visible) = {
            let sess = self.sess.lock().unwrap();
            let done = sess.history[from.min(sess.history.len())..].to_vec();
            let (handle, app) = match &sess.reported {
                Some((h, app)) => (Some(*h), app.clone()),
                None => (None, sess.history_win.clone().unwrap_or_default()),
            };
            let now = handle.and_then(|h| sess.last.get(&h));
            let names = |v: &Vec<format::Line>| v.iter().filter(|l| !l.flags.password && !l.name.is_empty()).map(|l| l.name.clone()).collect::<Vec<_>>();
            let visible = now.map(names).unwrap_or_default();
            // Without an earlier read of the window there is nothing to compare with.
            let appeared = match handle.and_then(|h| seen_before.get(&h)) {
                Some(before) => {
                    let old: std::collections::HashSet<String> = names(before).into_iter().collect();
                    visible.iter().filter(|n| !old.contains(*n)).cloned().collect()
                }
                None => vec![],
            };
            (app.to_lowercase(), done, appeared, visible)
        };
        let noted = crate::core::recall::Recall::open()?.note(&app, &done, &appeared, &visible)?;
        let mut out = Vec::new();
        if let Some(p) = &noted.seen {
            out.push(format!("({WORKED}: \"{p}\" is there)"));
        }
        if let Some(p) = &noted.missing {
            out.push(format!("(check: before, this ended with \"{p}\", which is not there)"));
        }
        if let Some(name) = &noted.new_skill {
            out.push(format!("(now the skill \"{name}\": next time use skill op=run)"));
        }
        (!out.is_empty()).then(|| out.join("\n"))
    }

    /// Once per app and session: what has worked in it before.
    fn recalled(&self, app: &str) -> Option<String> {
        let app = app.to_lowercase();
        if !self.cfg.learn || !self.sess.lock().unwrap().told.insert(app.clone()) {
            return None;
        }
        let known = crate::core::recall::Recall::open()?.known(&app);
        (!known.is_empty()).then(|| format!("worked here before:\n{}", known.join("\n")))
    }

    fn look_text(&self, args: LookArgs) -> anyhow::Result<String> {
        let wins = self.desk.windows()?;
        let Some(id) = args.win else {
            let screens = self.desk.screens()?;
            let mut sess = self.sess.lock().unwrap();
            return Ok(format::overview(&screens, &wins, &mut sess.ids));
        };
        let win = self.find_window(&id, &wins)?;
        let recalled = self.recalled(&win.exe);
        let root = self.desk.tree(win.handle)?;
        let opts = format::TreeOpts {
            max: args.max.unwrap_or(400),
            find: args.find,
            offscreen: args.offscreen.unwrap_or(false),
        };
        let (lines, hidden) = format::prune(&root, &opts);
        let whole = args.ocr.unwrap_or(false) || (opts.find.is_some() && lines.is_empty());
        let mut drawn = crate::core::pixels::read(self.desk.as_ref(), &self.policy, &win, &wins, &root, whole, &mut self.sess.lock().unwrap().ocr);
        if let (Some(f), Some(Ok(d))) = (&opts.find, &mut drawn) {
            let f = f.to_lowercase();
            d.lines.retain(|l| l.text.to_lowercase().contains(&f));
        }
        let mut sess = self.sess.lock().unwrap();
        let sess = &mut *sess;
        if opts.find.is_some() {
            return Ok(crate::core::pixels::append(format::tree_text(&win, &lines, hidden, &mut sess.ids), &drawn));
        }
        let text = match (args.since.unwrap_or(false), sess.last.get(&win.handle)) {
            (true, Some(before)) => {
                let header = format::win_line(&win, &mut sess.ids);
                let mut body = crate::core::diff::diff(before, &lines, win.handle, &mut sess.ids);
                if let Some(Ok(now)) = &drawn {
                    let d = crate::core::pixels::diff(sess.pixels.get(&win.handle).map_or(&[], |v| v), &now.lines);
                    match (body == "no changes", d.is_empty()) {
                        (_, true) => {}
                        (true, false) => body = d,
                        (false, false) => body = format!("{body}\n{d}"),
                    }
                }
                format!("{header}\n{body}")
            }
            _ => crate::core::pixels::append(format::tree_text(&win, &lines, hidden, &mut sess.ids), &drawn),
        };
        if let Some(Ok(now)) = drawn {
            sess.pixels.insert(win.handle, now.lines);
        }
        sess.last.insert(win.handle, lines);
        Ok(match recalled {
            Some(r) => format!("{text}\n{r}"),
            None => text,
        })
    }

    fn app_op(&self, args: AppArgs) -> anyhow::Result<String> {
        self.ctl.begin_and_wait().map_err(|a| anyhow::anyhow!("{}; ask them to press Resume in the Nuchdesk popup", a.reason()))?;
        let r = self.app_op_inner(args);
        self.ctl.end();
        r
    }

    fn app_op_inner(&self, args: AppArgs) -> anyhow::Result<String> {
        let before = self.desk.windows()?;
        if args.op == AppOp::Launch {
            let name = args.name.ok_or_else(|| anyhow::anyhow!("launch needs name"))?;
            self.ctl.set_step(format!("open {name}"));
            let r = self.desk.launch(&name);
            self.log.write("app", "launch", &name, if r.is_ok() { "ok" } else { "error" }, None);
            r?;
            for _ in 0..170 {
                std::thread::sleep(std::time::Duration::from_millis(30));
                let now = self.desk.windows()?;
                let new: Vec<&WinInfo> = now.iter().filter(|w| !before.iter().any(|b| b.handle == w.handle)).collect();
                if !new.is_empty() {
                    let mut sess = self.sess.lock().unwrap();
                    sess.history.push(Step::Open { name: name.clone() });
                    sess.history_win = Some(new[0].exe.clone());
                    let lines: Vec<String> = new.iter().map(|w| format::win_line(w, &mut sess.ids)).collect();
                    return Ok(format!("opened\n{}", lines.join("\n")));
                }
            }
            return Ok("launched; no new window yet (call look in a moment)".into());
        }
        let id = args.win.ok_or_else(|| anyhow::anyhow!("{:?} needs win", args.op))?;
        let win = self.find_window(&id, &before)?;
        self.ctl.set_step(format!("{:?} {}", args.op, win.exe).to_lowercase());
        let r = self.desk.window_op(win.handle, args.op, args.rect);
        self.log.write("app", &format!("{:?}", args.op).to_lowercase(), &win.exe, if r.is_ok() { "ok" } else { "error" }, None);
        r?;
        let start = std::time::Instant::now();
        let mut now = self.desk.windows()?;
        // Closing takes a moment; everything else has happened by now.
        while args.op == AppOp::Close && start.elapsed().as_millis() < 300 && now.iter().any(|w| w.handle == win.handle) {
            std::thread::sleep(std::time::Duration::from_millis(15));
            now = self.desk.windows()?;
        }
        if args.op == AppOp::Focus {
            let open = self.desk.app_of(win.handle);
            let mut sess = self.sess.lock().unwrap();
            sess.history.push(Step::Use { win: win.exe.clone(), open });
            sess.history_win = Some(win.exe.clone());
        }
        let mut sess = self.sess.lock().unwrap();
        Ok(match now.iter().find(|w| w.handle == win.handle) {
            Some(w) => format!("ok\n{}", format::win_line(w, &mut sess.ids)),
            None => format!("ok; {id} is gone"),
        })
    }

    fn web_text(&self, args: WebArgs) -> anyhow::Result<String> {
        let max = args.max_chars.unwrap_or(web::DEFAULT_MAX_CHARS);
        match (args.win, args.url) {
            (Some(id), None) => {
                let wins = self.desk.windows()?;
                let win = self.find_window(&id, &wins)?;
                self.desk.page_text(win.handle, max)
            }
            (None, Some(url)) => {
                self.log.write("web", "fetch", &url, "", None);
                web::fetch(&url, max)
            }
            _ => anyhow::bail!("give either win or url"),
        }
    }

    fn shot_image(&self, mut args: ShotArgs) -> anyhow::Result<(Vec<u8>, String)> {
        if args.changed.unwrap_or(false) {
            let r = self.sess.lock().unwrap().changed.ok_or_else(|| anyhow::anyhow!("nothing changed on screen in the last act"))?;
            const PAD: i32 = 16;
            args.region = Some(Rect { x: r.x - PAD, y: r.y - PAD, w: r.w + 2 * PAD, h: r.h + 2 * PAD });
            args.win = None;
        }
        let screens = self.desk.screens()?;
        let wins = self.desk.windows()?;
        // Asked for nothing in particular: the window in front is enough.
        if args.win.is_none() && args.region.is_none() && args.screen.is_none() {
            if let Some(w) = wins.iter().find(|w| w.focused && self.policy.check(w).is_ok()) {
                args.win = Some(self.sess.lock().unwrap().ids.win_id(w.handle));
            }
        }
        let plan = {
            let sess = self.sess.lock().unwrap();
            crate::core::shot::plan(&args, &screens, &wins, &self.policy, &sess.ids).map_err(anyhow::Error::msg)?
        };
        let max_width = args.max_width.unwrap_or(960);
        let jpeg = self.desk.capture(plan.region, &plan.blackout, max_width, args.quality.unwrap_or(60))?;
        let r = plan.region;
        let (w, h) = crate::core::shot::scaled_size(r.w as u32, r.h as u32, max_width);
        self.log.write("shot", "shot", &format!("{},{} {}x{}", r.x, r.y, r.w, r.h), "ok", None);
        Ok((jpeg, format!("shot {w}x{h} of {}x{} @{},{}", r.w, r.h, r.x, r.y)))
    }

    /// Resolve `w3` to a live window the AI is allowed to read.
    fn find_window(&self, id: &str, wins: &[WinInfo]) -> anyhow::Result<WinInfo> {
        let handle = self
            .sess
            .lock()
            .unwrap()
            .ids
            .win_handle(id)
            .ok_or_else(|| anyhow::anyhow!("{id} is unknown; call look without win first"))?;
        let win = wins
            .iter()
            .find(|w| w.handle == handle)
            .cloned()
            .ok_or_else(|| anyhow::anyhow!("{id} is closed or hidden; call look again"))?;
        self.policy.check(&win).map_err(|e| anyhow::anyhow!("{id}: {e}"))?;
        Ok(win)
    }
}

impl Nuchdesk {
    pub fn client(&self) -> Arc<Mutex<String>> {
        self.client.clone()
    }

    /// Sent once when the AI connects: how to need few calls, and what is saved.
    fn instructions(&self) -> String {
        let mut out = String::from(HOW_TO);
        out.push_str(if self.cfg.pictures {
            "\nA picture comes with every look and act answer: never call shot."
        } else {
            "\nThe user keeps pictures off to save time: ask for one only when the text cannot tell whether it worked."
        });
        let all = Store::open().map(|s| s.list()).unwrap_or_default();
        if !all.is_empty() {
            const SHOWN: usize = 30;
            out.push_str(" Saved skills (skill op=run):\n");
            out.push_str(&all.iter().take(SHOWN).map(skill_line).collect::<Vec<_>>().join("\n"));
            if all.len() > SHOWN {
                out.push_str(&format!("\n… {} more (skill op=list)", all.len() - SHOWN));
            }
        }
        out
    }

    pub fn action_log(&self) -> Arc<ActionLog> {
        self.log.clone()
    }
}

#[tool_handler(router = self.tool_router)]
impl ServerHandler for Nuchdesk {
    async fn on_initialized(&self, context: rmcp::service::NotificationContext<rmcp::RoleServer>) {
        if let Some(info) = context.peer.peer_info() {
            *self.client.lock().unwrap() = info.client_info.name.clone();
        }
    }

    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_instructions(self.instructions())
            .with_server_info(Implementation::new("nuchdesk", env!("CARGO_PKG_VERSION")))
    }
}
