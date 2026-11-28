//! Window placement (B11): a default that fits the work area of small or scaled displays, placement remembered
//! per monitor, and clamping so a restored window is never off screen or larger than the work area.
//! All values are physical pixels.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

impl Rect {
    pub fn contains(&self, x: i32, y: i32) -> bool {
        x >= self.x
            && y >= self.y
            && (x as i64) < self.x as i64 + self.width as i64
            && (y as i64) < self.y as i64 + self.height as i64
    }

    fn right(&self) -> i64 {
        self.x as i64 + self.width as i64
    }

    fn bottom(&self) -> i64 {
        self.y as i64 + self.height as i64
    }
}

/// A display as the window system reports it.
#[derive(Clone, Debug, PartialEq)]
pub struct MonitorInfo {
    /// Stable-enough identity: device name plus resolution, so a different display on the same port is new.
    pub key: String,
    pub bounds: Rect,
    pub work_area: Rect,
    pub scale: f64,
    pub primary: bool,
}

pub fn monitor_key(name: Option<&str>, bounds: Rect) -> String {
    format!(
        "{}@{}x{}",
        name.unwrap_or("display"),
        bounds.width,
        bounds.height
    )
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct Placement {
    pub rect: Option<Rect>,
    pub maximized: bool,
}

/// Default logical size: large enough for two columns, small enough for a 1366×768 laptop at 100%.
pub const DEFAULT_LOGICAL: (f64, f64) = (1200.0, 780.0);
/// Minimum logical size; the layout works down to 400 px wide.
pub const MIN_LOGICAL: (f64, f64) = (400.0, 480.0);
/// The default never takes more than this share of the work area.
const DEFAULT_SHARE: f64 = 0.92;

/// The default window, centred in the work area and no larger than [`DEFAULT_SHARE`] of it.
pub fn default_rect(monitor: &MonitorInfo) -> Rect {
    let w = monitor.work_area;
    let width = ((DEFAULT_LOGICAL.0 * monitor.scale).round() as u32)
        .min((w.width as f64 * DEFAULT_SHARE) as u32)
        .max(1);
    let height = ((DEFAULT_LOGICAL.1 * monitor.scale).round() as u32)
        .min((w.height as f64 * DEFAULT_SHARE) as u32)
        .max(1);
    Rect {
        x: w.x + ((w.width - width) / 2) as i32,
        y: w.y + ((w.height - height) / 2) as i32,
        width,
        height,
    }
}

/// Fits `want` inside `work`: shrinks it to the work area (never below the minimum unless the work area is
/// smaller) and moves it so that it is fully visible.
pub fn clamp(want: Rect, work: Rect, scale: f64) -> Rect {
    let min_w = ((MIN_LOGICAL.0 * scale) as u32).min(work.width);
    let min_h = ((MIN_LOGICAL.1 * scale) as u32).min(work.height);
    let width = want.width.clamp(min_w, work.width);
    let height = want.height.clamp(min_h, work.height);
    let max_x = work.right() - width as i64;
    let max_y = work.bottom() - height as i64;
    Rect {
        x: (want.x as i64).clamp(work.x as i64, max_x) as i32,
        y: (want.y as i64).clamp(work.y as i64, max_y) as i32,
        width,
        height,
    }
}

/// Where to open the window: the saved placement on the monitor it was last on when that monitor is still
/// connected, otherwise the default on the monitor under the cursor (or the primary one).
pub fn choose(
    monitors: &[MonitorInfo],
    saved: &std::collections::BTreeMap<String, Placement>,
    last_monitor: Option<&str>,
    cursor: Option<(i32, i32)>,
) -> Option<(Rect, bool)> {
    if let Some(key) = last_monitor
        && let Some(m) = monitors.iter().find(|m| m.key == key)
        && let Some(p) = saved.get(key)
        && let Some(r) = p.rect
    {
        return Some((clamp(r, m.work_area, m.scale), p.maximized));
    }
    let monitor = cursor
        .and_then(|(x, y)| monitors.iter().find(|m| m.bounds.contains(x, y)))
        .or_else(|| monitors.iter().find(|m| m.primary))
        .or_else(|| monitors.first())?;
    if let Some(p) = saved.get(&monitor.key)
        && let Some(r) = p.rect
    {
        return Some((clamp(r, monitor.work_area, monitor.scale), p.maximized));
    }
    Some((default_rect(monitor), false))
}

/// The monitor that holds most of `rect` (its centre), for remembering where the window was.
pub fn monitor_for(monitors: &[MonitorInfo], rect: Rect) -> Option<&MonitorInfo> {
    let cx = (rect.x as i64 + rect.width as i64 / 2) as i32;
    let cy = (rect.y as i64 + rect.height as i64 / 2) as i32;
    monitors
        .iter()
        .find(|m| m.bounds.contains(cx, cy))
        .or_else(|| monitors.iter().find(|m| m.primary))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    fn laptop() -> MonitorInfo {
        // 1366×768 at 100% with a 40 px taskbar.
        MonitorInfo {
            key: "A@1366x768".into(),
            bounds: Rect {
                x: 0,
                y: 0,
                width: 1366,
                height: 768,
            },
            work_area: Rect {
                x: 0,
                y: 0,
                width: 1366,
                height: 728,
            },
            scale: 1.0,
            primary: true,
        }
    }

    fn scaled_right() -> MonitorInfo {
        // 2560×1440 at 150% to the right of the laptop.
        MonitorInfo {
            key: "B@2560x1440".into(),
            bounds: Rect {
                x: 1366,
                y: 0,
                width: 2560,
                height: 1440,
            },
            work_area: Rect {
                x: 1366,
                y: 0,
                width: 2560,
                height: 1380,
            },
            scale: 1.5,
            primary: false,
        }
    }

    #[test]
    fn default_fits_small_laptop_and_is_centred() {
        let r = default_rect(&laptop());
        assert!(r.width <= 1366 && r.height <= 728);
        assert_eq!(r.width, 1200);
        assert_eq!(r.height, (728.0 * 0.92) as u32);
        assert_eq!(r.x, (1366 - 1200) / 2);
    }

    #[test]
    fn default_scales_with_dpi_but_stays_inside() {
        let m = MonitorInfo {
            scale: 2.0,
            ..laptop()
        };
        let r = default_rect(&m);
        assert!(r.width <= (1366.0 * 0.92) as u32 && r.height <= (728.0 * 0.92) as u32);
    }

    #[test]
    fn clamp_moves_off_screen_windows_back_and_shrinks_oversized_ones() {
        let work = laptop().work_area;
        let r = clamp(
            Rect {
                x: 3000,
                y: -500,
                width: 1450,
                height: 950,
            },
            work,
            1.0,
        );
        assert_eq!((r.width, r.height), (1366, 728));
        assert_eq!((r.x, r.y), (0, 0));
        let r = clamp(
            Rect {
                x: 1000,
                y: 600,
                width: 800,
                height: 600,
            },
            work,
            1.0,
        );
        assert_eq!((r.x, r.y), (1366 - 800, 728 - 600));
        let r = clamp(
            Rect {
                x: 10,
                y: 10,
                width: 100,
                height: 100,
            },
            work,
            1.0,
        );
        assert_eq!((r.width, r.height), (400, 480));
    }

    #[test]
    fn saved_placement_is_used_on_its_monitor_and_clamped() {
        let monitors = vec![laptop(), scaled_right()];
        let mut saved = BTreeMap::new();
        saved.insert(
            "B@2560x1440".to_string(),
            Placement {
                rect: Some(Rect {
                    x: 3500,
                    y: 100,
                    width: 1600,
                    height: 1000,
                }),
                maximized: true,
            },
        );
        let (r, max) = choose(&monitors, &saved, Some("B@2560x1440"), None).unwrap();
        assert!(max);
        assert_eq!(r.x as i64 + r.width as i64, 1366 + 2560);
        // The monitor is gone: fall back to the default on the primary monitor.
        let (r, max) = choose(&monitors[..1], &saved, Some("B@2560x1440"), None).unwrap();
        assert!(!max);
        assert_eq!(r, default_rect(&laptop()));
    }

    #[test]
    fn new_window_opens_on_the_cursor_monitor() {
        let monitors = vec![laptop(), scaled_right()];
        let (r, _) = choose(&monitors, &BTreeMap::new(), None, Some((2000, 500))).unwrap();
        assert!(scaled_right().work_area.contains(r.x, r.y));
        assert!(choose(&[], &BTreeMap::new(), None, None).is_none());
    }

    #[test]
    fn monitor_for_uses_the_centre() {
        let monitors = vec![laptop(), scaled_right()];
        let m = monitor_for(
            &monitors,
            Rect {
                x: 1200,
                y: 0,
                width: 800,
                height: 600,
            },
        )
        .unwrap();
        assert_eq!(m.key, "B@2560x1440");
        assert_eq!(
            monitor_key(Some(r"\\.\DISPLAY1"), laptop().bounds),
            r"\\.\DISPLAY1@1366x768"
        );
    }
}
