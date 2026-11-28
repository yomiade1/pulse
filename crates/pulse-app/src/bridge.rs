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
    pub const POLICY: &str = "pulse://policy";
    pub const UPDATE: &str = "pulse://update";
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
    /// Settings fixed by administrative policy.
    pub policy: PolicyView,
    pub update: crate::updates::UpdateStatus,
    /// Windows notifications can be shown (an installer registered the app identity); otherwise alerts are
    /// shown inside Pulse only.
    pub notifications: bool,
}

/// What policy fixes, for the Settings page: field name (as in `settings.json`) → `machine` or `user`.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PolicyView {
    pub locked: BTreeMap<String, policy::Scope>,
    /// Policy values present but not understood.
    pub ignored: Vec<String>,
}

impl PolicyView {
    pub fn of(p: &policy::Policy) -> Self {
        Self {
            locked: p
                .locked_fields()
                .into_iter()
                .map(|(f, s)| (f.to_owned(), s))
                .collect(),
            ignored: p.ignored.clone(),
        }
    }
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
    policy: &policy::Policy,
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
        if policy.locks(key) {
            fail(&mut errors, "Your organization manages this setting.");
            continue;
        }
        match key.as_str() {
            "Integrations" => flag(&mut next.integrations, &mut errors),
            "DockerEnabled" => flag(&mut next.docker_enabled, &mut errors),
            "AgentLogsEnabled" => flag(&mut next.agent_logs_enabled, &mut errors),
            "DetailedProcessAccess" => flag(&mut next.detailed_process_access, &mut errors),
            "ProjectArguments" => flag(&mut next.project_arguments, &mut errors),
            "Alerts" => flag(&mut next.alerts, &mut errors),
            "RedactCommandLines" => flag(&mut next.redact_command_lines, &mut errors),
            "ProjectWorkingDirectories" => flag(&mut next.project_working_directories, &mut errors),
            "UpdatesEnabled" => flag(&mut next.updates_enabled, &mut errors),
            "UpdateChannel" => match value.as_str() {
                Some(c @ ("stable" | "beta")) => next.update_channel = c.to_owned(),
                _ => fail(&mut errors, "Choose Stable or Beta."),
            },
            "AlertRules" => match alert_rules(value) {
                Ok(r) => next.alert_rules = r,
                Err(m) => fail(&mut errors, &m),
            },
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

pub const MAX_APP_RULES: usize = 32;

/// Validates alert rules from the page: whole rules object, every number in range.
fn alert_rules(value: &Value) -> Result<settings::AlertRules, String> {
    let r: settings::AlertRules = serde_json::from_value(value.clone())
        .map_err(|_| "Alert rules are not in the expected form.".to_string())?;
    let pct = |t: f64| (1.0..=100.0).contains(&t);
    let secs = |t: f64| (10.0..=3600.0).contains(&t);
    if !pct(r.cpu.threshold) || !pct(r.memory.threshold) {
        return Err("Choose a percentage between 1 and 100.".into());
    }
    if !secs(r.cpu.seconds) || !secs(r.memory.seconds) {
        return Err("Choose a duration between 10 seconds and 60 minutes.".into());
    }
    if !(0.0..=10_000.0).contains(&r.volumes.free_gb)
        || r.volume_overrides
            .iter()
            .any(|v| !(0.0..=10_000.0).contains(&v.free_gb) || v.root.trim().is_empty())
    {
        return Err("Free space must be between 0 and 10,000 GB.".into());
    }
    if !(1.0..=1440.0).contains(&r.cooldown_minutes) {
        return Err("Choose a quiet period between 1 minute and 24 hours.".into());
    }
    if r.apps.len() > MAX_APP_RULES {
        return Err(format!("Add at most {MAX_APP_RULES} app rules."));
    }
    for a in &r.apps {
        let name = a.name.trim();
        if name.is_empty() || name.len() > 260 || name.contains(['\\', '/']) {
            return Err("Name each app by its program file, such as node.exe.".into());
        }
        if a.cpu_percent.is_none() && a.memory_mb.is_none() {
            return Err(format!("Give {name} a CPU or memory limit."));
        }
        if a.cpu_percent.is_some_and(|c| !pct(c))
            || a.memory_mb
                .is_some_and(|m| !(1.0..=1_048_576.0).contains(&m))
            || !secs(a.seconds)
        {
            return Err(format!("A limit for {name} is out of range."));
        }
    }
    Ok(r)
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

/// The local web address for a listening port, when the number is a valid port.
pub fn local_url(port: i64) -> Option<String> {
    (1..=65535)
        .contains(&port)
        .then(|| format!("http://localhost:{port}/"))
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
            &policy::Policy::default(),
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
        let cleared = apply_patch(
            &n,
            &json!({"ProjectRoots": []}),
            &dirs,
            &policy::Policy::default(),
        )
        .unwrap();
        assert_eq!(cleared.project_roots, None);
    }

    #[test]
    fn patch_rejects_everything_when_one_field_is_wrong() {
        let s = Settings::default();
        let e = apply_patch(
            &s,
            &json!({"Theme":"Blue","IntervalSeconds":0,"Integrations":"yes","Nope":1,"ProjectRoots":["src"],"RetentionDays":400}),
            &dirs,
            &policy::Policy::default(),
        )
        .unwrap_err();
        assert_eq!(e.len(), 6);
        assert!(e["ProjectRoots"].contains("full folder path"));
        assert!(e["IntervalSeconds"].contains("1 and 10"));
        let e = apply_patch(
            &s,
            &json!({"ProjectRoots":["D:\\missing"]}),
            &dirs,
            &policy::Policy::default(),
        )
        .unwrap_err();
        assert!(e["ProjectRoots"].contains("does not exist"));
        assert!(apply_patch(&s, &json!([1]), &dirs, &policy::Policy::default()).is_err());
    }

    #[test]
    fn policy_locked_fields_are_refused() {
        let p = policy::Policy {
            disable_integrations: Some(policy::Scope::Machine),
            ..Default::default()
        };
        let e = apply_patch(
            &Settings::default(),
            &json!({"Integrations": true}),
            &dirs,
            &p,
        )
        .unwrap_err();
        assert!(e["Integrations"].contains("organization"));
        assert!(apply_patch(&Settings::default(), &json!({"Theme": "Dark"}), &dirs, &p).is_ok());
        let view = PolicyView::of(&p);
        assert_eq!(view.locked.len(), 1);
    }

    #[test]
    fn update_and_alert_settings_are_validated() {
        let none = policy::Policy::default();
        let s = Settings::default();
        let n = apply_patch(&s, &json!({"UpdateChannel":"beta","UpdatesEnabled":false,"ProjectWorkingDirectories":true}), &dirs, &none).unwrap();
        assert!(n.update_channel == "beta" && !n.updates_enabled && n.project_working_directories);
        assert!(apply_patch(&s, &json!({"UpdateChannel":"nightly"}), &dirs, &none).is_err());
        let mut rules = serde_json::to_value(&s.alert_rules).unwrap();
        rules["Cpu"]["Threshold"] = json!(70);
        rules["Apps"] = json!([{"Name":"node.exe","CpuPercent":40,"Seconds":60}]);
        let n = apply_patch(&s, &json!({"AlertRules": rules.clone()}), &dirs, &none).unwrap();
        assert_eq!(n.alert_rules.cpu.threshold, 70.0);
        assert_eq!(n.alert_rules.apps[0].memory_mb, None);
        for (path, bad) in [
            ("/Cpu/Threshold", json!(0)),
            ("/Memory/Seconds", json!(5)),
            ("/CooldownMinutes", json!(0)),
            ("/Apps/0/Name", json!("C:\\x\\node.exe")),
            ("/Apps/0/CpuPercent", json!(null)),
        ] {
            let mut r = rules.clone();
            *r.pointer_mut(path).unwrap() = bad;
            assert!(
                apply_patch(&s, &json!({"AlertRules": r}), &dirs, &none).is_err(),
                "{path}"
            );
        }
    }

    #[test]
    fn local_urls_only_for_valid_ports() {
        assert_eq!(local_url(3000).as_deref(), Some("http://localhost:3000/"));
        assert_eq!(local_url(0), None);
        assert_eq!(local_url(70000), None);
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
