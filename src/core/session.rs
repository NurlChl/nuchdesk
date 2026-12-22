use super::format::Line;
use super::ids::IdMap;
use super::steps::Step;
use std::collections::HashMap;

/// State kept between tool calls for one connected AI.
#[derive(Default)]
pub struct Session {
    pub ids: IdMap,
    /// The lines last shown for each window, for `since` diffs.
    pub last: HashMap<u64, Vec<Line>>,
    /// Text drawn as pixels, as last shown for each window.
    pub pixels: HashMap<u64, Vec<super::pixels::Line>>,
    /// Steps that worked, addressed by name, for `skill save`.
    pub history: Vec<Step>,
    /// Values of the last skill run, so saving it again keeps its blanks.
    pub skill_args: std::collections::BTreeMap<String, String>,
    /// The app the last of those steps was for.
    pub history_win: Option<String>,
    pub ocr: super::pixels::Cache,
    /// How quickly each app reacts.
    pub pace: super::pace::Pace,
    /// The screen area the last `act` changed, for `shot changed=true`.
    pub changed: Option<super::model::Rect>,
    /// The window the last `act` reported on, and its app.
    pub reported: Option<(u64, String)>,
    /// Apps whose remembered tasks the AI has been told.
    pub told: std::collections::HashSet<String>,
}
