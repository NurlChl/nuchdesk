//! What worked, per app: the steps, how often, and what appeared on screen when
//! they did. A task done twice becomes a skill by itself. Typed text is never
//! stored: it becomes a blank the next run fills in.

use super::skills::{Skill, Store};
use super::steps::{Step, Target, describe};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

const FILE: &str = "memory.dat";
const KEEP: usize = 200;
const AUTO_SKILLS: usize = 30;
/// Fewer steps than this are not worth a skill.
const MIN_STEPS: usize = 2;
const PROOF: usize = 3;
const PROOF_LEN: usize = 60;
const TOLD: usize = 5;

#[derive(Serialize, Deserialize, Clone, Default)]
struct Task {
    app: String,
    steps: Vec<Step>,
    /// Names that appeared when it worked.
    proof: Vec<String>,
    times: u32,
    last: u64,
    #[serde(default)]
    skill: Option<String>,
}

/// What `note` found out about the run just done.
#[derive(Debug, Default, PartialEq)]
pub struct Noted {
    pub times: u32,
    /// The sign of success seen before, and seen again.
    pub seen: Option<String>,
    /// The sign seen before that is not there now.
    pub missing: Option<String>,
    pub new_skill: Option<String>,
}

pub struct Recall {
    dir: PathBuf,
}

/// The same task whatever was typed: waits and switching apps are left out,
/// and every text becomes a blank.
fn shape(steps: &[Step]) -> Vec<Step> {
    let mut n = 0;
    let mut blank = move || {
        n += 1;
        if n == 1 { "{{text}}".to_string() } else { format!("{{{{text{n}}}}}") }
    };
    steps
        .iter()
        .filter(|s| !matches!(s, Step::Wait { .. } | Step::Waitfor { .. }))
        .map(|s| match s {
            Step::Type { into, clear, enter, .. } => Step::Type { text: blank(), into: into.clone(), clear: *clear, enter: *enter },
            Step::Set { values } => Step::Set { values: values.keys().map(|k| (k.clone(), blank())).collect() },
            other => other.clone(),
        })
        .collect()
}

fn signature(app: &str, shape: &[Step]) -> String {
    let body: Vec<&Step> = shape.iter().filter(|s| !matches!(s, Step::Use { .. })).collect();
    let text = format!("{app}{}", serde_json::to_string(&body).unwrap_or_default());
    let h = text.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ b as u64).wrapping_mul(0x0000_0100_0000_01b3));
    format!("{h:016x}")
}

fn typed(steps: &[Step]) -> Vec<String> {
    steps
        .iter()
        .flat_map(|s| match s {
            Step::Type { text, .. } => vec![text.to_lowercase()],
            Step::Set { values } => values.values().map(|v| v.to_lowercase()).collect(),
            _ => vec![],
        })
        .filter(|t| t.chars().count() >= 2)
        .collect()
}

/// A skill must not depend on where something happens to be.
fn replayable(steps: &[Step]) -> bool {
    let fixed = |t: &Target| matches!(t, Target::Id(id) if !super::find::is_elem_id(id));
    steps.iter().all(|s| match s {
        Step::Click { target, .. } | Step::Move { target } => fixed(target),
        Step::Drag { from, to } => fixed(from) && fixed(to),
        Step::Scroll { target, .. } => target.as_ref().is_none_or(fixed),
        Step::Select { .. } => false,
        _ => true,
    })
}

fn skill_name(app: &str, steps: &[Step]) -> String {
    let what = steps
        .iter()
        .find_map(|s| match s {
            Step::Click { target: Target::Id(t), .. } => Some(t.clone()),
            Step::Type { into: Some(t), .. } => Some(t.clone()),
            Step::Open { name } => Some(name.clone()),
            Step::Key { keys, .. } => Some(keys.replace('+', " ")),
            _ => None,
        })
        .unwrap_or_default();
    let clean = |s: &str, n: usize| -> String {
        s.chars().filter(|c| c.is_alphanumeric() || " -_".contains(*c)).take(n).collect::<String>().trim().to_string()
    };
    format!("auto {} {}", clean(app.trim_end_matches(".exe"), 20), clean(&what, 30)).trim().to_lowercase()
}

impl Recall {
    pub fn at(dir: PathBuf) -> Recall {
        Recall { dir }
    }

    /// Next to the skills.
    pub fn open() -> Option<Recall> {
        Store::open().map(|s| Recall::at(s.dir().to_path_buf()))
    }

    fn load(&self) -> BTreeMap<String, Task> {
        std::fs::read_to_string(self.dir.join(FILE)).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
    }

