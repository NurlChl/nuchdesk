//! Skills: steps that worked once, kept as a small file and replayed in one
//! call (or by the app, with no AI at all).

use super::find::is_elem_id;
use super::steps::{Step, Target};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Skill {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub note: String,
    /// "HH:MM": the app runs it every day. Only the user sets this, in the app.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub daily: Option<String>,
    /// Made by Nuchdesk from repeated use, not saved by anyone.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub auto: bool,
    pub steps: Vec<Step>,
}

/// Calls `f` for every `{{name}}` in `s` and puts its answer in place.
fn replace(s: &str, f: &mut impl FnMut(&str) -> Option<String>) -> String {
    let (mut out, mut rest) = (String::new(), s);
    while let Some(i) = rest.find("{{") {
        let Some(len) = rest[i + 2..].find("}}") else { break };
        let name = &rest[i + 2..i + 2 + len];
        let whole = &rest[i..i + 4 + len];
        let ok = !name.is_empty() && name.chars().all(|c| c.is_alphanumeric() || c == '_' || c == '-');
        out.push_str(&rest[..i]);
        out.push_str(&if ok { f(name) } else { None }.unwrap_or_else(|| whole.to_string()));
        rest = &rest[i + 4 + len..];
    }
    out + rest
}

fn each_text(v: &mut serde_json::Value, f: &mut impl FnMut(&str) -> Option<String>) {
    match v {
        serde_json::Value::String(s) => *s = replace(s, f),
        serde_json::Value::Array(a) => a.iter_mut().for_each(|x| each_text(x, f)),
        serde_json::Value::Object(o) => o.values_mut().for_each(|x| each_text(x, f)),
        _ => {}
    }
}

/// Names of the values a skill asks for, in order of use.
pub fn params(steps: &[Step]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut v = serde_json::to_value(steps).unwrap_or_default();
    each_text(&mut v, &mut |n| {
        if !out.iter().any(|o| o == n) {
            out.push(n.to_string());
        }
        None
    });
    out
}

/// The steps with every `{{name}}` replaced from `args`.
pub fn fill(steps: &[Step], args: &BTreeMap<String, String>) -> Result<Vec<Step>, String> {
    let missing: Vec<String> = params(steps).into_iter().filter(|p| !args.contains_key(p)).collect();
    if !missing.is_empty() {
        return Err(format!("this skill needs args: {}", missing.join(", ")));
    }
    let mut v = serde_json::to_value(steps).map_err(|e| e.to_string())?;
    each_text(&mut v, &mut |n| args.get(n).cloned());
    serde_json::from_value(v).map_err(|e| e.to_string())
}

/// Turn each value of `args` found in the steps back into its `{{name}}`.
pub fn blank(steps: &[Step], args: &BTreeMap<String, String>) -> Vec<Step> {
    // Longest first, so "Budi Santoso" is not cut up by "Budi".
    let mut pairs: Vec<_> = args.iter().filter(|(_, v)| !v.is_empty()).collect();
    pairs.sort_by_key(|(_, v)| std::cmp::Reverse(v.len()));
    fn walk(v: &mut serde_json::Value, pairs: &[(&String, &String)]) {
        match v {
            serde_json::Value::String(s) => {
                // Marks first, names after, so a name never matches a later value.
                for (i, (_, value)) in pairs.iter().enumerate() {
                    *s = s.replace(value.as_str(), &format!("\u{0}{i}\u{0}"));
                }
                for (i, (name, _)) in pairs.iter().enumerate() {
                    *s = s.replace(&format!("\u{0}{i}\u{0}"), &format!("{{{{{name}}}}}"));
                }
            }
            serde_json::Value::Array(a) => a.iter_mut().for_each(|x| walk(x, pairs)),
            serde_json::Value::Object(o) => o.values_mut().for_each(|x| walk(x, pairs)),
            _ => {}
        }
    }
    let mut v = serde_json::to_value(steps).unwrap_or_default();
    walk(&mut v, &pairs);
    serde_json::from_value(v).unwrap_or_else(|_| steps.to_vec())
}

