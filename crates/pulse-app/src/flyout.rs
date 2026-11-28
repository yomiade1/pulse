//! The tray flyout's toggle and position (B5, U9).
//!
//! Clicking the tray icon while the flyout is open first deactivates the flyout (it closes on losing focus) and
//! then delivers the click. Without care that click reopens it, so the icon could never close the flyout. The
//! toggle remembers when the flyout closed because it lost focus and ignores a tray click that arrives within
//! [`CLICK_AFTER_BLUR`] of that.

use crate::placement::Rect;
use std::time::{Duration, Instant};

pub const CLICK_AFTER_BLUR: Duration = Duration::from_millis(350);
/// Gap between the flyout and the taskbar / screen edge, in logical pixels.
pub const MARGIN: f64 = 12.0;

#[derive(Debug, Default)]
pub struct Toggle {
    open: bool,
    closed_by_blur: Option<Instant>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Action {
    Open,
    Close,
    Ignore,
}

impl Toggle {
    #[cfg(test)]
    pub fn is_open(&self) -> bool {
        self.open
    }

    /// A left click on the tray icon was released.
    pub fn tray_click(&mut self, now: Instant) -> Action {
        if self.open {
            self.open = false;
            return Action::Close;
        }
        if let Some(t) = self.closed_by_blur.take()
            && now.saturating_duration_since(t) < CLICK_AFTER_BLUR
        {
            return Action::Ignore;
        }
        self.open = true;
        Action::Open
    }

    /// The flyout lost focus and was closed.
    pub fn blurred(&mut self, now: Instant) {
        if self.open {
            self.open = false;
            self.closed_by_blur = Some(now);
        }
    }

    /// The flyout was closed by its own controls (Escape, Open Pulse, Quit).
    pub fn closed(&mut self) {
        self.open = false;
        self.closed_by_blur = None;
    }
}

/// Places a `size` flyout next to the tray icon inside the work area of the monitor the icon is on: above a
/// bottom taskbar, below a top one, beside a side one, aligned to the icon and kept fully on screen.
pub fn position(
    icon: Option<Rect>,
    cursor: (i32, i32),
    work: Rect,
    bounds: Rect,
    size: (u32, u32),
    scale: f64,
) -> (i32, i32) {
    let m = (MARGIN * scale).round() as i64;
    let (w, h) = (size.0 as i64, size.1 as i64);
    let (wx, wy) = (work.x as i64, work.y as i64);
    let (wr, wb) = (wx + work.width as i64, wy + work.height as i64);
    let anchor = icon
        .map(|r| {
            (
                r.x as i64 + r.width as i64 / 2,
                r.y as i64 + r.height as i64 / 2,
            )
        })
        .unwrap_or((cursor.0 as i64, cursor.1 as i64));
    // Which edge the taskbar is on: the side where the work area is smaller than the monitor.
    let (bx, by) = (bounds.x as i64, bounds.y as i64);
    let br = bx + bounds.width as i64;
    let (x, y) = if wy > by {
        (anchor.0 - w / 2, wy + m)
    } else if wx > bx {
        (wx + m, anchor.1 - h / 2)
    } else if wr < br {
        (wr - w - m, anchor.1 - h / 2)
    } else {
        // Bottom taskbar, or an auto-hidden one: open above the icon, right-aligned like system flyouts.
        (anchor.0 - w / 2, wb - h - m)
    };
    let x = x.clamp(wx + m, (wr - w - m).max(wx));
    let y = y.clamp(wy + m, (wb - h - m).max(wy));
    (x as i32, y as i32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tray_click_after_blur_closes_instead_of_reopening() {
        let mut t = Toggle::default();
        let t0 = Instant::now();
        assert_eq!(t.tray_click(t0), Action::Open);
        // The click on the icon deactivates the flyout first...
        t.blurred(t0 + Duration::from_millis(1000));
        // ...then arrives: it must not reopen the flyout.
        assert_eq!(
            t.tray_click(t0 + Duration::from_millis(1080)),
            Action::Ignore
        );
        assert!(!t.is_open());
        // A later deliberate click opens it again.
        assert_eq!(t.tray_click(t0 + Duration::from_millis(2000)), Action::Open);
    }

    #[test]
    fn click_long_after_blur_opens_and_own_close_resets() {
        let mut t = Toggle::default();
        let t0 = Instant::now();
        t.tray_click(t0);
        t.blurred(t0);
        assert_eq!(t.tray_click(t0 + Duration::from_secs(5)), Action::Open);
        assert_eq!(t.tray_click(t0 + Duration::from_secs(6)), Action::Close);
        t.tray_click(t0 + Duration::from_secs(7));
        t.closed();
        assert_eq!(t.tray_click(t0 + Duration::from_secs(7)), Action::Open);
        // Blur while closed does nothing.
        let mut c = Toggle::default();
        c.blurred(t0);
        assert_eq!(c.tray_click(t0), Action::Open);
    }

    const BOUNDS: Rect = Rect {
        x: 0,
        y: 0,
        width: 1920,
        height: 1080,
    };

    #[test]
    fn bottom_taskbar_opens_above_the_icon_inside_the_work_area() {
        let work = Rect {
            x: 0,
            y: 0,
            width: 1920,
            height: 1032,
        };
        let icon = Rect {
            x: 1800,
            y: 1040,
            width: 24,
            height: 24,
        };
        let (x, y) = position(Some(icon), (1810, 1050), work, BOUNDS, (360, 420), 1.0);
        assert_eq!(y, 1032 - 420 - 12);
        assert_eq!(x, 1920 - 360 - 12);
    }

    #[test]
    fn top_and_side_taskbars() {
        let top = Rect {
            x: 0,
            y: 48,
            width: 1920,
            height: 1032,
        };
        let (_, y) = position(None, (900, 10), top, BOUNDS, (360, 420), 1.0);
        assert_eq!(y, 48 + 12);
        let left = Rect {
            x: 60,
            y: 0,
            width: 1860,
            height: 1080,
        };
        let (x, y) = position(None, (20, 500), left, BOUNDS, (360, 420), 1.0);
        assert_eq!(x, 72);
        assert_eq!(y, 500 - 210);
        let right = Rect {
            x: 0,
            y: 0,
            width: 1860,
            height: 1080,
        };
        let (x, _) = position(None, (1900, 1070), right, BOUNDS, (360, 420), 2.0);
        assert_eq!(x, 1860 - 360 - 24);
    }

    #[test]
    fn second_monitor_with_negative_origin() {
        let bounds = Rect {
            x: -1280,
            y: 0,
            width: 1280,
            height: 1024,
        };
        let work = Rect {
            x: -1280,
            y: 0,
            width: 1280,
            height: 984,
        };
        let (x, y) = position(None, (-100, 1000), work, bounds, (360, 420), 1.0);
        assert!(x >= -1280 && x + 360 <= 0);
        assert_eq!(y, 984 - 420 - 12);
    }
}
