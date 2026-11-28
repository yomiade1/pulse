//! Sustained threshold classification with per-kind cooldown. Only observed interval time counts toward
//! duration; unknown readings and gaps break a run. Mirrors `ThresholdMonitor` in 0.2.1, plus one rule per
//! non-system fixed volume (B18).

use crate::accounting::MAX_INTERVAL_SECONDS;
use crate::model::{Alert, Snapshot};
use crate::time::Timestamp;
use std::collections::HashMap;
use std::sync::Mutex;

pub const SUSTAIN_SECONDS: f64 = 120.0;
pub const COOLDOWN_SECONDS: f64 = 30.0 * 60.0;
pub const LOW_DISK_BYTES: f64 = 10.0 * 1024.0 * 1024.0 * 1024.0;

#[derive(Default)]
struct State {
    sustained: HashMap<String, f64>,
    last_alert: HashMap<String, Timestamp>,
}

#[derive(Default)]
pub struct ThresholdMonitor {
    state: Mutex<State>,
}

/// Rounds half away from zero, matching .NET `"0"` numeric formatting.
fn whole(value: f64) -> String {
    format!("{}", value.round() as i64)
}

impl ThresholdMonitor {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn sustained_seconds(&self, kind: &str) -> f64 {
        self.state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .sustained
            .get(kind)
            .copied()
            .unwrap_or(0.0)
    }

    pub fn observe(&self, s: &Snapshot) -> Vec<Alert> {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let valid =
            !s.wall_clock_discontinuity && s.interval > 0.0 && s.interval <= MAX_INTERVAL_SECONDS;
        let mut raised = Vec::new();
        let mut track =
            |kind: &str, over: Option<bool>, title: &str, message: &dyn Fn(f64) -> String| {
                if over != Some(true) || !valid {
                    state.sustained.insert(kind.to_owned(), 0.0);
                    return;
                }
                let seconds = state.sustained.get(kind).copied().unwrap_or(0.0) + s.interval;
                state.sustained.insert(kind.to_owned(), seconds);
                let cooled = state
                    .last_alert
                    .get(kind)
                    .is_none_or(|at| s.at.seconds_since(*at) >= COOLDOWN_SECONDS);
                if seconds >= SUSTAIN_SECONDS && cooled {
                    state.last_alert.insert(kind.to_owned(), s.at);
                    raised.push(Alert {
                        kind: kind.to_owned(),
                        title: title.to_owned(),
                        message: message(seconds),
                    });
                }
            };

        track(
            "cpu",
            s.cpu.value.map(|c| c > 85.0),
            "Sustained high CPU",
            &|t| {
                format!(
                    "Machine CPU has stayed above 85% for {} minutes.",
                    whole(t / 60.0)
                )
            },
        );
        let memory = match (s.memory_used.value, s.memory_total.value) {
            (Some(used), Some(total)) if total > 0.0 => Some(used / total > 0.9),
            _ => None,
        };
        track("memory", memory, "Sustained high memory", &|t| {
            format!(
                "Over 90% of physical memory has been in use for {} minutes.",
                whole(t / 60.0)
            )
        });
        track(
            "disk",
            s.disk_free.value.map(|f| f < LOW_DISK_BYTES),
            "Low disk space",
            &|_| "The system volume has less than 10 GB available.".to_owned(),
        );
        for v in s.volumes.iter().filter(|v| !v.system) {
            let root = v.root.clone();
            track(
                &format!("disk:{}", v.root),
                v.free.map(|f| f < LOW_DISK_BYTES),
                "Low disk space",
                &move |_| format!("Volume {root} has less than 10 GB available."),
            );
        }
        raised
    }

