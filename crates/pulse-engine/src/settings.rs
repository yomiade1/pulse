//! User settings (`settings.json`) and the data root. The file format is the 0.2.1 one: PascalCase properties,
//! missing properties take their defaults, unknown properties are ignored. A damaged file falls back to
//! `settings.json.bak`, then to defaults, and the caller is told (B12).

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct Settings {
    pub integrations: bool,
    pub interval_seconds: i32,
    pub retention_days: i32,
    pub project_roots: Option<Vec<String>>,
    pub docker_enabled: bool,
    pub agent_logs_enabled: bool,
    pub detailed_process_access: bool,
    pub theme: String,
    pub project_arguments: bool,
    pub alerts: bool,
    /// Redact obvious secrets in command lines returned to integrations (S3). Added in 0.3.0; an older
    /// desktop that rewrites the file drops it, which restores the default (on).
    pub redact_command_lines: bool,
    /// Match processes to project folders by their current working directory (read from the process, so it is
    /// in the same permission tier as command lines and each scan is logged). Added in 1.0.0.
    pub project_working_directories: bool,
    /// Check GitHub Releases for updates (the app only; installs need a click). Added in 1.0.0.
    pub updates_enabled: bool,
    /// `stable` or `beta`. Added in 1.0.0.
    pub update_channel: String,
    /// Thresholds, durations, per-app rules and cooldown. Added in 1.0.0; absent means the 0.2.1 rules.
    pub alert_rules: AlertRules,
}

/// One machine-wide rule: raise an alert when the reading stays over (or, for free space, under) `threshold`
/// for `seconds` of observed time.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct ThresholdRule {
    pub enabled: bool,
    pub threshold: f64,
    pub seconds: f64,
}

impl Default for ThresholdRule {
    fn default() -> Self {
        Self {
            enabled: true,
            threshold: 0.0,
            seconds: 120.0,
        }
    }
}

/// A rule for one fixed volume, by root (`D:\`). Free space is in GB (2^30 bytes).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct VolumeRule {
    pub root: String,
    pub enabled: bool,
    pub free_gb: f64,
}

impl Default for VolumeRule {
    fn default() -> Self {
        Self {
            root: String::new(),
            enabled: true,
            free_gb: 10.0,
        }
    }
}

/// A rule for one app, matched by executable name (`node.exe`, case-insensitive) across all its processes.
/// Either limit may be absent.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct AppRule {
    pub name: String,
    pub enabled: bool,
    /// Share of the whole machine, as the Apps table shows it.
    pub cpu_percent: Option<f64>,
    pub memory_mb: Option<f64>,
    pub seconds: f64,
}

impl Default for AppRule {
    fn default() -> Self {
        Self {
            name: String::new(),
            enabled: true,
            cpu_percent: None,
            memory_mb: None,
            seconds: 120.0,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct AlertRules {
    /// Machine CPU percent.
    pub cpu: ThresholdRule,
    /// Physical memory in use, percent.
    pub memory: ThresholdRule,
    /// Every fixed volume without its own rule (free GB; duration is not used for free space).
    pub volumes: VolumeRule,
    /// Per-volume overrides.
    pub volume_overrides: Vec<VolumeRule>,
    pub apps: Vec<AppRule>,
    /// Minimum time between two alerts of the same kind.
    pub cooldown_minutes: f64,
}

impl Default for AlertRules {
    fn default() -> Self {
        Self {
            cpu: ThresholdRule {
                threshold: 85.0,
                ..ThresholdRule::default()
            },
            memory: ThresholdRule {
                threshold: 90.0,
                ..ThresholdRule::default()
            },
            volumes: VolumeRule::default(),
            volume_overrides: Vec::new(),
            apps: Vec::new(),
            cooldown_minutes: 30.0,
        }
    }
}

impl AlertRules {
    /// The rule for a volume root: its override, else the default.
    pub fn volume(&self, root: &str) -> &VolumeRule {
        self.volume_overrides
            .iter()
            .find(|v| v.root.eq_ignore_ascii_case(root))
            .unwrap_or(&self.volumes)
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            integrations: false,
            interval_seconds: 2,
            retention_days: 7,
            project_roots: None,
            docker_enabled: false,
            agent_logs_enabled: false,
            detailed_process_access: false,
            theme: "System".into(),
            project_arguments: false,
            alerts: false,
            redact_command_lines: true,
            project_working_directories: false,
            updates_enabled: true,
            update_channel: "stable".into(),
            alert_rules: AlertRules::default(),
        }
    }
}

/// `PULSE_DATA_DIR` when it is a fully qualified path, otherwise `%LOCALAPPDATA%\PulseWindows`.
pub fn data_root() -> PathBuf {
    if let Some(dir) = std::env::var_os("PULSE_DATA_DIR")
        && !dir.is_empty()
        && Path::new(&dir).is_absolute()
    {
        return PathBuf::from(dir);
    }
    local_app_data().join("PulseWindows")
}

fn local_app_data() -> PathBuf {
    if let Some(dir) = std::env::var_os("LOCALAPPDATA").filter(|d| !d.is_empty()) {
        return PathBuf::from(dir);
    }
    if let Some(home) = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")) {
        let home = PathBuf::from(home);
        return if cfg!(windows) {
            home.join("AppData").join("Local")
        } else {
            home.join(".local").join("share")
        };
    }
    std::env::temp_dir()
}

/// Reads and writes `settings.json` under one data root.
#[derive(Clone, Debug)]
pub struct SettingsStore {
    root: PathBuf,
}

enum ReadOutcome {
    Missing,
    Damaged(String),
    Loaded(Box<Settings>),
}

impl SettingsStore {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    pub fn default_root() -> Self {
        Self::new(data_root())
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn file(&self) -> PathBuf {
        self.root.join("settings.json")
    }

