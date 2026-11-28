//! The data side of the bridge between the engine and the page: what the page receives at start, the rolling
//! sample series charts draw from, settings validation for instant-apply Settings, process lookup by identity,
//! and the history CSV. Contract records (`Snapshot`, `PortRow`, ...) cross the bridge unchanged, in their
//! PascalCase contract shape; types defined here use camelCase.

use pulse_engine::engine::HistoryReport;
use pulse_engine::time::Timestamp;
use pulse_engine::*;
use serde::Serialize;
use serde_json::Value;
use std::collections::{BTreeMap, VecDeque};
use std::sync::Arc;

/// Event names pushed to the page.
pub mod events {
    pub const SNAPSHOT: &str = "pulse://snapshot";
    pub const HEALTH: &str = "pulse://health";
    pub const ALERT: &str = "pulse://alert";
    pub const NOTICE: &str = "pulse://notice";
    pub const SETTINGS: &str = "pulse://settings";
    pub const PORTS: &str = "pulse://ports";
    pub const PROJECTS: &str = "pulse://projects";
    pub const CONTAINERS: &str = "pulse://containers";
    pub const AGENTS: &str = "pulse://agents";
    pub const NAVIGATE: &str = "pulse://navigate";
    pub const CLOSE_REQUESTED: &str = "pulse://close-requested";
}

/// One point of the in-memory series behind the live charts. Kept while the window is closed so a reopened
/// window shows the last minutes immediately.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SeriesPoint {
    pub at: i64,
    pub cpu: Option<f64>,
    pub memory_used: Option<f64>,
    pub memory_total: Option<f64>,
    pub download: Option<f64>,
    pub upload: Option<f64>,
    pub gpu: Option<f64>,
    pub disk_read: Option<f64>,
    pub disk_write: Option<f64>,
}

impl SeriesPoint {
    pub fn from_snapshot(s: &Snapshot) -> Self {
        let v = |m: &Option<Metric>| m.as_ref().and_then(|m| m.value);
        Self {
            at: s.at.unix_millis(),
            cpu: s.cpu.value,
            memory_used: s.memory_used.value,
            memory_total: s.memory_total.value,
            download: s.download.value,
            upload: s.upload.value,
            gpu: v(&s.gpu),
            disk_read: v(&s.disk_read),
            disk_write: v(&s.disk_write),
        }
    }
}

/// Points kept: two minutes at a 1 s interval (the charts show the last 60 points).
pub const SERIES_LIMIT: usize = 120;

#[derive(Default)]
pub struct Series {
    points: VecDeque<SeriesPoint>,
}

impl Series {
    pub fn push(&mut self, p: SeriesPoint) {
        if self.points.len() == SERIES_LIMIT {
            self.points.pop_front();
        }
        self.points.push_back(p);
    }

    pub fn to_vec(&self) -> Vec<SeriesPoint> {
        self.points.iter().cloned().collect()
    }

    /// Seeds from the engine's compact readings (no GPU or disk values; those fill in as samples arrive).
    pub fn seed(&mut self, readings: &[SystemReading]) {
        for r in readings.iter().rev().take(SERIES_LIMIT).rev() {
            self.push(SeriesPoint {
                at: r.at.unix_millis(),
                cpu: r.cpu.value,
                memory_used: r.memory_used.value,
                memory_total: None,
                download: r.download.value,
                upload: r.upload.value,
                gpu: None,
                disk_read: None,
                disk_write: None,
            });
        }
    }
}

/// Everything the page needs to draw its first frame without waiting for a sample.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Bootstrap {
    pub version: &'static str,
    pub protocol: i32,
    /// Set when the engine could not start; the page shows this instead of readings.
    pub blocked: Option<String>,
    pub settings: Option<Arc<Settings>>,
    pub snapshot: Option<Arc<Snapshot>>,
    pub series: Vec<SeriesPoint>,
    pub ports: Option<Arc<PortInventory>>,
    pub projects: Option<Arc<ProjectInventory>>,
    pub containers: Option<Arc<ContainerInventory>>,
    pub agents: Option<Arc<AgentInventory>>,
    pub health: Option<String>,
    pub insights: Vec<String>,
    pub notices: Vec<String>,
    pub startup: crate::startup::StartupState,
    pub close_hint_shown: bool,
    pub view: Option<String>,
    /// The confirmation style for ending a process ("typed" or "two-step"); see `docs/APP.md`.
    pub confirm_style: &'static str,
}

