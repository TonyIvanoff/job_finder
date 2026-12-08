//! Saved window position and size in our own `window.json` (D13). Logical
//! pixels; restored only if the window would be visible on a monitor.

use jf_platform::reset::WINDOW_FILE;
use serde::{Deserialize, Serialize};
use std::path::Path;

/// Smallest size restored (the window's own minimum, `tauri.conf.json`).
pub const MIN_SIZE: (f64, f64) = (820.0, 560.0);
/// How much of the window's title area must be on a monitor.
const VISIBLE_MARGIN: f64 = 80.0;

/// Window geometry.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Geometry {
    /// Left, logical px.
    pub x: f64,
    /// Top, logical px.
    pub y: f64,
    /// Width.
    pub width: f64,
    /// Height.
    pub height: f64,
    /// Maximised.
    #[serde(default)]
    pub maximized: bool,
}

/// A monitor's work area, logical px: x, y, width, height.
pub type Area = (f64, f64, f64, f64);

/// Whether the window's top strip lies on one of `monitors` (so it can be
/// grabbed) and its numbers are sane.
pub fn restorable(g: &Geometry, monitors: &[Area]) -> bool {
    let sane = [g.x, g.y, g.width, g.height].iter().all(|v| v.is_finite()) && g.width > 0.0 && g.height > 0.0;
    sane && monitors.iter().any(|&(mx, my, mw, mh)| {
        g.x + VISIBLE_MARGIN <= mx + mw && g.x + g.width - VISIBLE_MARGIN >= mx && g.y >= my && g.y + 30.0 <= my + mh
    })
}

/// The size to restore, not below [`MIN_SIZE`].
pub fn clamped_size(g: &Geometry) -> (f64, f64) {
    (g.width.max(MIN_SIZE.0), g.height.max(MIN_SIZE.1))
}

/// Load `window.json` (none if missing or broken).
pub fn load(data_dir: &Path) -> Option<Geometry> {
    serde_json::from_str(&std::fs::read_to_string(data_dir.join(WINDOW_FILE)).ok()?).ok()
}

/// Save `window.json` (best effort).
pub fn save(data_dir: &Path, g: &Geometry) {
    if let Ok(text) = serde_json::to_string_pretty(g) {
        let _ = std::fs::write(data_dir.join(WINDOW_FILE), text);
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    /// A geometry.
    fn g(x: f64, y: f64) -> Geometry {
        Geometry {
            x,
            y,
            width: 1000.0,
            height: 700.0,
            maximized: false,
        }
    }

    #[test]
    fn visibility_and_size() {
        let screens = [(0.0, 25.0, 1440.0, 875.0), (1440.0, 0.0, 1920.0, 1080.0)];
        assert!(restorable(&g(100.0, 100.0), &screens));
        assert!(restorable(&g(2000.0, 50.0), &screens), "second monitor");
        assert!(!restorable(&g(5000.0, 100.0), &screens), "monitor unplugged");
        assert!(!restorable(&g(100.0, -400.0), &screens), "title bar off screen");
        assert!(!restorable(&g(f64::NAN, 0.0), &screens));
        assert!(!restorable(&g(100.0, 100.0), &[]));
        let small = Geometry {
            width: 300.0,
            height: 200.0,
            ..g(0.0, 0.0)
        };
        assert_eq!(clamped_size(&small), MIN_SIZE);
    }

    #[test]
    fn file_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(load(dir.path()), None);
        let geo = Geometry {
            maximized: true,
            ..g(10.0, 40.0)
        };
        save(dir.path(), &geo);
        assert_eq!(load(dir.path()), Some(geo));
        std::fs::write(dir.path().join("window.json"), "{").unwrap();
        assert_eq!(load(dir.path()), None);
    }
}