/// The last `n` steps of a session, starting with the app they were done in.
/// `app`: the exe in use now, for when `open` started it.
pub fn recent(history: &[Step], n: usize, app: Option<&str>) -> Vec<Step> {
    let (before, last) = history.split_at(history.len().saturating_sub(n));
    let mut out = last.to_vec();
    if matches!(out.first(), Some(Step::Use { .. } | Step::Open { .. }) | None) {
        return out;
    }
    let switch = before.iter().rev().find(|s| matches!(s, Step::Use { .. } | Step::Open { .. }));
    match (switch, app) {
        (Some(Step::Open { name }), Some(app)) => out.insert(0, Step::Use { win: app.into(), open: Some(name.clone()) }),
        (Some(s), _) => out.insert(0, s.clone()),
        (None, _) => {}
    }
    out
}

/// Drop what a replay does not need: pauses before a target that is waited for
/// anyway, and switching to the window already in use.
pub fn tidy(steps: Vec<Step>) -> Vec<Step> {
    let waits_itself = |s: &Step| match s {
        Step::Click { target: Target::Id(t), .. } | Step::Move { target: Target::Id(t) } => !is_elem_id(t),
        Step::Type { into: Some(t), .. } => !is_elem_id(t),
        Step::Set { .. } | Step::Open { .. } | Step::Use { .. } | Step::Waitfor { .. } => true,
        _ => false,
    };
    let mut out: Vec<Step> = Vec::new();
    for s in steps {
        if waits_itself(&s) {
            while matches!(out.last(), Some(Step::Wait { ms }) if *ms <= 3000) {
                out.pop();
            }
        }
        if matches!(s, Step::Use { .. }) && out.last() == Some(&s) {
            continue;
        }
        out.push(s);
    }
    out
}

/// Steps as short JSON, without empty fields.
pub fn compact(steps: &[Step]) -> serde_json::Value {
    fn walk(v: &mut serde_json::Value) {
        match v {
            serde_json::Value::Array(a) => a.iter_mut().for_each(walk),
            serde_json::Value::Object(o) => {
                o.retain(|_, x| !x.is_null());
                o.values_mut().for_each(walk);
            }
            _ => {}
        }
    }
    let mut v = serde_json::to_value(steps).unwrap_or_default();
    walk(&mut v);
    v
}

/// The folder of skill files.
pub struct Store {
    dir: PathBuf,
}

/// Device names Windows will not take as file names.
const RESERVED: &[&str] = &["con", "prn", "aux", "nul"];

fn clean(name: &str) -> anyhow::Result<String> {
    let n = name.trim().to_lowercase();
    let ok = !n.is_empty()
        && n.chars().count() <= 60
        && n.chars().all(|c| c.is_alphanumeric() || " -_".contains(c))
        && !RESERVED.contains(&n.as_str())
        && !(n.len() == 4 && (n.starts_with("com") || n.starts_with("lpt")));
    anyhow::ensure!(ok, "'{name}' cannot be a skill name; use letters, digits, spaces, - and _");
    Ok(n)
}

impl Store {
    /// The folder in NUCHDESK_SKILLS, else `skills` next to the program, else
    /// (where that cannot be written) `%APPDATA%\Nuchdesk\skills`. Next to the
    /// program comes first because AI apps from the Store give the programs
    /// they start a private copy of %APPDATA%, which the Nuchdesk app never sees.
    pub fn open() -> Option<Store> {
        let beside = || {
            let dir = std::env::current_exe().ok()?.with_file_name("skills");
            (dir.is_dir() || std::fs::create_dir(&dir).is_ok()).then_some(dir)
        };
        let dir = std::env::var_os("NUCHDESK_SKILLS")
            .map(PathBuf::from)
            .or_else(beside)
            .or_else(|| Some(crate::config::default_path()?.with_file_name("skills")))?;
        Some(Store { dir })
    }

    pub fn dir(&self) -> &std::path::Path {
        &self.dir
    }

    pub fn at(dir: PathBuf) -> Store {
        Store { dir }
    }

    fn path(&self, name: &str) -> anyhow::Result<PathBuf> {
        Ok(self.dir.join(format!("{}.json", clean(name)?)))
    }

    /// Where the screen recording of a skill is kept: a picture before each
    /// step (01.jpg...) and one of how it ended (end.jpg).
    pub fn frames_dir(&self, name: &str) -> anyhow::Result<PathBuf> {
        Ok(self.dir.join(format!("{}.frames", clean(name)?)))
    }