/// About and health details: diagnostics live here, not in the main status line (U4).
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HealthReport {
    pub version: &'static str,
    pub protocol: i32,
    pub health: Option<String>,
    pub notices: Vec<String>,
    pub snapshot_issues: Vec<String>,
    pub port_issues: Vec<String>,
    pub processes: usize,
    pub processes_without_memory: usize,
    pub processes_without_cpu: usize,
    pub sampled_at: Option<String>,
    pub interval: Option<f64>,
    pub data_dir: String,
    pub error_log: String,
    pub integrations: bool,
    pub pipe: Option<String>,
}

impl HealthReport {
    pub fn describe(engine: &Engine, notices: Vec<String>, pipe: Option<String>) -> HealthReport {
        let snapshot = engine.current();
        let root = engine.settings_store().root().to_path_buf();
        HealthReport {
            version: VERSION,
            protocol: PROTOCOL,
            health: engine.health(),
            notices,
            snapshot_issues: snapshot
                .as_ref()
                .map(|s| s.issues.clone())
                .unwrap_or_default(),
            port_issues: engine.ports().map(|p| p.issues.clone()).unwrap_or_default(),
            processes: snapshot.as_ref().map_or(0, |s| s.processes.len()),
            processes_without_memory: snapshot.as_ref().map_or(0, |s| {
                s.processes
                    .iter()
                    .filter(|p| p.private_bytes.is_none())
                    .count()
            }),
            processes_without_cpu: snapshot.as_ref().map_or(0, |s| {
                s.processes.iter().filter(|p| p.cpu.is_none()).count()
            }),
            sampled_at: snapshot.as_ref().map(|s| s.at.to_contract_string()),
            interval: snapshot.as_ref().map(|s| s.interval),
            data_dir: root.display().to_string(),
            error_log: root.join("error.log").display().to_string(),
            integrations: engine.settings().integrations,
            pipe,
        }
    }
}

/// Finds the exact process instance (PID plus creation time) in the latest snapshot.
pub fn find_process(
    snapshot: Option<&Snapshot>,
    pid: i32,
    created: &str,
) -> Result<ProcessRow, String> {
    let created: i64 = created
        .parse()
        .map_err(|_| "That process identity is not valid.".to_string())?;
    snapshot
        .and_then(|s| {
            s.processes
                .iter()
                .find(|p| p.pid == pid && p.created == created)
        })
        .cloned()
        .ok_or_else(|| "This process has exited, or its ID now belongs to another process.".into())
}

pub const THEMES: [&str; 3] = ["System", "Light", "Dark"];
pub const MAX_PROJECT_ROOTS: usize = 64;

/// Applies a partial settings change from the page. Every field is validated; on any error nothing is applied
/// and each failing field gets a plain-language message for inline display (U5).
pub fn apply_patch(
    current: &Settings,
    patch: &Value,
    is_directory: &dyn Fn(&str) -> bool,
) -> Result<Settings, BTreeMap<String, String>> {
    let mut errors = BTreeMap::new();
    let Some(fields) = patch.as_object() else {
        errors.insert("".into(), "Settings change must be an object.".into());
        return Err(errors);
    };
    let mut next = current.clone();
    for (key, value) in fields {
        let fail = |errors: &mut BTreeMap<String, String>, m: &str| {
            errors.insert(key.clone(), m.to_owned());
        };
        let flag = |target: &mut bool, errors: &mut BTreeMap<String, String>| match value.as_bool()
        {
            Some(b) => *target = b,
            None => fail(errors, "Choose on or off."),
        };
        match key.as_str() {
            "Integrations" => flag(&mut next.integrations, &mut errors),
            "DockerEnabled" => flag(&mut next.docker_enabled, &mut errors),
            "AgentLogsEnabled" => flag(&mut next.agent_logs_enabled, &mut errors),
            "DetailedProcessAccess" => flag(&mut next.detailed_process_access, &mut errors),
            "ProjectArguments" => flag(&mut next.project_arguments, &mut errors),
            "Alerts" => flag(&mut next.alerts, &mut errors),
            "RedactCommandLines" => flag(&mut next.redact_command_lines, &mut errors),
            "IntervalSeconds" => match value.as_i64() {
                Some(n @ 1..=10) => next.interval_seconds = n as i32,
                _ => fail(
                    &mut errors,
                    "Choose an update speed between 1 and 10 seconds.",
                ),
            },
            "RetentionDays" => match value.as_i64() {
                Some(n @ 1..=365) => next.retention_days = n as i32,
                _ => fail(&mut errors, "Keep history for 1 to 365 days."),
            },
            "Theme" => match value
                .as_str()
                .and_then(|t| THEMES.iter().find(|x| **x == t))
            {
                Some(t) => next.theme = (*t).to_owned(),
                None => fail(&mut errors, "Choose System, Light or Dark."),
            },
            "ProjectRoots" => match project_roots(value, is_directory) {
                Ok(roots) => next.project_roots = (!roots.is_empty()).then_some(roots),
                Err(m) => fail(&mut errors, &m),
            },
            _ => fail(&mut errors, "This setting does not exist."),
        }
    }
    if errors.is_empty() {
        Ok(next)
    } else {
        Err(errors)
    }
}

