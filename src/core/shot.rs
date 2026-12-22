//! Deciding what a screenshot covers and what must be hidden in it.

use super::ids::IdMap;
use super::model::{Rect, ScreenInfo, WinInfo};
use super::policy::Policy;
use rmcp::schemars::{self, JsonSchema};
use serde::Deserialize;

#[derive(Deserialize, JsonSchema, Default, Clone, Debug)]
pub struct ShotArgs {
    /// Screen number from look (default: the primary screen).
    pub screen: Option<usize>,
    /// Window id (w1): capture just that window.
    pub win: Option<String>,
    /// Any area in screen pixels.
    pub region: Option<Rect>,
    /// Only the area the last act changed (cheapest).
    pub changed: Option<bool>,
    /// Max image width in pixels (default 1280).
    pub max_width: Option<u32>,
    /// JPEG quality 1-100 (default 60).
    pub quality: Option<u8>,
}

#[derive(Debug, PartialEq)]
pub struct ShotPlan {
    pub region: Rect,
    /// Areas painted black: windows the config says Nuchdesk must not see.
    pub blackout: Vec<Rect>,
}

/// New size that fits `max_width`, keeping the ratio. Never enlarges.
pub fn scaled_size(w: u32, h: u32, max_width: u32) -> (u32, u32) {
    if w <= max_width || w == 0 {
        return (w, h);
    }
    (max_width, (h as u64 * max_width as u64 / w as u64) as u32)
}

fn union(screens: &[ScreenInfo]) -> Rect {
    let x1 = screens.iter().map(|s| s.rect.x).min().unwrap_or(0);
    let y1 = screens.iter().map(|s| s.rect.y).min().unwrap_or(0);
    let x2 = screens.iter().map(|s| s.rect.x + s.rect.w).max().unwrap_or(0);
    let y2 = screens.iter().map(|s| s.rect.y + s.rect.h).max().unwrap_or(0);
    Rect { x: x1, y: y1, w: x2 - x1, h: y2 - y1 }
}

pub fn plan(args: &ShotArgs, screens: &[ScreenInfo], wins: &[WinInfo], policy: &Policy, ids: &IdMap) -> Result<ShotPlan, String> {
    let desktop = union(screens);
    let region = if let Some(id) = &args.win {
        let handle = ids.win_handle(id).ok_or_else(|| format!("{id} is unknown; call look first"))?;
        let w = wins.iter().find(|w| w.handle == handle).ok_or_else(|| format!("{id} is closed or hidden; call look again"))?;
        policy.check(w).map_err(|e| format!("{id}: {e}"))?;
        if w.minimized {
            return Err(format!("{id} is minimized; restore it with app first"));
        }
        w.rect
    } else if let Some(r) = args.region {
        r
    } else {
        let n = args.screen.unwrap_or(1);
        screens.iter().find(|s| s.index == n).map(|s| s.rect).ok_or_else(|| format!("there is no screen {n}"))?
    };
    let region = region.intersect(&desktop).ok_or("that area is outside every screen")?;
    let blackout = wins
        .iter()
        .filter(|w| !w.minimized && policy.hidden(w))
        .filter_map(|w| w.rect.intersect(&region))
        .collect();
    Ok(ShotPlan { region, blackout })
}
