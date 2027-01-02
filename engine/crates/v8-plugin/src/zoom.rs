//! Window sizes. The interface is always laid out `DESIGN_W` points wide, and the window layer scales it to the
//! window (`DesignWidth`), so a size is just a width. ui.json keeps the last choice next to audio.json, for the
//! standalone and for new plugin instances; a project keeps its own.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub const DESIGN_W: f32 = 1400.0;
/// percent
pub const STEPS: [u32; 6] = [60, 75, 100, 125, 150, 200];
/// room for the title bar of our window or the host's
const TITLE_BARS: f32 = 60.0;

/// Design height with and without the on-screen keyboard. Windows saved with the earlier, drawn panel are 715 or 480
/// high; `keys_shown` still tells them apart.
pub fn design_height(keys: bool) -> f32 { if keys { 699.0 } else { 464.0 } }

pub fn step_width(percent: u32) -> f32 { DESIGN_W * percent as f32 / 100.0 }

fn limits() -> (f32, f32) { (step_width(STEPS[0]), step_width(STEPS[STEPS.len() - 1])) }

/// The window for a width, in points.
pub fn size(width: f32, keys: bool) -> (u32, u32) {
    (width.round() as u32, (width * design_height(keys) / DESIGN_W).round() as u32)
}

/// Whether a window of this size has the on-screen keyboard. The shape is the only record of it, so the two cannot
/// disagree, whatever a host allows or a project contains.
pub fn keys_shown((w, h): (u32, u32)) -> bool {
    h as f32 * DESIGN_W > w as f32 * (design_height(true) + design_height(false)) / 2.0
}

pub fn percent(width: f32) -> u32 { (width / DESIGN_W * 100.0).round() as u32 }

/// The widest window that fits on a screen with this usable size in points (`None`: unknown), at least the smallest
/// size.
pub fn max_width(keys: bool, screen: Option<(f32, f32)>) -> f32 {
    let (min, max) = limits();
    let Some((w, h)) = screen else { return max };
    w.min((h - TITLE_BARS) * DESIGN_W / design_height(keys)).clamp(min, max)
}

pub fn clamp(width: f32, keys: bool, screen: Option<(f32, f32)>) -> f32 {
    if width.is_nan() { return clamp(DESIGN_W, keys, screen); }
    width.clamp(limits().0, max_width(keys, screen))
}

/// The next larger or smaller step that fits, or the same width if there is none.
pub fn next_step(width: f32, up: bool, keys: bool, screen: Option<(f32, f32)>) -> f32 {
    let max = max_width(keys, screen);
    let mut fitting = STEPS.iter().map(|&p| step_width(p)).filter(|&w| w <= max);
    // a point of tolerance: window sizes are whole points
    if up { fitting.find(|&w| w > width + 1.0) } else { fitting.rfind(|&w| w < width - 1.0) }.unwrap_or(width)
}

/// ui.json
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Saved {
    /// points
    pub width: f32,
    /// on-screen keyboard shown
    pub keys: bool,
}

impl Default for Saved {
    fn default() -> Self { Self { width: DESIGN_W, keys: true } }
}

impl Saved {
    /// An unreadable file counts as empty, and a width out of range as the nearest limit.
    pub fn load(path: &Path) -> Self {
        let s: Self = std::fs::read(path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        Self { width: clamp(s.width, s.keys, None), ..s }
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(d) = path.parent() { std::fs::create_dir_all(d)?; }
        std::fs::write(path, serde_json::to_string_pretty(self)? + "\n")
    }
}

pub fn file() -> Option<PathBuf> { Some(crate::data_dir()?.join("ui.json")) }

#[cfg(test)]
mod tests {
    use super::*;

    // usable points, without menu bar and Dock
    const LAPTOP: Option<(f32, f32)> = Some((1512.0, 944.0));
    const DESK: Option<(f32, f32)> = Some((3008.0, 1667.0));

    #[test]
    fn sizes() {
        assert_eq!(size(1400.0, true), (1400, 699));
        assert_eq!(size(2800.0, true), (2800, 1398));
        assert_eq!(size(1400.0, false), (1400, 464));
        assert_eq!(percent(1050.0), 75);
    }

    #[test]
    fn the_shape_tells_whether_the_keyboard_is_shown() {
        for p in STEPS {
            for keys in [true, false] {
                assert_eq!(keys_shown(size(step_width(p), keys)), keys, "{p} %");
            }
        }
    }

    #[test]
    fn windows_from_before_keep_their_keyboard() {
        for p in STEPS {
            let w = step_width(p);
            let old = |h: f32| (w as u32, (w * h / DESIGN_W).round() as u32);
            assert!(keys_shown(old(715.0)) && !keys_shown(old(480.0)), "{p} %");
        }
    }

    #[test]
    fn limits() {
        assert_eq!(clamp(100.0, true, None), 840.0);
        assert_eq!(clamp(9999.0, true, None), 2800.0);
        assert_eq!(clamp(f32::NAN, true, None), 1400.0);
        assert_eq!(clamp(2800.0, true, LAPTOP), 1512.0);
        assert_eq!(clamp(2800.0, true, DESK), 2800.0);
        // a low, wide screen: the height decides
        assert_eq!(clamp(2800.0, true, Some((3000.0, 759.0))), 1400.0);
        // a screen smaller than the smallest size: the minimum wins
        assert_eq!(clamp(1400.0, true, Some((640.0, 480.0))), 840.0);
    }

    #[test]
    fn steps() {
        assert_eq!(next_step(1400.0, true, true, DESK), 1750.0);
        assert_eq!(next_step(1500.0, false, true, DESK), 1400.0);
        // 125 % does not fit
        assert_eq!(next_step(1400.0, true, true, LAPTOP), 1400.0);
        assert_eq!(next_step(840.0, false, true, None), 840.0);
        // a width off by rounding still counts as that step
        assert_eq!(next_step(1400.4, false, true, None), 1050.0);
        // larger than this screen: down goes to a step that fits
        assert_eq!(next_step(2800.0, false, true, LAPTOP), 1400.0);
    }

    #[test]
    fn saved_choice() {
        let p = std::env::temp_dir().join(format!("neov8-ui-{}", std::process::id())).join("ui.json");
        assert_eq!(Saved::load(&p), Saved { width: 1400.0, keys: true });
        let s = Saved { width: 1750.0, keys: false };
        s.save(&p).unwrap();
        assert_eq!(Saved::load(&p), s);
        for (text, width) in [("{broken", 1400.0), (r#"{"width": 1e9}"#, 2800.0), (r#"{"width": -5}"#, 840.0)] {
            std::fs::write(&p, text).unwrap();
            assert_eq!(Saved::load(&p), Saved { width, keys: true }, "{text}");
        }
        std::fs::remove_dir_all(p.parent().unwrap()).unwrap();
    }
}