fn project_roots(
    value: &Value,
    is_directory: &dyn Fn(&str) -> bool,
) -> Result<Vec<String>, String> {
    let Some(items) = value.as_array() else {
        return Err("Project folders must be a list.".into());
    };
    if items.len() > MAX_PROJECT_ROOTS {
        return Err(format!("Add at most {MAX_PROJECT_ROOTS} project folders."));
    }
    let mut roots: Vec<String> = Vec::new();
    for item in items {
        let Some(path) = item
            .as_str()
            .map(|p| p.trim().trim_end_matches(['\\', '/']))
        else {
            return Err("Each project folder must be a path.".into());
        };
        if !is_absolute_windows(path) {
            return Err(format!(
                "“{path}” is not a full folder path, such as C:\\src\\app."
            ));
        }
        if !is_directory(path) {
            return Err(format!("The folder “{path}” does not exist."));
        }
        if !roots.iter().any(|r| r.eq_ignore_ascii_case(path)) {
            roots.push(path.to_owned());
        }
    }
    Ok(roots)
}

/// `C:\...` or a UNC path. Drive roots (`C:`) are accepted as `C:`.
pub fn is_absolute_windows(path: &str) -> bool {
    let b = path.as_bytes();
    (b.len() >= 2
        && b[0].is_ascii_alphabetic()
        && b[1] == b':'
        && (b.len() == 2 || b[2] == b'\\' || b[2] == b'/'))
        || (path.starts_with(r"\\") && path.len() > 2)
}

/// History as CSV: one row per bucket, values as stored (CPU percent, memory bytes, network bytes per second).
pub fn history_csv(report: &HistoryReport) -> String {
    let num = |v: Option<f64>| v.map(|x| format!("{x:.3}"));
    let mut out = String::new();
    out.push_str(&csv::row([
        Some("Time (UTC)"),
        Some("CPU %"),
        Some("Memory used (bytes)"),
        Some("Download (bytes/s)"),
        Some("Upload (bytes/s)"),
        Some("Observed seconds"),
    ]));
    out.push_str("\r\n");
    for p in &report.system {
        let at = Timestamp::from_unix_millis(p.at).to_contract_string();
        let cols = [
            Some(at),
            num(p.cpu),
            num(p.memory),
            num(p.download),
            num(p.upload),
            Some(format!("{:.0}", p.observed_seconds)),
        ];
        out.push_str(&csv::row(cols.iter().map(|c| c.as_deref())));
        out.push_str("\r\n");
    }
    out
}