    /// Replace the recording; step 0 is the end.
    pub fn save_frames(&self, name: &str, frames: &[(usize, Vec<u8>)]) -> anyhow::Result<()> {
        let dir = self.frames_dir(name)?;
        let _ = std::fs::remove_dir_all(&dir);
        if frames.is_empty() {
            return Ok(());
        }
        std::fs::create_dir_all(&dir)?;
        for (step, jpeg) in frames {
            let file = if *step == 0 { "end.jpg".to_string() } else { format!("{step:02}.jpg") };
            std::fs::write(dir.join(file), jpeg)?;
        }
        Ok(())
    }

    pub fn frame_count(&self, name: &str) -> usize {
        self.frames_dir(name).ok().and_then(|d| std::fs::read_dir(d).ok()).map_or(0, |d| d.count())
    }

    /// The picture before step `n` (or the nearest earlier one); None: the end.
    pub fn frame(&self, name: &str, step: Option<usize>) -> Option<Vec<u8>> {
        let dir = self.frames_dir(name).ok()?;
        match step {
            None => std::fs::read(dir.join("end.jpg")).ok(),
            Some(n) => (1..=n).rev().find_map(|i| std::fs::read(dir.join(format!("{i:02}.jpg"))).ok()),
        }
    }

    /// Every readable skill, by name.
    pub fn list(&self) -> Vec<(String, Skill)> {
        let Ok(files) = std::fs::read_dir(&self.dir) else { return vec![] };
        let mut out: Vec<(String, Skill)> = files
            .flatten()
            .filter(|f| f.path().extension().is_some_and(|e| e == "json"))
            .filter_map(|f| f.path().file_stem()?.to_str().map(str::to_string))
            .filter_map(|n| Some((n.clone(), self.load(&n).ok()?)))
            .collect();
        out.sort_by(|a, b| a.0.cmp(&b.0));
        out
    }

    pub fn load(&self, name: &str) -> anyhow::Result<Skill> {
        let text = std::fs::read_to_string(self.path(name)?).map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => anyhow::anyhow!("there is no skill '{name}'"),
            _ => anyhow::anyhow!("skill '{name}': {e}"),
        })?;
        serde_json::from_str(&text).map_err(|e| anyhow::anyhow!("skill '{name}' is damaged: {e}"))
    }

    pub fn save(&self, name: &str, s: &Skill) -> anyhow::Result<()> {
        let path = self.path(name)?;
        std::fs::create_dir_all(&self.dir)?;
        let tmp = path.with_extension("tmp");
        let mut v = serde_json::to_value(s)?;
        v["steps"] = compact(&s.steps);
        std::fs::write(&tmp, serde_json::to_string_pretty(&v)?)?;
        std::fs::rename(&tmp, &path)?;
        Ok(())
    }

    /// Save on the AI's behalf: the daily run is the user's to allow, so new
    /// steps switch it off. Returns whether it was on.
    pub fn replace(&self, name: &str, mut s: Skill) -> anyhow::Result<bool> {
        let old = self.load(name).ok();
        let was = old.as_ref().is_some_and(|o| o.daily.is_some());
        s.daily = None;
        // Pictures of other steps would mislead.
        if old.is_some_and(|o| o.steps != s.steps) {
            self.save_frames(name, &[])?;
        }
        self.save(name, &s)?;
        Ok(was)
    }

    pub fn delete(&self, name: &str) -> anyhow::Result<()> {
        std::fs::remove_file(self.path(name)?).map_err(|e| anyhow::anyhow!("skill '{name}': {e}"))?;
        self.save_frames(name, &[])
    }
}

/// "8:05" or "08.05" → "08:05".
pub fn parse_time(s: &str) -> Option<String> {
    let (h, m) = s.trim().split_once([':', '.'])?;
    let (h, m): (u8, u8) = (h.parse().ok()?, m.parse().ok()?);
    (h < 24 && m < 60).then(|| format!("{h:02}:{m:02}"))
}

/// Whether a daily skill should run now: at or after its time, once per date.
pub fn due(daily: &str, last_run: Option<&str>, today: &str, now: &str) -> bool {
    parse_time(daily).is_some_and(|t| now >= t.as_str()) && last_run != Some(today)
}
