//! Turning what the user does by hand into the steps of a skill.

use super::format::{INTERACTIVE_ROLES, Line};
use super::find::name_of;
use super::model::Point;
use super::steps::{Button, Step, Target};

/// The app an event went to.
#[derive(Clone, Debug, PartialEq)]
pub struct App {
    pub exe: String,
    /// What opens it again.
    pub open: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    Click { target: Target, button: Button, at_ms: u64 },
    Drag { from: Target, to: Target },
    /// Wheel notches; negative is down.
    Scroll(i32),
    /// A typed character; `secret` in a password field.
    Char { c: char, secret: bool },
    /// Any other key, as `act` writes it: "ctrl+s", "tab".
    Key(String),
}

const DOUBLE_CLICK_MS: u64 = 500;
const PASSWORD: &str = "{{password}}";

#[derive(Default)]
pub struct Recorder {
    steps: Vec<Step>,
    app: Option<String>,
    /// Whether the last step is text still being typed.
    typing: bool,
    last_click: Option<u64>,
}

impl Recorder {
    pub fn len(&self) -> usize {
        self.steps.len()
    }

    pub fn is_empty(&self) -> bool {
        self.steps.is_empty()
    }

    pub fn push(&mut self, app: &App, e: Event) {
        if self.app.as_ref() != Some(&app.exe) {
            self.app = Some(app.exe.clone());
            self.typing = false;
            self.last_click = None;
            self.steps.push(Step::Use { win: app.exe.clone(), open: app.open.clone() });
        }
        let typing = std::mem::take(&mut self.typing);
        let last_click = self.last_click.take();
        match e {
            Event::Click { target, button, at_ms } => {
                self.last_click = Some(at_ms);
                if let (Some(t), Some(Step::Click { target: last, button: b, count })) = (last_click, self.steps.last_mut()) {
                    if at_ms.saturating_sub(t) <= DOUBLE_CLICK_MS && *last == target && b.unwrap_or(Button::Left) == button {
                        *count = Some(count.unwrap_or(1) + 1);
                        return;
                    }
                }
                let button = (button != Button::Left).then_some(button);
                self.steps.push(Step::Click { target, button, count: None });
            }
            Event::Drag { from, to } => self.steps.push(Step::Drag { from, to }),
            Event::Scroll(n) => match self.steps.last_mut() {
                Some(Step::Scroll { target: None, dy, .. }) if dy.signum() == n.signum() => *dy += n,
                _ => self.steps.push(Step::Scroll { target: None, dx: None, dy: n }),
            },
            Event::Char { c, secret } => {
                self.typing = true;
                match self.steps.last_mut() {
                    // The password itself is never kept, not even in memory.
                    Some(Step::Type { text, .. }) if typing && secret && text == PASSWORD => {}
                    Some(Step::Type { text, .. }) if typing && !secret => text.push(c),
                    _ => {
                        let text = if secret { PASSWORD.to_string() } else { c.to_string() };
                        self.steps.push(Step::Type { text, into: None, clear: None, enter: None });
                    }
                }
            }
            Event::Key(keys) => {
                if let (true, Some(Step::Type { text, enter, .. })) = (typing, self.steps.last_mut()) {
                    match keys.as_str() {
                        "enter" => {
                            *enter = Some(true);
                            return;
                        }
                        // Correcting a password leaves the blank as it is.
                        "backspace" if text == PASSWORD => {
                            self.typing = true;
                            return;
                        }
                        "backspace" => {
                            text.pop();
                            if text.is_empty() {
                                self.steps.pop();
                            } else {
                                self.typing = true;
                            }
                            return;
                        }
                        _ => {}
                    }
                }
                match self.steps.last_mut() {
                    Some(Step::Key { keys: last, repeat }) if *last == keys && repeat.unwrap_or(1) < 200 => *repeat = Some(repeat.unwrap_or(1) + 1),
                    _ => self.steps.push(Step::Key { keys, repeat: None }),
                }
            }
        }
    }

    pub fn finish(self) -> Vec<Step> {
        self.steps
    }
}

/// What to call the thing under `p`: the smallest clickable element there, by
/// name, else the place in the window.
pub fn target_at(lines: &[Line], p: Point, window: super::model::Rect) -> Target {
    let mut under: Vec<&Line> = lines.iter().filter(|l| l.rect.contains(p) && !l.name.trim().is_empty()).collect();
    under.sort_by_key(|l| (!INTERACTIVE_ROLES.contains(&l.role.as_str()), l.rect.w as i64 * l.rect.h as i64));
    under
        .iter()
        // A whole page or window is no target; a text box is.
        .filter(|l| !["window", "pane", "group"].contains(&l.role.as_str()))
        .filter(|l| l.role != "doc" || l.rect.w as i64 * l.rect.h as i64 * 2 < window.w as i64 * window.h as i64)
        .find_map(|l| name_of(lines, &l.key, false))
        .map_or(Target::InWindow { wx: p.x - window.x, wy: p.y - window.y }, Target::Id)
}