/// A file name for an export that does not overwrite an earlier one.
pub fn export_name(hours: i32, now: Timestamp) -> String {
    format!("pulse-history-{}h-{}.csv", hours, now.compact_stamp())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn dirs(p: &str) -> bool {
        p.eq_ignore_ascii_case(r"C:\src\web") || p == r"\\server\share"
    }

    #[test]
    fn patch_applies_valid_fields() {
        let s = Settings::default();
        let n = apply_patch(
            &s,
            &json!({"Theme":"Dark","IntervalSeconds":5,"Integrations":true,"RetentionDays":30,
                    "ProjectRoots":["C:\\src\\web\\", "c:\\SRC\\web", "\\\\server\\share"]}),
            &dirs,
        )
        .unwrap();
        assert_eq!(n.theme, "Dark");
        assert_eq!(n.interval_seconds, 5);
        assert!(n.integrations);
        assert_eq!(n.retention_days, 30);
        assert_eq!(
            n.project_roots,
            Some(vec![r"C:\src\web".to_string(), r"\\server\share".into()])
        );
        let cleared = apply_patch(&n, &json!({"ProjectRoots": []}), &dirs).unwrap();
        assert_eq!(cleared.project_roots, None);
    }

    #[test]
    fn patch_rejects_everything_when_one_field_is_wrong() {
        let s = Settings::default();
        let e = apply_patch(
            &s,
            &json!({"Theme":"Blue","IntervalSeconds":0,"Integrations":"yes","Nope":1,"ProjectRoots":["src"],"RetentionDays":400}),
            &dirs,
        )
        .unwrap_err();
        assert_eq!(e.len(), 6);
        assert!(e["ProjectRoots"].contains("full folder path"));
        assert!(e["IntervalSeconds"].contains("1 and 10"));
        let e = apply_patch(&s, &json!({"ProjectRoots":["D:\\missing"]}), &dirs).unwrap_err();
        assert!(e["ProjectRoots"].contains("does not exist"));
        assert!(apply_patch(&s, &json!([1]), &dirs).is_err());
    }

    #[test]
    fn absolute_paths() {
        assert!(is_absolute_windows(r"C:\x"));
        assert!(is_absolute_windows("D:"));
        assert!(is_absolute_windows(r"\\srv\s"));
        assert!(!is_absolute_windows(r"x\y"));
        assert!(!is_absolute_windows(r"C:x"));
    }

    #[test]
    fn series_is_bounded_and_seeded() {
        let mut series = Series::default();
        let snap = samples::default_snapshot();
        for _ in 0..(SERIES_LIMIT + 5) {
            series.push(SeriesPoint::from_snapshot(&snap));
        }
        assert_eq!(series.to_vec().len(), SERIES_LIMIT);
        let mut seeded = Series::default();
        let reading = SystemReading {
            snapshot_id: snap.id,
            at: snap.at,
            interval: 2.0,
            cpu: snap.cpu.clone(),
            memory_used: snap.memory_used.clone(),
            download: snap.download.clone(),
            upload: snap.upload.clone(),
        };
        seeded.seed(&vec![reading; 500]);
        assert_eq!(seeded.to_vec().len(), SERIES_LIMIT);
        assert_eq!(seeded.to_vec()[0].cpu, snap.cpu.value);
    }

    #[test]
    fn find_process_by_exact_identity() {
        let snap = samples::default_snapshot();
        let p = &snap.processes[0];
        let found = find_process(Some(&snap), p.pid, &p.created.to_string()).unwrap();
        assert_eq!(&found, p);
        assert!(find_process(Some(&snap), p.pid, &(p.created + 1).to_string()).is_err());
        assert!(find_process(Some(&snap), p.pid, "abc").is_err());
        assert!(find_process(None, p.pid, "1").is_err());
    }

    #[test]
    fn csv_has_header_and_neutralised_values() {
        let report = HistoryReport {
            hours: 24,
            bucket_minutes: 1,
            system: vec![HistoryPoint {
                at: 0,
                cpu: Some(12.5),
                memory: None,
                download: Some(1.0),
                upload: Some(2.0),
                observed_seconds: 60.0,
            }],
            apps: vec![],
            coverage: String::new(),
        };
        let csv = history_csv(&report);
        let lines: Vec<&str> = csv.lines().collect();
        assert_eq!(lines.len(), 2);
        assert!(lines[0].starts_with("\"Time (UTC)\""));
        assert!(lines[1].contains("\"12.500\",\"\",\"1.000\""));
        assert!(lines[1].starts_with("\"1970-01-01T00:00:00"));
        assert!(export_name(24, Timestamp::from_unix_millis(0)).starts_with("pulse-history-24h-"));
    }
}
