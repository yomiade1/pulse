//! Sustained threshold classification with per-kind cooldown. Only observed interval time counts toward
//! duration; unknown readings and gaps break a run. Mirrors `ThresholdMonitor` in 0.2.1 with its default rules
//! (CPU over 85% and memory over 90% for two minutes, less than 10 GB free on a volume, 30 minutes between
//! alerts of one kind); since 1.0 every threshold, duration and the cooldown come from `AlertRules`, with
//! per-volume overrides and per-app CPU and memory rules.

use crate::accounting::MAX_INTERVAL_SECONDS;
use crate::model::{Alert, Snapshot};
use crate::settings::{AlertRules, AppRule};
use crate::time::Timestamp;
use std::collections::HashMap;
use std::sync::Mutex;

pub const SUSTAIN_SECONDS: f64 = 120.0;
pub const COOLDOWN_SECONDS: f64 = 30.0 * 60.0;
pub const LOW_DISK_BYTES: f64 = 10.0 * 1024.0 * 1024.0 * 1024.0;
const GB: f64 = 1024.0 * 1024.0 * 1024.0;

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

/// A number as people read it: no decimals when whole.
fn num(value: f64) -> String {
    if (value - value.round()).abs() < 1e-9 {
        whole(value)
    } else {
        format!("{value:.1}")
    }
}

/// "2 minutes", "90 seconds", "1 minute".
fn span(seconds: f64) -> String {
    if seconds >= 60.0 && (seconds % 60.0).abs() < 1e-9 {
        let m = seconds / 60.0;
        format!("{} minute{}", whole(m), if m == 1.0 { "" } else { "s" })
    } else {
        format!("{} seconds", whole(seconds))
    }
}