    pub fn describe(&self, s: Option<&Snapshot>) -> Vec<String> {
        let Some(s) = s else { return Vec::new() };
        let mut messages = Vec::new();
        if s.cpu.value.is_some_and(|c| c > 85.0) {
            let t = self.sustained_seconds("cpu");
            messages.push(if t >= SUSTAIN_SECONDS {
                format!(
                    "CPU has stayed above 85% for {} observed seconds; inspect contributors.",
                    whole(t)
                )
            } else {
                "CPU exceeded 85% in the current interval; not yet sustained.".to_owned()
            });
        }
        if let (Some(used), Some(total)) = (s.memory_used.value, s.memory_total.value)
            && total > 0.0
            && used / total > 0.9
        {
            let t = self.sustained_seconds("memory");
            messages.push(if t >= SUSTAIN_SECONDS {
                format!(
                    "Over 90% physical memory in use for {} observed seconds.",
                    whole(t)
                )
            } else {
                "Over 90% physical memory is in use.".to_owned()
            });
        }
        if s.disk_free.value.is_some_and(|f| f < LOW_DISK_BYTES) {
            messages.push("System volume has less than 10 GB available.".to_owned());
        }
        for v in s
            .volumes
            .iter()
            .filter(|v| !v.system && v.free.is_some_and(|f| f < LOW_DISK_BYTES))
        {
            messages.push(format!("Volume {} has less than 10 GB available.", v.root));
        }
        messages
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::samples;

    fn hot(i: i64, cpu: Option<f64>, interval: f64, gap: bool) -> Snapshot {
        let mut s = samples::snapshot(
            Some(samples::at().add_seconds(i as f64 * 10.0)),
            interval,
            cpu,
            None,
            None,
            gap,
        );
        s.memory_used = samples::metric(Some(1.0), "bytes");
        s.disk_free = samples::metric(Some(1e12), "bytes");
        s.volumes.clear();
        s
    }

    #[test]
    fn cpu_alert_needs_two_observed_minutes() {
        let m = ThresholdMonitor::new();
        let mut raised = Vec::new();
        for i in 0..11 {
            raised.extend(m.observe(&hot(i, Some(95.0), 10.0, false)));
        }
        assert!(raised.is_empty(), "110 s is not sustained");
        raised.extend(m.observe(&hot(11, Some(95.0), 10.0, false)));
        assert_eq!(raised.iter().filter(|a| a.kind == "cpu").count(), 1);
        assert_eq!(
            raised[0].message,
            "Machine CPU has stayed above 85% for 2 minutes."
        );
    }

    #[test]
    fn cooldown_suppresses_repeats() {
        let m = ThresholdMonitor::new();
        let mut raised = Vec::new();
        for i in 0..100 {
            raised.extend(m.observe(&hot(i, Some(95.0), 10.0, false)));
        }
        assert_eq!(raised.iter().filter(|a| a.kind == "cpu").count(), 1);
        for i in 100..200 {
            raised.extend(m.observe(&hot(i, Some(95.0), 10.0, false)));
        }
        assert_eq!(raised.iter().filter(|a| a.kind == "cpu").count(), 2);
    }

    #[test]
    fn unknown_readings_and_gaps_reset_the_run() {
        let m = ThresholdMonitor::new();
        for i in 0..5 {
            m.observe(&hot(i, Some(95.0), 10.0, false));
        }
        assert_eq!(m.sustained_seconds("cpu"), 50.0);
        m.observe(&hot(5, None, 10.0, false));
        assert_eq!(m.sustained_seconds("cpu"), 0.0);
        m.observe(&hot(6, Some(95.0), 10.0, false));
        m.observe(&hot(7, Some(95.0), 10.0, true));
        assert_eq!(m.sustained_seconds("cpu"), 0.0, "wall-clock gap resets");
        m.observe(&hot(8, Some(95.0), 20.0, false));
        assert_eq!(
            m.sustained_seconds("cpu"),
            0.0,
            "interval over 15 s is not counted"
        );
    }

    #[test]
    fn memory_and_disk_thresholds() {
        let m = ThresholdMonitor::new();
        let mut s = samples::snapshot(None, 10.0, Some(1.0), None, None, false);
        s.memory_used = samples::metric(Some(95.0), "bytes");
        s.memory_total = samples::metric(Some(100.0), "bytes");
        s.disk_free = samples::metric(Some(1e9), "bytes");
        s.volumes.clear();
        let mut kinds = Vec::new();
        for i in 0..12 {
            let mut next = s.clone();
            next.at = samples::at().add_seconds(i as f64 * 10.0);
            kinds.extend(m.observe(&next).into_iter().map(|a| a.kind));
        }
        kinds.sort();
        kinds.dedup();
        assert_eq!(kinds.join(","), "disk,memory");
    }

    #[test]
    fn non_system_volumes_are_watched() {
        let m = ThresholdMonitor::new();
        let mut s = samples::snapshot(None, 10.0, Some(1.0), None, None, false);
        s.volumes.push(crate::model::Volume {
            root: r"D:\".into(),
            label: None,
            file_system: None,
            free: Some(1e9),
            total: Some(1e12),
            system: false,
            status: "available".into(),
        });
        let mut raised = Vec::new();
        for i in 0..12 {
            let mut next = s.clone();
            next.at = samples::at().add_seconds(i as f64 * 10.0);
            raised.extend(m.observe(&next));
        }
        assert_eq!(raised.len(), 1);
        assert_eq!(
            raised[0].message,
            r"Volume D:\ has less than 10 GB available."
        );
        assert_eq!(
            m.describe(Some(&s)),
            vec![r"Volume D:\ has less than 10 GB available.".to_owned()]
        );
    }

    #[test]
    fn describe_reports_current_and_sustained_state() {
        let m = ThresholdMonitor::new();
        assert!(m.describe(None).is_empty());
        assert!(
            m.describe(Some(&hot(0, Some(95.0), 10.0, false)))[0].contains("not yet sustained")
        );
        for i in 0..12 {
            m.observe(&hot(i, Some(95.0), 10.0, false));
        }
        assert!(
            m.describe(Some(&hot(12, Some(95.0), 10.0, false)))[0].contains("120 observed seconds")
        );
    }
}