    fn store(&self, all: &BTreeMap<String, Task>) {
        let _ = std::fs::create_dir_all(&self.dir);
        let tmp = self.dir.join("memory.tmp");
        if std::fs::write(&tmp, serde_json::to_string(all).unwrap_or_default()).is_ok() {
            let _ = std::fs::rename(&tmp, self.dir.join(FILE));
        }
    }

    /// `appeared`: names new on screen after these steps worked; `visible`: all
    /// names there now.
    pub fn note(&self, app: &str, steps: &[Step], appeared: &[String], visible: &[String]) -> Option<Noted> {
        let shape = shape(steps);
        let real = shape.iter().filter(|s| !matches!(s, Step::Use { .. })).count();
        if app.is_empty() || real == 0 {
            return None;
        }
        let secrets = typed(steps);
        let proof: Vec<String> = appeared
            .iter()
            .filter(|p| {
                let low = p.to_lowercase();
                !low.trim().is_empty() && p.chars().count() <= PROOF_LEN && !secrets.iter().any(|t| low.contains(t))
            })
            .take(PROOF)
            .cloned()
            .collect();
        let mut all = self.load();
        let sig = signature(app, &shape);
        if all.len() >= KEEP && !all.contains_key(&sig) {
            if let Some(oldest) = all.iter().min_by_key(|(_, t)| (t.times, t.last)).map(|(k, _)| k.clone()) {
                all.remove(&oldest);
            }
        }
        let task = all.entry(sig).or_default();
        let mut noted = Noted::default();
        if !task.proof.is_empty() && !(visible.is_empty() && appeared.is_empty()) {
            let there = |p: &&String| visible.contains(p) || appeared.contains(p);
            noted.seen = task.proof.iter().find(there).cloned();
            if noted.seen.is_none() {
                noted.missing = task.proof.first().cloned();
            }
        }
        if task.proof.is_empty() {
            task.proof = proof;
        }
        task.app = app.to_string();
        task.steps = shape.clone();
        task.times = task.times.saturating_add(1);
        task.last = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        noted.times = task.times;
        if task.times >= 2 && task.skill.is_none() && noted.missing.is_none() && real >= MIN_STEPS && replayable(&shape) {
            noted.new_skill = self.keep(app, &shape, &task.proof);
            task.skill = noted.new_skill.clone();
        }
        self.store(&all);
        Some(noted)
    }

    /// Save these steps as a skill of Nuchdesk's own.
    fn keep(&self, app: &str, steps: &[Step], proof: &[String]) -> Option<String> {
        let store = Store::at(self.dir.clone());
        let have = store.list();
        if have.iter().filter(|(_, s)| s.auto).count() >= AUTO_SKILLS || have.iter().any(|(_, s)| shape(&s.steps) == steps) {
            return None;
        }
        let base = skill_name(app, steps);
        let name = (1..20)
            .map(|n| if n == 1 { base.clone() } else { format!("{base} {n}") })
            .find(|n| !have.iter().any(|(h, _)| h == n))?;
        let done = steps.iter().filter(|s| !matches!(s, Step::Use { .. })).map(describe_blank).collect::<Vec<_>>().join(", ");
        let sign = proof.first().map(|p| format!("; then shows \"{p}\"")).unwrap_or_default();
        let skill = Skill { note: format!("{done}{sign}"), daily: None, auto: true, steps: steps.to_vec() };
        store.save(&name, &skill).ok().map(|()| name)
    }

    /// What has worked in this app, most used first, one line each.
    pub fn known(&self, app: &str) -> Vec<String> {
        let mut mine: Vec<Task> = self.load().into_values().filter(|t| t.app == app && t.times >= 2).collect();
        mine.sort_by_key(|t| std::cmp::Reverse((t.times, t.last)));
        mine.iter()
            .take(TOLD)
            .map(|t| {
                let how = match &t.skill {
                    Some(s) => format!("skill \"{s}\""),
                    None => t.steps.iter().filter(|s| !matches!(s, Step::Use { .. })).map(describe_blank).collect::<Vec<_>>().join(", "),
                };
                match t.proof.first() {
                    Some(p) => format!("{how} -> \"{p}\""),
                    None => how,
                }
            })
            .collect()
    }

    /// Tasks remembered, and how many of them came back.
    pub fn counts(&self) -> (usize, usize) {
        let all = self.load();
        (all.len(), all.values().filter(|t| t.times > 1).count())
    }
}

fn describe_blank(s: &Step) -> String {
    match s {
        Step::Type { into, enter, .. } => {
            let into = into.as_ref().map(|i| format!(" into {i}")).unwrap_or_default();
            format!("type{into}{}", if *enter == Some(true) { " + enter" } else { "" })
        }
        other => describe(other),
    }
}