/// An app rule's combined reading: CPU (share of the machine) and private bytes summed over every app with the
/// rule's executable name. CPU is unknown when no matching app has a reading.
fn app_usage(s: &Snapshot, rule: &AppRule) -> (Option<f64>, Option<f64>, bool) {
    let mut cpu: Option<f64> = None;
    let mut memory: Option<f64> = None;
    let mut seen = false;
    for a in s
        .apps
        .iter()
        .filter(|a| a.name.eq_ignore_ascii_case(rule.name.trim()))
    {
        seen = true;
        if let Some(c) = a.cpu {
            *cpu.get_or_insert(0.0) += c;
        }
        if let Some(m) = a.private_bytes {
            *memory.get_or_insert(0.0) += m as f64;
        }
    }
    (cpu, memory, seen)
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

    pub fn observe(&self, s: &Snapshot, rules: &AlertRules) -> Vec<Alert> {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let valid =
            !s.wall_clock_discontinuity && s.interval > 0.0 && s.interval <= MAX_INTERVAL_SECONDS;
        let cooldown = rules.cooldown_minutes.max(1.0) * 60.0;
        let mut raised = Vec::new();
        let mut track = |kind: &str,
                         over: Option<bool>,
                         needed: f64,
                         title: &str,
                         message: &dyn Fn(f64) -> String| {
            if over != Some(true) || !valid {
                state.sustained.insert(kind.to_owned(), 0.0);
                return;
            }
            let seconds = state.sustained.get(kind).copied().unwrap_or(0.0) + s.interval;
            state.sustained.insert(kind.to_owned(), seconds);
            let cooled = state
                .last_alert
                .get(kind)
                .is_none_or(|at| s.at.seconds_since(*at) >= cooldown);
            if seconds >= needed && cooled {
                state.last_alert.insert(kind.to_owned(), s.at);
                raised.push(Alert {
                    kind: kind.to_owned(),
                    title: title.to_owned(),
                    message: message(seconds),
                });
            }
        };

        let cpu = &rules.cpu;
        track(
            "cpu",
            s.cpu
                .value
                .filter(|_| cpu.enabled)
                .map(|c| c > cpu.threshold),
            cpu.seconds,
            "Sustained high CPU",
            &|t| {
                format!(
                    "Machine CPU has stayed above {}% for {} minutes.",
                    num(cpu.threshold),
                    whole(t / 60.0)
                )
            },
        );
        let mem = &rules.memory;
        let memory = match (s.memory_used.value, s.memory_total.value) {
            (Some(used), Some(total)) if total > 0.0 && mem.enabled => {
                Some(used / total * 100.0 > mem.threshold)
            }
            _ => None,
        };
        track(
            "memory",
            memory,
            mem.seconds,
            "Sustained high memory",
            &|t| {
                format!(
                    "Over {}% of physical memory has been in use for {} minutes.",
                    num(mem.threshold),
                    whole(t / 60.0)
                )
            },
        );
        // The system volume keeps the 0.2.1 kind "disk"; its rule is its own override when there is one.
        let system_root = s.volumes.iter().find(|v| v.system).map(|v| v.root.clone());
        let system_rule = rules.volume(system_root.as_deref().unwrap_or(""));
        let limit = system_rule.free_gb * GB;
        track(
            "disk",
            s.disk_free
                .value
                .filter(|_| system_rule.enabled)
                .map(|f| f < limit),
            SUSTAIN_SECONDS,
            "Low disk space",
            &|_| {
                format!(
                    "The system volume has less than {} GB available.",
                    num(system_rule.free_gb)
                )
            },
        );
        for v in s.volumes.iter().filter(|v| !v.system) {
            let rule = rules.volume(&v.root);
            let root = v.root.clone();
            let gb = rule.free_gb;
            track(
                &format!("disk:{}", v.root),
                v.free.filter(|_| rule.enabled).map(|f| f < gb * GB),
                SUSTAIN_SECONDS,
                "Low disk space",
                &move |_| format!("Volume {root} has less than {} GB available.", num(gb)),
            );
        }
        for rule in rules
            .apps
            .iter()
            .filter(|r| r.enabled && !r.name.trim().is_empty())
        {
            let (cpu, memory, seen) = app_usage(s, rule);
            let name = rule.name.trim().to_owned();
            if let Some(limit) = rule.cpu_percent {
                track(
                    &format!("app:{}:cpu", name.to_lowercase()),
                    seen.then_some(cpu.map(|c| c > limit)).flatten(),
                    rule.seconds,
                    "App using a lot of CPU",
                    &|t| {
                        format!(
                            "{name} has used more than {}% of the CPU for {}.",
                            num(limit),
                            span(t)
                        )
                    },
                );
            }
            if let Some(limit) = rule.memory_mb {
                track(
                    &format!("app:{}:memory", name.to_lowercase()),
                    seen.then_some(memory.map(|m| m > limit * 1024.0 * 1024.0))
                        .flatten(),
                    rule.seconds,
                    "App using a lot of memory",
                    &|t| {
                        format!(
                            "{name} has used more than {} MB of memory for {}.",
                            num(limit),
                            span(t)
                        )
                    },
                );
            }
        }
        raised
    }

    pub fn describe(&self, s: Option<&Snapshot>, rules: &AlertRules) -> Vec<String> {
        let Some(s) = s else { return Vec::new() };
        let mut messages = Vec::new();
        let cpu = &rules.cpu;
        if cpu.enabled && s.cpu.value.is_some_and(|c| c > cpu.threshold) {
            let t = self.sustained_seconds("cpu");
            messages.push(if t >= cpu.seconds {
                format!(
                    "CPU has stayed above {}% for {} observed seconds; inspect contributors.",
                    num(cpu.threshold),
                    whole(t)
                )
            } else {
                format!(
                    "CPU exceeded {}% in the current interval; not yet sustained.",
                    num(cpu.threshold)
                )
            });
        }
        let mem = &rules.memory;
        if let (Some(used), Some(total)) = (s.memory_used.value, s.memory_total.value)
            && mem.enabled
            && total > 0.0
            && used / total * 100.0 > mem.threshold
        {
            let t = self.sustained_seconds("memory");
            messages.push(if t >= mem.seconds {
                format!(
                    "Over {}% physical memory in use for {} observed seconds.",
                    num(mem.threshold),
                    whole(t)
                )
            } else {
                format!("Over {}% physical memory is in use.", num(mem.threshold))
            });
        }
        let system_root = s.volumes.iter().find(|v| v.system).map(|v| v.root.clone());
        let system_rule = rules.volume(system_root.as_deref().unwrap_or(""));
        if system_rule.enabled
            && s.disk_free
                .value
                .is_some_and(|f| f < system_rule.free_gb * GB)
        {
            messages.push(format!(
                "System volume has less than {} GB available.",
                num(system_rule.free_gb)
            ));
        }
        for v in s.volumes.iter().filter(|v| !v.system) {
            let rule = rules.volume(&v.root);
            if rule.enabled && v.free.is_some_and(|f| f < rule.free_gb * GB) {
                messages.push(format!(
                    "Volume {} has less than {} GB available.",
                    v.root,
                    num(rule.free_gb)
                ));
            }
        }
        for rule in rules
            .apps
            .iter()
            .filter(|r| r.enabled && !r.name.trim().is_empty())
        {
            let (cpu, memory, _) = app_usage(s, rule);
            let name = rule.name.trim();
            if let (Some(limit), Some(c)) = (rule.cpu_percent, cpu)
                && c > limit
            {
                messages.push(format!(
                    "{name} is using more than {}% of the CPU.",
                    num(limit)
                ));
            }
            if let (Some(limit), Some(m)) = (rule.memory_mb, memory)
                && m > limit * 1024.0 * 1024.0
            {
                messages.push(format!(
                    "{name} is using more than {} MB of memory.",
                    num(limit)
                ));
            }
        }
        messages
    }
}