    fn sibling(&self, suffix: &str) -> PathBuf {
        self.root.join(format!("settings.json{suffix}"))
    }

    fn read(path: &Path) -> ReadOutcome {
        match std::fs::read(path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => ReadOutcome::Missing,
            Err(e) => ReadOutcome::Damaged(e.to_string()),
            Ok(bytes) => {
                let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&bytes);
                match serde_json::from_slice::<Settings>(bytes) {
                    Ok(s) => ReadOutcome::Loaded(Box::new(s)),
                    Err(_) => ReadOutcome::Damaged("invalid JSON".into()),
                }
            }
        }
    }

    /// Loads settings. The notice describes what was recovered and is `None` when the file was readable or absent.
    /// A damaged file is kept as `settings.json.damaged` so the next save cannot overwrite the good backup with it.
    pub fn load(&self) -> (Settings, Option<String>) {
        let failure = match Self::read(&self.file()) {
            ReadOutcome::Loaded(s) => return (*s, None),
            ReadOutcome::Missing => return (Settings::default(), None),
            ReadOutcome::Damaged(why) => why,
        };
        let backup = match Self::read(&self.sibling(".bak")) {
            ReadOutcome::Loaded(s) => Some(*s),
            _ => None,
        };
        // Recovery is best effort; the reading below is still correct for this run.
        let _ = std::fs::copy(self.file(), self.sibling(".damaged"));
        if backup.is_some() {
            let _ = std::fs::copy(self.sibling(".bak"), self.file());
        } else {
            let _ = std::fs::remove_file(self.file());
        }
        let notice = if backup.is_some() {
            format!(
                "Settings could not be read ({failure}); restored the previous saved settings from settings.json.bak. The damaged file was kept as settings.json.damaged."
            )
        } else {
            format!(
                "Settings could not be read ({failure}) and no usable backup exists; default settings are in use. The damaged file was kept as settings.json.damaged."
            )
        };
        (backup.unwrap_or_default(), Some(notice))
    }

    /// Saves atomically, keeping the previous file as `settings.json.bak`.
    pub fn save(&self, s: &Settings) -> std::io::Result<()> {
        std::fs::create_dir_all(&self.root)?;
        if self.file().exists() {
            std::fs::copy(self.file(), self.sibling(".bak"))?;
        }
        let tmp = self.sibling(".tmp");
        std::fs::write(&tmp, serde_json::to_vec(s).map_err(std::io::Error::other)?)?;
        std::fs::rename(&tmp, self.file())
    }

    /// Modification time and length of the settings file, used to notice edits made by another program.
    pub fn stamp(&self) -> Option<(std::time::SystemTime, u64)> {
        let m = std::fs::metadata(self.file()).ok()?;
        Some((m.modified().ok()?, m.len()))
    }
}

#[cfg(test)]
pub(crate) fn temp_root(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("pulse-{tag}-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_file_gives_defaults_without_notice() {
        let store = SettingsStore::new(temp_root("settings"));
        let (s, notice) = store.load();
        assert_eq!(s, Settings::default());
        assert!(notice.is_none());
    }

    #[test]
    fn reads_the_0_2_1_format() {
        let store = SettingsStore::new(temp_root("settings"));
        std::fs::write(store.file(), r#"{"Integrations":true,"IntervalSeconds":5,"RetentionDays":7,"ProjectRoots":["C:\\code"],"DockerEnabled":false,"AgentLogsEnabled":false,"DetailedProcessAccess":false,"Theme":"Dark","ProjectArguments":false,"Alerts":true}"#).unwrap();
        let (s, notice) = store.load();
        assert!(notice.is_none());
        assert!(s.integrations && s.alerts && s.redact_command_lines);
        assert_eq!(s.interval_seconds, 5);
        assert_eq!(
            s.project_roots.as_deref(),
            Some(&[r"C:\code".to_owned()][..])
        );
        assert_eq!(s.theme, "Dark");
    }

    #[test]
    fn missing_properties_take_defaults_and_unknown_are_ignored() {
        let store = SettingsStore::new(temp_root("settings"));
        std::fs::write(store.file(), r#"{"Integrations":true,"Future":1}"#).unwrap();
        let (s, notice) = store.load();
        assert!(notice.is_none() && s.integrations && s.interval_seconds == 2);
    }

    #[test]
    fn new_1_0_fields_default_when_absent_and_round_trip() {
        let store = SettingsStore::new(temp_root("settings"));
        std::fs::write(
            store.file(),
            r#"{"Alerts":true,"AlertRules":{"Cpu":{"Threshold":70}}}"#,
        )
        .unwrap();
        let (s, _) = store.load();
        assert_eq!(s.alert_rules.cpu.threshold, 70.0);
        assert_eq!(
            s.alert_rules.cpu.seconds, 120.0,
            "missing nested fields take defaults"
        );
        assert_eq!(s.alert_rules.memory.threshold, 90.0);
        assert_eq!(s.alert_rules.cooldown_minutes, 30.0);
        assert!(
            s.updates_enabled && s.update_channel == "stable" && !s.project_working_directories
        );
        let mut next = s.clone();
        next.alert_rules.apps.push(AppRule {
            name: "node.exe".into(),
            cpu_percent: Some(50.0),
            ..AppRule::default()
        });
        next.alert_rules.volume_overrides.push(VolumeRule {
            root: r"D:\".into(),
            enabled: false,
            free_gb: 5.0,
        });
        store.save(&next).unwrap();
        let (back, _) = store.load();
        assert_eq!(back, next);
        assert!(!back.alert_rules.volume(r"d:\").enabled);
        assert_eq!(back.alert_rules.volume(r"E:\").free_gb, 10.0);
    }

    #[test]
    fn save_and_load_round_trip_and_keep_a_backup() {
        let store = SettingsStore::new(temp_root("settings"));
        let first = Settings {
            integrations: true,
            interval_seconds: 5,
            project_roots: Some(vec![r"C:\code".into()]),
            ..Settings::default()
        };
        store.save(&first).unwrap();
        store
            .save(&Settings {
                interval_seconds: 3,
                ..first.clone()
            })
            .unwrap();
        let (loaded, notice) = store.load();
        assert_eq!(loaded.interval_seconds, 3);
        assert!(loaded.integrations);
        assert!(notice.is_none());
        let bak: Settings = serde_json::from_str(
            &std::fs::read_to_string(store.root().join("settings.json.bak")).unwrap(),
        )
        .unwrap();
        assert_eq!(bak.interval_seconds, 5);
    }

    #[test]
    fn damaged_file_falls_back_to_backup() {
        let store = SettingsStore::new(temp_root("settings"));
        store
            .save(&Settings {
                integrations: true,
                retention_days: 30,
                ..Settings::default()
            })
            .unwrap();
        store
            .save(&Settings {
                integrations: true,
                retention_days: 31,
                ..Settings::default()
            })
            .unwrap();
        std::fs::write(store.file(), "{\"Integrations\":tr").unwrap();
        let (loaded, notice) = store.load();
        assert_eq!(loaded.retention_days, 30);
        assert!(notice.unwrap().contains("settings.json.bak"));
        assert_eq!(
            std::fs::read_to_string(store.root().join("settings.json.damaged")).unwrap(),
            "{\"Integrations\":tr"
        );
        let (again, second) = store.load();
        assert_eq!(again.retention_days, 30);
        assert!(second.is_none());
    }

    #[test]
    fn save_after_recovery_does_not_overwrite_the_backup_with_damage() {
        let store = SettingsStore::new(temp_root("settings"));
        store
            .save(&Settings {
                retention_days: 30,
                ..Settings::default()
            })
            .unwrap();
        store
            .save(&Settings {
                retention_days: 31,
                ..Settings::default()
            })
            .unwrap();
        std::fs::write(store.file(), "garbage").unwrap();
        store.load();
        store
            .save(&Settings {
                retention_days: 40,
                ..Settings::default()
            })
            .unwrap();
        let bak: Settings = serde_json::from_str(
            &std::fs::read_to_string(store.root().join("settings.json.bak")).unwrap(),
        )
        .unwrap();
        assert_eq!(bak.retention_days, 30);
    }

    #[test]
    fn damaged_file_and_backup_fall_back_to_defaults() {
        let store = SettingsStore::new(temp_root("settings"));
        std::fs::write(store.file(), "null").unwrap();
        std::fs::write(store.root().join("settings.json.bak"), "[1,2]").unwrap();
        let (loaded, notice) = store.load();
        assert_eq!(loaded, Settings::default());
        assert!(notice.unwrap().contains("default settings"));
        assert!(!store.file().exists() && store.root().join("settings.json.damaged").exists());
    }
}