#[cfg(test)]
impl ThresholdMonitor {
    fn observe_default(&self, s: &Snapshot) -> Vec<Alert> {
        self.observe(s, &AlertRules::default())
    }

    fn describe_default(&self, s: Option<&Snapshot>) -> Vec<String> {
        self.describe(s, &AlertRules::default())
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
            raised.extend(m.observe_default(&hot(i, Some(95.0), 10.0, false)));
        }
        assert!(raised.is_empty(), "110 s is not sustained");
        raised.extend(m.observe_default(&hot(11, Some(95.0), 10.0, false)));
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
            raised.extend(m.observe_default(&hot(i, Some(95.0), 10.0, false)));
        }
        assert_eq!(raised.iter().filter(|a| a.kind == "cpu").count(), 1);
        for i in 100..200 {
            raised.extend(m.observe_default(&hot(i, Some(95.0), 10.0, false)));
        }
        assert_eq!(raised.iter().filter(|a| a.kind == "cpu").count(), 2);
    }

    #[test]
    fn unknown_readings_and_gaps_reset_the_run() {
        let m = ThresholdMonitor::new();
        for i in 0..5 {
            m.observe_default(&hot(i, Some(95.0), 10.0, false));
        }
        assert_eq!(m.sustained_seconds("cpu"), 50.0);
        m.observe_default(&hot(5, None, 10.0, false));
        assert_eq!(m.sustained_seconds("cpu"), 0.0);
        m.observe_default(&hot(6, Some(95.0), 10.0, false));
        m.observe_default(&hot(7, Some(95.0), 10.0, true));
        assert_eq!(m.sustained_seconds("cpu"), 0.0, "wall-clock gap resets");
        m.observe_default(&hot(8, Some(95.0), 20.0, false));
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
            kinds.extend(m.observe_default(&next).into_iter().map(|a| a.kind));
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
            raised.extend(m.observe_default(&next));
        }
        assert_eq!(raised.len(), 1);
        assert_eq!(
            raised[0].message,
            r"Volume D:\ has less than 10 GB available."
        );
        assert_eq!(
            m.describe_default(Some(&s)),
            vec![r"Volume D:\ has less than 10 GB available.".to_owned()]
        );
    }

    #[test]
    fn describe_reports_current_and_sustained_state() {
        let m = ThresholdMonitor::new();
        assert!(m.describe_default(None).is_empty());
        assert!(
            m.describe_default(Some(&hot(0, Some(95.0), 10.0, false)))[0]
                .contains("not yet sustained")
        );
        for i in 0..12 {
            m.observe_default(&hot(i, Some(95.0), 10.0, false));
        }
        assert!(
            m.describe_default(Some(&hot(12, Some(95.0), 10.0, false)))[0]
                .contains("120 observed seconds")
        );
    }

    fn rules() -> AlertRules {
        let mut r = AlertRules::default();
        r.cpu.threshold = 50.0;
        r.cpu.seconds = 30.0;
        r.cooldown_minutes = 5.0;
        r
    }

    #[test]
    fn thresholds_durations_and_cooldown_come_from_the_rules() {
        let m = ThresholdMonitor::new();
        let r = rules();
        let mut raised = Vec::new();
        for i in 0..2 {
            raised.extend(m.observe(&hot(i, Some(60.0), 10.0, false), &r));
        }
        assert!(raised.is_empty(), "20 s is under the 30 s duration");
        raised.extend(m.observe(&hot(2, Some(60.0), 10.0, false), &r));
        assert_eq!(raised.len(), 1);
        assert_eq!(
            raised[0].message,
            "Machine CPU has stayed above 50% for 1 minutes."
        );
        // 5-minute cooldown: the next alert comes 30 observations (300 s) after the first.
        for i in 3..32 {
            raised.extend(m.observe(&hot(i, Some(60.0), 10.0, false), &r));
        }
        assert_eq!(raised.len(), 1);
        raised.extend(m.observe(&hot(32, Some(60.0), 10.0, false), &r));
        assert_eq!(raised.len(), 2);
        assert!(m.describe(Some(&hot(33, Some(60.0), 10.0, false)), &r)[0].contains("above 50%"));
        let mut off = r.clone();
        off.cpu.enabled = false;
        assert!(
            m.observe(&hot(40, Some(99.0), 10.0, false), &off)
                .is_empty()
        );
        assert_eq!(
            m.sustained_seconds("cpu"),
            0.0,
            "a disabled rule resets its run"
        );
        assert!(
            m.describe(Some(&hot(41, Some(99.0), 10.0, false)), &off)
                .is_empty()
        );
    }

    #[test]
    fn volume_overrides_and_disabled_volumes() {
        let m = ThresholdMonitor::new();
        let mut s = samples::snapshot(None, 10.0, Some(1.0), None, None, false);
        s.disk_free = samples::metric(Some(1e12), "bytes");
        s.volumes = vec![crate::model::Volume {
            root: r"E:\".into(),
            label: None,
            file_system: None,
            free: Some(30.0 * GB),
            total: Some(1e12),
            system: false,
            status: "available".into(),
        }];
        let mut r = AlertRules::default();
        r.volume_overrides.push(crate::settings::VolumeRule {
            root: r"e:\".into(),
            enabled: true,
            free_gb: 50.0,
        });
        let mut raised = Vec::new();
        for i in 0..12 {
            let mut n = s.clone();
            n.at = samples::at().add_seconds(i as f64 * 10.0);
            raised.extend(m.observe(&n, &r));
        }
        assert_eq!(raised.len(), 1);
        assert_eq!(
            raised[0].message,
            r"Volume E:\ has less than 50 GB available."
        );
        r.volume_overrides[0].enabled = false;
        assert!(m.describe(Some(&s), &r).is_empty());
        assert!(
            m.describe(Some(&s), &AlertRules::default()).is_empty(),
            "30 GB free is fine by default"
        );
    }

    #[test]
    fn app_rules_sum_every_app_with_the_name() {
        let m = ThresholdMonitor::new();
        let app = |path: &str, cpu: Option<f64>, mem: i64| crate::model::AppRow {
            identity: path.to_uppercase(),
            name: "node.exe".into(),
            cpu,
            private_bytes: Some(mem),
            processes: 1,
            memory_unavailable: 0,
            cpu_unavailable: 0,
            cpu_partial: false,
        };
        let mut r = AlertRules::default();
        r.apps.push(AppRule {
            name: "Node.exe".into(),
            cpu_percent: Some(30.0),
            memory_mb: Some(1000.0),
            seconds: 20.0,
            ..AppRule::default()
        });
        let snap = |i: i64, a: f64, b: Option<f64>| {
            let mut s = samples::snapshot(
                Some(samples::at().add_seconds(i as f64 * 10.0)),
                10.0,
                Some(1.0),
                Some(vec![
                    app(r"C:\a\node.exe", Some(a), 600 << 20),
                    app(r"C:\b\node.exe", b, 600 << 20),
                ]),
                None,
                false,
            );
            s.volumes.clear();
            s.disk_free = samples::metric(Some(1e12), "bytes");
            s
        };
        let mut raised = Vec::new();
        for i in 0..2 {
            raised.extend(m.observe(&snap(i, 20.0, Some(15.0)), &r));
        }
        let kinds: Vec<&str> = raised.iter().map(|a| a.kind.as_str()).collect();
        assert_eq!(kinds, ["app:node.exe:cpu", "app:node.exe:memory"]);
        assert_eq!(
            raised[0].message,
            "Node.exe has used more than 30% of the CPU for 20 seconds."
        );
        assert_eq!(
            raised[1].message,
            "Node.exe has used more than 1000 MB of memory for 20 seconds."
        );
        // One copy without a reading still counts the other; no matching app at all resets the run.
        let partial = m.observe(&snap(2, 35.0, None), &r);
        assert!(partial.is_empty());
        assert_eq!(m.sustained_seconds("app:node.exe:cpu"), 30.0);
        let mut gone = snap(3, 35.0, None);
        gone.apps.clear();
        m.observe(&gone, &r);
        assert_eq!(m.sustained_seconds("app:node.exe:cpu"), 0.0);
        assert_eq!(
            m.describe(Some(&snap(4, 40.0, Some(1.0))), &r),
            vec![
                "Node.exe is using more than 30% of the CPU.".to_owned(),
                "Node.exe is using more than 1000 MB of memory.".to_owned()
            ]
        );
    }
}
